import { describe, expect, it } from 'vitest';
import type { PersonalEntry } from '../library/types';
import { rank_picked_entries, resolve_favorite_ids } from './home_recommendations';
import type { CatalogEntry } from './types';

function entry(id: string, overrides: Partial<CatalogEntry> = {}): CatalogEntry {
  return {
    id,
    title: id,
    year: 2024,
    artwork: `/art/${id}.jpg`,
    genres: ['Drama'],
    kind: 'series',
    anime: false,
    imdb_rating: 8.0,
    ...overrides,
  };
}

function personal(id: string, overrides: Partial<PersonalEntry> = {}): PersonalEntry {
  return {
    id,
    status: null,
    rating: null,
    favorite: false,
    recommended: false,
    saved: false,
    last_opened_at: null,
    ...overrides,
  };
}

describe('resolve_favorite_ids', () => {
  it('treats ready library as authoritative and drops unfavourited saved IDs', () => {
    const resolved = resolve_favorite_ids(['tt-removed', 'tt-kept'], {
      ready: true,
      entries: {
        'tt-removed': personal('tt-removed', { favorite: false }),
        'tt-kept': personal('tt-kept', { favorite: true }),
        'tt-added': personal('tt-added', { favorite: true }),
      },
    });

    expect(resolved).toEqual(['tt-kept', 'tt-added']);
  });

  it('returns empty when ready library has all favourites removed', () => {
    const resolved = resolve_favorite_ids(['tt-old'], {
      ready: true,
      entries: { 'tt-old': personal('tt-old', { favorite: false }) },
    });

    expect(resolved).toEqual([]);
  });

  it('falls back to saved favourite IDs before library is ready or when absent', () => {
    expect(resolve_favorite_ids(['tt-1', 'tt-1', '', 'tt-2'], { ready: false, entries: {} })).toEqual(['tt-1', 'tt-2']);
    expect(resolve_favorite_ids(['tt-1', 'tt-2'], null)).toEqual(['tt-1', 'tt-2']);
  });
});

describe('rank_picked_entries', () => {
  it('ranks overlapping related picks above single related hits and genre matches', () => {
    const fav_a = entry('fav-a', { genres: ['Sci-Fi', 'Thriller'] });
    const fav_b = entry('fav-b', { genres: ['Sci-Fi', 'Mystery'] });
    const overlap = entry('overlap', { genres: ['Drama'], imdb_rating: 7.8 });
    const single_related = entry('single', { genres: ['Sci-Fi'], imdb_rating: 8.5 });
    const genre_match = entry('genre', { genres: ['Sci-Fi', 'Mystery'], imdb_rating: 9.0 });
    const unrelated = entry('other', { genres: ['Comedy'], imdb_rating: 8.9 });

    const ranked = rank_picked_entries({
      favorite_ids: ['fav-a', 'fav-b'],
      favorite_entries: [fav_a, fav_b],
      related_groups: [
        [overlap, single_related],
        [overlap],
      ],
      candidates: [fav_a, fav_b, genre_match, unrelated],
      current_year: 2026,
    });

    expect(ranked.map(item => item.id)).toEqual(['overlap', 'single', 'genre', 'other']);
  });

  it('excludes chosen favorites and watched or dropped titles', () => {
    const ranked = rank_picked_entries({
      favorite_ids: ['fav-1'],
      related_groups: [[entry('fav-1'), entry('watched-1'), entry('fresh-1')]],
      candidates: [entry('dropped-1'), entry('fresh-2')],
      exclude_ids: new Set(['watched-1', 'dropped-1']),
      current_year: 2026,
    });

    expect(ranked.map(item => item.id)).toEqual(['fresh-1', 'fresh-2']);
  });

  it('still produces real recommendations when optional favorites are empty', () => {
    const ranked = rank_picked_entries({
      favorite_ids: [],
      related_groups: [],
      candidates: [
        entry('lower', { imdb_rating: 7.4, year: 2018 }),
        entry('higher', { imdb_rating: 8.9, year: 2025 }),
      ],
      current_year: 2026,
    });

    expect(ranked.map(item => item.id)).toEqual(['higher', 'lower']);
  });
});
