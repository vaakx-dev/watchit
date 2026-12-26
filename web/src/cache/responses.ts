import { session_storage } from '../platform/storage';
import { active_session } from '../profiles/session';

const PREFIX = 'watchit:responses:';
const KEY = `${PREFIX}2`;
const LIMIT = 32;
const MAX_LENGTH = 1_000_000;

type Storage = Pick<globalThis.Storage, 'getItem' | 'setItem'>
  & Partial<Pick<globalThis.Storage, 'removeItem' | 'key' | 'length'>>;

function is_valid_entry(entry: unknown): entry is [string, object] {
  return Array.isArray(entry)
    && entry.length === 2
    && typeof entry[0] === 'string'
    && entry[0].length > 0
    && typeof entry[1] === 'object'
    && entry[1] !== null;
}

function prune_stale_keys(storage: Storage, current_key: string) {
  if (typeof storage.length !== 'number' || !storage.key || !storage.removeItem) return;
  const stale: string[] = [];
  for (let index = 0; index < storage.length; index++) {
    const candidate = storage.key(index);
    if (candidate && candidate.startsWith(PREFIX) && candidate !== current_key) stale.push(candidate);
  }
  for (const candidate of stale) {
    try { storage.removeItem(candidate); } catch { undefined; }
  }
}

function persist(storage: Storage, key: string, saved: string[]): boolean {
  try {
    storage.setItem(key, `[${saved.join(',')}]`);
    return true;
  } catch {
    prune_stale_keys(storage, key);
  }
  const trimmed = [...saved];
  while (trimmed.length > 0) {
    try {
      storage.setItem(key, `[${trimmed.join(',')}]`);
      return true;
    } catch {
      trimmed.shift();
    }
  }
  try {
    if (storage.removeItem) storage.removeItem(key);
    else storage.setItem(key, '[]');
    return true;
  } catch {
    return false;
  }
}

export function create_responses(storage?: Storage, profile: number | null = null) {
  const key = `${KEY}:${profile}`;
  const entries = new Map<string, unknown>();
  let loaded = false;
  let dirty = false;
  let generation = 0;

  function load() {
    if (loaded) return;
    loaded = true;
    try {
      const saved = storage?.getItem(key);
      if (!saved) return;
      const parsed: unknown = JSON.parse(saved);
      if (!Array.isArray(parsed)) return;
      for (const entry of parsed.slice(-LIMIT)) {
        if (is_valid_entry(entry)) entries.set(entry[0], entry[1]);
      }
    } catch {
      entries.clear();
    }
  }

  return {
    generation() {
      return generation;
    },
    get<T>(url: string): T | undefined {
      load();
      const value = entries.get(url);
      if (value !== undefined) {
        entries.delete(url);
        entries.set(url, value);
      }
      return value as T | undefined;
    },
    set(url: string, value: unknown) {
      load();
      entries.delete(url);
      entries.set(url, value);
      if (entries.size > LIMIT) entries.delete(entries.keys().next().value!);
      dirty = true;
    },
    delete(url: string) {
      load();
      dirty = entries.delete(url) || dirty;
    },
    clear() {
      loaded = true;
      entries.clear();
      dirty = false;
      generation += 1;
      try {
        if (storage?.removeItem) storage.removeItem(key);
        else storage?.setItem(key, '[]');
      } catch { undefined; }
    },
    flush() {
      if (!storage || !dirty) return;
      const saved: string[] = [];
      let length = 2;
      for (const entry of [...entries].reverse()) {
        const json = JSON.stringify(entry);
        if (length + json.length + 1 > MAX_LENGTH) continue;
        saved.unshift(json);
        length += json.length + 1;
      }
      if (persist(storage, key, saved)) dirty = false;
    },
  };
}

export const responses = create_responses(session_storage(), active_session?.profile ?? null);
const FLUSH_DELAY = 2000;
let timer: ReturnType<typeof setTimeout> | undefined;

export function remember(url: string, value: unknown) {
  responses.set(url, value);
  if (typeof window === 'undefined') return;
  clearTimeout(timer);
  timer = setTimeout(() => responses.flush(), FLUSH_DELAY);
}

if (typeof window !== 'undefined') window.addEventListener('pagehide', () => responses.flush());
