import { bytes } from '../../torrents/format';
import type { BudgetCheck, BudgetStatus } from '../../torrents/types';

const KIB = 1024;
const MIB = 1024 * KIB;
const GIB = 1024 * MIB;

export const MIN_BUDGET_INPUT = 1;
export const MAX_BUDGET_INPUT = 100000;
export const MAX_BUDGET_BYTES = MAX_BUDGET_INPUT * GIB;

export interface BudgetInputSpec {
  unit: 'GB' | 'MB' | 'KB' | 'B';
  scale: number;
  initial: string;
  step: string;
}

export function drive_label(root: string): string {
  return root.replace(/[\\/]+$/, '') || root;
}

export function budget_input_spec(recommended_bytes: number): BudgetInputSpec {
  if (recommended_bytes >= GIB) {
    const value = Math.ceil(recommended_bytes / GIB);
    return { unit: 'GB', scale: GIB, initial: String(value), step: '1' };
  }
  if (recommended_bytes >= MIB) {
    const value = Math.ceil(recommended_bytes / MIB);
    return { unit: 'MB', scale: MIB, initial: String(value), step: '1' };
  }
  if (recommended_bytes >= KIB) {
    const value = Math.ceil(recommended_bytes / KIB);
    return { unit: 'KB', scale: KIB, initial: String(value), step: '1' };
  }
  return { unit: 'B', scale: 1, initial: String(recommended_bytes), step: '1' };
}

export function parse_budget_input(raw: string, scale: number): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parsed = Number(trimmed);
  if (!Number.isFinite(parsed) || parsed <= 0) return null;
  return Math.round(parsed * scale);
}

export function validate_budget_input(
  raw: string,
  spec: BudgetInputSpec,
  min_bytes: number,
): { bytes: number } | { error: string } {
  const trimmed = raw.trim();
  const parsed = Number(trimmed);
  if (!trimmed || !Number.isFinite(parsed) || parsed < MIN_BUDGET_INPUT) {
    return { error: `Enter at least ${bytes(min_bytes)}.` };
  }
  if (parsed > MAX_BUDGET_INPUT) {
    return { error: `Enter at most ${MAX_BUDGET_INPUT} ${spec.unit}.` };
  }
  const scaled = Math.round(parsed * spec.scale);
  if (scaled > MAX_BUDGET_BYTES) {
    return { error: `Enter at most ${MAX_BUDGET_INPUT} ${spec.unit}.` };
  }
  if (scaled < min_bytes) {
    return { error: `Enter at least ${bytes(min_bytes)}.` };
  }
  return { bytes: scaled };
}

export function budget_can_raise(status: BudgetStatus): boolean {
  return status === 'budget_exceeded';
}

export function budget_heading(status: BudgetStatus): string {
  switch (status) {
    case 'budget_exceeded': return 'Exceeds storage budget';
    case 'disk_space_insufficient': return 'Not enough free disk space';
    case 'both_exceeded': return 'Exceeds budget and disk space';
    case 'ok': return 'Storage budget ready';
  }
}

export function budget_summary(check: BudgetCheck, label: string, mode: 'enqueue' | 'blocked'): string {
  const drive = drive_label(check.drive);

  switch (check.status) {
    case 'budget_exceeded':
      return mode === 'enqueue'
        ? `${label} won’t fit in your current storage budget. Raise the budget or free up space in settings.`
        : `${label} is waiting for room in your storage budget. Raise the budget or free up space in settings.`;
    case 'disk_space_insufficient':
      return `${label} needs ${bytes(check.disk_shortfall_bytes)} more free space on ${drive}. Free up space or choose another download folder.`;
    case 'both_exceeded':
      return `${label} exceeds your storage budget and needs ${bytes(check.disk_shortfall_bytes)} more free space on ${drive}. Free up space or choose another folder first.`;
    case 'ok':
      return `${label} fits in your current storage budget.`;
  }
}
