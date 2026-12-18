import { expect, it } from 'vitest';
import type { TrendingEntry } from '../types';
import { needs_hero_title } from './home_hero';

function entry(overrides: Partial<TrendingEntry> = {}): TrendingEntry {
  return {
    id: 'tt0816692',
    title: 'Interstellar',
    year: 2014,
    artwork: '/api/images/poster',
    backdrop: 'https://live.metahub.space/background/large/tt0816692/img',
    synopsis: 'A crew crosses a wormhole.',
    genres: ['Sci-Fi'],
    kind: 'movie',
    anime: false,
    imdb_rating: 8.7,
    rank: 1,
    ...overrides,
  };
}

it('skips extra title fetches for movies with backdrop and synopsis', () => {
  expect(needs_hero_title(entry())).toBe(false);
  expect(needs_hero_title(undefined)).toBe(false);
});

it('fetches title details for series or incomplete trending entries', () => {
  expect(needs_hero_title(entry({ kind: 'series' }))).toBe(true);
  expect(needs_hero_title(entry({ backdrop: '' }))).toBe(true);
  expect(needs_hero_title(entry({ synopsis: '' }))).toBe(true);
});
