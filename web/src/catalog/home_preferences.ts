import { useSyncExternalStore } from 'react';
import { read_storage, write_storage } from '../platform/storage';
import { active_session } from '../profiles/session';
import type { Profile } from '../profiles/types';

export type HomeRowId = 'picked' | 'trending' | 'top_rated' | 'new_releases' | 'want';

export interface HomeRowConfig {
  id: HomeRowId;
  label: string;
  visible: boolean;
}

export interface HomePreferences {
  featured_banner: boolean;
  rows: readonly HomeRowConfig[];
  favorite_ids: readonly string[];
}

export const HOME_ROW_IDS: readonly HomeRowId[] = ['picked', 'trending', 'top_rated', 'new_releases', 'want'];

export const HOME_ROW_LABELS: Readonly<Record<HomeRowId, string>> = {
  picked: 'Picked for you',
  trending: 'Trending now',
  top_rated: 'Top rated',
  new_releases: 'New releases',
  want: 'Want to watch',
};

export const DEFAULT_HOME_ROWS: readonly HomeRowConfig[] = [
  { id: 'picked', label: HOME_ROW_LABELS.picked, visible: true },
  { id: 'trending', label: HOME_ROW_LABELS.trending, visible: true },
  { id: 'top_rated', label: HOME_ROW_LABELS.top_rated, visible: true },
  { id: 'new_releases', label: HOME_ROW_LABELS.new_releases, visible: true },
  { id: 'want', label: HOME_ROW_LABELS.want, visible: false },
];

export const LEGACY_HOME_PREFERENCES: HomePreferences = {
  featured_banner: true,
  rows: [
    { id: 'trending', label: HOME_ROW_LABELS.trending, visible: true },
    { id: 'want', label: HOME_ROW_LABELS.want, visible: true },
    { id: 'picked', label: HOME_ROW_LABELS.picked, visible: false },
    { id: 'top_rated', label: HOME_ROW_LABELS.top_rated, visible: false },
    { id: 'new_releases', label: HOME_ROW_LABELS.new_releases, visible: false },
  ],
  favorite_ids: [],
};

const STORAGE_PREFIX = 'watchit.home.';
const ROW_ID_SET = new Set<string>(HOME_ROW_IDS);
const cache = new Map<number, HomePreferences>();
const listeners = new Set<() => void>();

function is_home_row_id(value: unknown): value is HomeRowId {
  return typeof value === 'string' && ROW_ID_SET.has(value);
}

function unique_strings(values: unknown): string[] {
  if (!Array.isArray(values)) return [];
  const seen = new Set<string>();
  const result: string[] = [];
  for (const item of values) {
    if (typeof item !== 'string' || !item || seen.has(item)) continue;
    seen.add(item);
    result.push(item);
  }
  return result;
}

export function normalize_home_rows(input: unknown, fallback: readonly HomeRowConfig[] = DEFAULT_HOME_ROWS): HomeRowConfig[] {
  const seen = new Set<HomeRowId>();
  const normalized: HomeRowConfig[] = [];

  if (Array.isArray(input)) {
    for (const item of input) {
      if (!item || typeof item !== 'object') continue;
      const candidate = item as { id?: unknown; visible?: unknown };
      if (!is_home_row_id(candidate.id) || seen.has(candidate.id)) continue;
      seen.add(candidate.id);
      const fallback_row = fallback.find(row => row.id === candidate.id);
      normalized.push({
        id: candidate.id,
        label: HOME_ROW_LABELS[candidate.id],
        visible: typeof candidate.visible === 'boolean' ? candidate.visible : (fallback_row?.visible ?? false),
      });
    }
  }

  for (const row of fallback) {
    if (seen.has(row.id)) continue;
    seen.add(row.id);
    normalized.push({ id: row.id, label: HOME_ROW_LABELS[row.id], visible: row.visible });
  }

  return normalized;
}

