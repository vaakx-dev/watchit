import { useSyncExternalStore } from 'react';
import { read_storage, write_storage } from '../../platform/storage';

const KEY = 'watchit:remaining-time';
const listeners = new Set<() => void>();

function read() {
  return read_storage(KEY) === 'true';
}

export function set_remaining_time(remaining: boolean) {
  write_storage(KEY, String(remaining));
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function use_remaining_time() {
  return useSyncExternalStore(subscribe, read);
}
