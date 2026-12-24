import { useEffect, useRef } from 'react';
import type { Route } from '../../navigation/route';
import { use_transfers } from '../../torrents/transfer_store';
import type { StorageBlock } from '../../torrents/types';
import { dismiss_toast, show_toast } from '../../ui/toast/toast_store';
import { BudgetDialog } from './budget_dialog';
import { open_blocked_budget_dialog, use_budget_dialog } from './budget_dialog_store';

const TOAST_DURATION_MS = 12_000;

export function BudgetHost({ route }: { route: Route }) {
  const dialog = use_budget_dialog();
  const { transfers, live } = use_transfers();
  const seen = useRef<Map<string, StorageBlock | null> | null>(null);
  const toast_ids = useRef<Set<number>>(new Set());
  const on_downloads = route.view === 'downloads' && route.show === null;
  const on_downloads_ref = useRef(on_downloads);
  on_downloads_ref.current = on_downloads;

  useEffect(() => {
    if (!on_downloads) return;
    for (const id of toast_ids.current) dismiss_toast(id);
    toast_ids.current.clear();
  }, [on_downloads]);

  useEffect(() => {
    if (!live && transfers.length === 0) return;
    if (seen.current === null) {
      const initial = new Map<string, StorageBlock | null>();
      for (const transfer of transfers) {
        initial.set(transfer.id, transfer.state === 'queued' ? (transfer.storage_block ?? null) : null);
      }
      seen.current = initial;
      return;
    }

    const previous = seen.current;
    const next = new Map<string, StorageBlock | null>();
    for (const transfer of transfers) {
      const block = transfer.state === 'queued' ? (transfer.storage_block ?? null) : null;
      next.set(transfer.id, block);
      const before = previous.get(transfer.id) ?? null;
      if (block === before || block === null || on_downloads_ref.current) continue;

      if (block === 'disk_budget') {
        const id = show_toast({
          message: `“${transfer.name}” exceeds your storage budget`,
          duration_ms: TOAST_DURATION_MS,
          action: {
            label: 'Raise budget',
            on_click: () => {
              void open_blocked_budget_dialog({ label: transfer.name, transfer_ids: [transfer.id] });
            },
          },
        });
        toast_ids.current.add(id);
      } else if (block === 'disk_space') {
        const id = show_toast({
          tone: 'error',
          message: `“${transfer.name}” needs more free disk space`,
          duration_ms: TOAST_DURATION_MS,
          action: {
            label: 'Manage storage',
            on_click: () => {
              window.location.hash = '#/settings/downloads';
            },
          },
        });
        toast_ids.current.add(id);
      }
    }
    seen.current = next;
  }, [transfers, live]);

  return dialog ? <BudgetDialog state={dialog} /> : null;
}
