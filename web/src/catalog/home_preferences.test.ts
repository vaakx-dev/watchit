import { describe, expect, it } from 'vitest';
import {
  create_onboarding_home_preferences,
  DEFAULT_HOME_ROWS,
  has_saved_home_preferences,
  home_preferences_key,
  LEGACY_HOME_PREFERENCES,
  move_home_row,
  normalize_home_preferences,
  read_home_preferences,
  save_home_preferences,
  toggle_home_row,
} from './home_preferences';

function memory_storage() {
  const store = new Map<string, string>();
  return {
    getItem(key: string) {
      return store.get(key) ?? null;
    },
    setItem(key: string, value: string) {
      store.set(key, value);
    },
  };
}

describe('home_preferences', () => {
  it('returns legacy defaults for existing profiles without saved preferences', () => {
    const storage = memory_storage();
    expect(has_saved_home_preferences(1, storage)).toBe(false);
    const prefs = read_home_preferences(1, storage);
    expect(prefs.featured_banner).toBe(true);
    expect(prefs.rows.filter(row => row.visible).map(row => row.id)).toEqual(['trending', 'want']);
    expect(prefs.favorite_ids).toEqual([]);
  });

  it('persists preferences independently per profile', () => {
    const storage = memory_storage();
    const profile_one = {
      featured_banner: false,
      rows: toggle_home_row(move_home_row(DEFAULT_HOME_ROWS, 2, -1), 'picked'),
      favorite_ids: ['tt11280740', 'tt9253284'],
    };
    save_home_preferences(1, profile_one, storage);

    expect(has_saved_home_preferences(1, storage)).toBe(true);
    expect(has_saved_home_preferences(2, storage)).toBe(false);

    const loaded_one = read_home_preferences(1, storage);
    expect(loaded_one.featured_banner).toBe(false);
    expect(loaded_one.rows.map(row => row.id)).toEqual(['picked', 'top_rated', 'trending', 'new_releases', 'want']);
    expect(loaded_one.rows.find(row => row.id === 'picked')?.visible).toBe(false);
    expect(loaded_one.favorite_ids).toEqual(['tt11280740', 'tt9253284']);

    const loaded_two = read_home_preferences(2, storage);
    expect(loaded_two).toEqual(LEGACY_HOME_PREFERENCES);
  });

  it('normalizes partial, duplicate, and unknown rows without losing canonical rows', () => {
    const normalized = normalize_home_preferences({
      featured_banner: false,
      rows: [
        { id: 'new_releases', visible: true },
        { id: 'unknown_row', visible: true },
        { id: 'new_releases', visible: false },
        { id: 'want', visible: true },
      ],
      favorite_ids: ['tt1', '', 'tt1', 42, 'tt2'],
    }, create_onboarding_home_preferences());

    expect(normalized.featured_banner).toBe(false);
    expect(normalized.rows.map(row => [row.id, row.visible])).toEqual([
      ['new_releases', true],
      ['want', true],
      ['picked', true],
      ['trending', true],
      ['top_rated', true],
    ]);
    expect(normalized.favorite_ids).toEqual(['tt1', 'tt2']);
  });

  it('falls back to legacy defaults when stored JSON is invalid', () => {
    const storage = memory_storage();
    storage.setItem(home_preferences_key(7), '{broken');
    expect(read_home_preferences(7, storage)).toEqual(LEGACY_HOME_PREFERENCES);
  });

  it('moves and toggles rows without mutating the input array', () => {
    const original = DEFAULT_HOME_ROWS.map(row => ({ ...row }));
    const moved = move_home_row(original, 0, 1);
    expect(moved.map(row => row.id)).toEqual(['trending', 'picked', 'top_rated', 'new_releases', 'want']);
    expect(original.map(row => row.id)).toEqual(['picked', 'trending', 'top_rated', 'new_releases', 'want']);

    const clamped = move_home_row(original, 0, -1);
    expect(clamped.map(row => row.id)).toEqual(original.map(row => row.id));

    const toggled = toggle_home_row(original, 'want');
    expect(toggled.find(row => row.id === 'want')?.visible).toBe(true);
    expect(original.find(row => row.id === 'want')?.visible).toBe(false);
  });
});