export function normalize_home_preferences(input: unknown, fallback: HomePreferences = LEGACY_HOME_PREFERENCES): HomePreferences {
  if (!input || typeof input !== 'object') return fallback;
  const candidate = input as { featured_banner?: unknown; rows?: unknown; favorite_ids?: unknown };
  return {
    featured_banner: typeof candidate.featured_banner === 'boolean' ? candidate.featured_banner : fallback.featured_banner,
    rows: normalize_home_rows(candidate.rows, fallback.rows),
    favorite_ids: unique_strings(candidate.favorite_ids),
  };
}

export function create_onboarding_home_preferences(favorite_ids: readonly string[] = []): HomePreferences {
  return {
    featured_banner: true,
    rows: DEFAULT_HOME_ROWS.map(row => ({ ...row })),
    favorite_ids: unique_strings(favorite_ids),
  };
}

export function move_home_row(rows: readonly HomeRowConfig[], index: number, delta: -1 | 1): HomeRowConfig[] {
  const target = index + delta;
  if (index < 0 || index >= rows.length || target < 0 || target >= rows.length) {
    return rows.map(row => ({ ...row }));
  }
  const next = rows.map(row => ({ ...row }));
  const [moved] = next.splice(index, 1);
  if (moved) next.splice(target, 0, moved);
  return next;
}

export function toggle_home_row(rows: readonly HomeRowConfig[], id: HomeRowId): HomeRowConfig[] {
  return rows.map(row => (row.id === id ? { ...row, visible: !row.visible } : { ...row }));
}

export function home_preferences_key(profile_id: number): string {
  return `${STORAGE_PREFIX}${profile_id}`;
}

export function active_home_profile_id(profile?: Pick<Profile, 'id'> | null): number {
  return profile?.id ?? active_session?.profile ?? 1;
}

export function has_saved_home_preferences(profile_id: number, storage?: Pick<Storage, 'getItem'>): boolean {
  return read_storage(home_preferences_key(profile_id), storage) !== null;
}

function load_home_preferences(profile_id: number, storage?: Pick<Storage, 'getItem'>): HomePreferences {
  const raw = read_storage(home_preferences_key(profile_id), storage);
  if (!raw) return LEGACY_HOME_PREFERENCES;
  try {
    return normalize_home_preferences(JSON.parse(raw), LEGACY_HOME_PREFERENCES);
  } catch {
    return LEGACY_HOME_PREFERENCES;
  }
}

export function read_home_preferences(profile_id: number, storage?: Pick<Storage, 'getItem'>): HomePreferences {
  if (storage) return load_home_preferences(profile_id, storage);
  const cached = cache.get(profile_id);
  if (cached) return cached;
  const loaded = load_home_preferences(profile_id);
  cache.set(profile_id, loaded);
  return loaded;
}

export function save_home_preferences(
  profile_id: number,
  preferences: HomePreferences,
  storage?: Pick<Storage, 'setItem'>,
): HomePreferences {
  const normalized = normalize_home_preferences(preferences, create_onboarding_home_preferences());
  write_storage(home_preferences_key(profile_id), JSON.stringify(normalized), storage);
  if (!storage) {
    cache.set(profile_id, normalized);
    for (const listener of listeners) listener();
  }
  return normalized;
}

export function reset_home_preferences_cache() {
  cache.clear();
}

function handle_storage(event: StorageEvent) {
  if (event.key === null) {
    cache.clear();
    for (const listener of listeners) listener();
    return;
  }
  if (!event.key.startsWith(STORAGE_PREFIX)) return;
  const profile_id = Number(event.key.slice(STORAGE_PREFIX.length));
  if (!Number.isInteger(profile_id)) return;
  cache.delete(profile_id);
  for (const listener of listeners) listener();
}

let listening = false;

function subscribe(listener: () => void) {
  listeners.add(listener);
  if (!listening && typeof window !== 'undefined') {
    window.addEventListener('storage', handle_storage);
    listening = true;
  }
  return () => {
    listeners.delete(listener);
    if (listening && listeners.size === 0 && typeof window !== 'undefined') {
      window.removeEventListener('storage', handle_storage);
      listening = false;
    }
  };
}

export function use_home_preferences(profile_id: number): HomePreferences {
  return useSyncExternalStore(subscribe, () => read_home_preferences(profile_id));
}
