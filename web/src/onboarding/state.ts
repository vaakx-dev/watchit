import { read_storage, remove_storage, write_storage } from '../platform/storage';

const PENDING_KEY = 'watchit:onboarding:pending';

export type StepId = 1 | 2 | 3;

export const STEP_LABELS: readonly { id: StepId; label: string }[] = [
  { id: 1, label: 'Taste' },
  { id: 2, label: 'Home page' },
  { id: 3, label: 'Player' },
];

type StorageRead = Pick<Storage, 'getItem'>;
type StorageReadWrite = Pick<Storage, 'getItem' | 'setItem'>;
type StorageFull = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

function read_pending_ids(storage?: StorageRead): number[] {
  const raw = read_storage(PENDING_KEY, storage);
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((value): value is number => typeof value === 'number' && Number.isInteger(value));
  } catch {
    return [];
  }
}

export function is_onboarding_pending(profile_id: number, storage?: StorageRead): boolean {
  return read_pending_ids(storage).includes(profile_id);
}

export function mark_onboarding_pending(profile_id: number, storage?: StorageReadWrite): void {
  const ids = read_pending_ids(storage);
  if (ids.includes(profile_id)) return;
  write_storage(PENDING_KEY, JSON.stringify([...ids, profile_id]), storage);
}

export function complete_onboarding(profile_id: number, storage?: StorageFull): void {
  const ids = read_pending_ids(storage).filter(id => id !== profile_id);
  if (ids.length === 0) {
    remove_storage(PENDING_KEY, storage);
    return;
  }
  write_storage(PENDING_KEY, JSON.stringify(ids), storage);
}
