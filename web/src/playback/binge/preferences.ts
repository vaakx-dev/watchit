import { useSyncExternalStore } from 'react';
import { read_storage, write_storage } from '../../platform/storage';

export interface BingePreferences {
  pre_download_next: boolean;
  auto_play_next: boolean;
  auto_skip_intros: boolean;
  auto_skip_recaps: boolean;
}

const KEY = 'watchit.binge';
const DEFAULTS: BingePreferences = {
  pre_download_next: true,
  auto_play_next: true,
  auto_skip_intros: false,
  auto_skip_recaps: false,
};
const listeners = new Set<() => void>();

function load(): BingePreferences {
  try {
    const raw = read_storage(KEY);
    if (!raw) return DEFAULTS;
    const parsed = JSON.parse(raw) as Partial<BingePreferences>;
    return {
      pre_download_next: typeof parsed.pre_download_next === 'boolean' ? parsed.pre_download_next : DEFAULTS.pre_download_next,
      auto_play_next: typeof parsed.auto_play_next === 'boolean' ? parsed.auto_play_next : DEFAULTS.auto_play_next,
      auto_skip_intros: typeof parsed.auto_skip_intros === 'boolean' ? parsed.auto_skip_intros : DEFAULTS.auto_skip_intros,
      auto_skip_recaps: typeof parsed.auto_skip_recaps === 'boolean' ? parsed.auto_skip_recaps : DEFAULTS.auto_skip_recaps,
    };
  } catch {
    return DEFAULTS;
  }
}

let current = load();

export function binge_preferences(): BingePreferences {
  return current;
}

export function set_binge_preferences(patch: Partial<BingePreferences>) {
  current = { ...current, ...patch };
  write_storage(KEY, JSON.stringify(current));
  for (const listener of listeners) listener();
}

function handle_storage(event: StorageEvent) {
  if (event.key !== null && event.key !== KEY) return;
  current = load();
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  if (listeners.size === 0 && typeof window !== 'undefined') {
    window.addEventListener('storage', handle_storage);
  }
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && typeof window !== 'undefined') {
      window.removeEventListener('storage', handle_storage);
    }
  };
}

export function use_binge_preferences(): BingePreferences {
  return useSyncExternalStore(subscribe, binge_preferences);
}
