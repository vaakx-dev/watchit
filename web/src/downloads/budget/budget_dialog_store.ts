import { useSyncExternalStore } from 'react';
import { error_message } from '../../catalog/client';
import { check_storage_budget } from '../../torrents/api';
import type { BudgetCheck } from '../../torrents/types';

export type BudgetDialogState =
  | {
      mode: 'enqueue';
      label: string;
      check: BudgetCheck;
      resolve: (proceed: boolean) => void;
    }
  | {
      mode: 'blocked';
      label: string;
      transfer_ids: string[];
      check: BudgetCheck | null;
      loading: boolean;
      error: string | null;
    };

let current: BudgetDialogState | null = null;
const listeners = new Set<() => void>();

function emit() {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

function snapshot() {
  return current;
}

export function use_budget_dialog() {
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}

export function close_budget_dialog(proceed = false) {
  const active = current;
  if (!active) return;
  current = null;
  emit();
  if (active.mode === 'enqueue') active.resolve(proceed);
}

export async function confirm_download_budget({
  label,
  size_bytes,
  info_hash,
}: {
  label: string;
  size_bytes: number | null | undefined;
  info_hash?: string;
}): Promise<boolean> {
  if (size_bytes === null || size_bytes === undefined || size_bytes <= 0) return true;
  const check = await check_storage_budget({ size_bytes, info_hash });
  if (check.status === 'ok') return true;
  if (current?.mode === 'enqueue') current.resolve(false);
  return new Promise<boolean>(resolve => {
    current = { mode: 'enqueue', label, check, resolve };
    emit();
  });
}

export async function open_blocked_budget_dialog({
  label,
  transfer_ids,
}: {
  label: string;
  transfer_ids: string[];
}) {
  if (!transfer_ids.length) return;
  if (current?.mode === 'enqueue') current.resolve(false);
  const request: BudgetDialogState = {
    mode: 'blocked',
    label,
    transfer_ids,
    check: null,
    loading: true,
    error: null,
  };
  current = request;
  emit();
  try {
    const check = await check_storage_budget({ transfer_ids });
    if (current !== request) return;
    current = { ...request, check, loading: false, error: null };
    emit();
  } catch (cause) {
    if (current !== request) return;
    current = { ...request, loading: false, error: error_message(cause) };
    emit();
  }
}
