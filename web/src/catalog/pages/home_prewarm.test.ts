import { describe, expect, it } from 'vitest';
import type { LibraryItem } from '../../library/types';
import type { CatalogEntry, EpisodeEntry } from '../types';
import { should_prewarm, top_prewarm_target } from './home_prewarm';

const series: CatalogEntry = { id: 'tt0903747', title: 'Breaking Bad', year: 2008, artwork: '', genres: ['Drama'], kind: 'series', anime: false, imdb_rating: 9.5 };
const episode: EpisodeEntry = { ...series, id: 'tt0903747:1:4', title: 'Cancer Man', kind: 'episode', season: 1, episode: 4, synopsis: '' };
const movie: CatalogEntry = { ...series, id: 'tt1160419', title: 'Dune', kind: 'movie' };

function make_item(title: CatalogEntry, next: EpisodeEntry | null): LibraryItem {
  const is_series = title.kind === 'series';
  return {
    title,
    entry: { id: title.id, rating: null, status: 'watching', favorite: false, recommended: false, saved: false, last_opened_at: null },
    opened_at: null,
    resume: null,
    status_changed_at: null,
    minutes: 47,
    seasons: is_series ? 5 : null,
    season_episodes: null,
    progress: is_series ? { last: null, next, resume: null, opened_at: null } : null,
  };
}

describe('home_prewarm', () => {
  it('picks only the top Continue Watching episode or movie target', () => {
    expect(top_prewarm_target([])).toBeNull();

    const show_item = make_item(series, episode);
    const movie_item = make_item(movie, null);
    expect(top_prewarm_target([show_item, movie_item])).toBe('tt0903747:1:4');
    expect(top_prewarm_target([movie_item, show_item])).toBe('tt1160419');
    expect(top_prewarm_target([make_item(series, null)])).toBeNull();
  });

  it('guards against disabled setting, missing target, already downloaded, and duplicate requests', () => {
    expect(should_prewarm({ enabled: true, target_id: 'tt1:1:4', already_downloaded: false, already_requested: false })).toBe(true);
    expect(should_prewarm({ enabled: false, target_id: 'tt1:1:4', already_downloaded: false, already_requested: false })).toBe(false);
    expect(should_prewarm({ enabled: true, target_id: null, already_downloaded: false, already_requested: false })).toBe(false);
    expect(should_prewarm({ enabled: true, target_id: 'tt1:1:4', already_downloaded: true, already_requested: false })).toBe(false);
    expect(should_prewarm({ enabled: true, target_id: 'tt1:1:4', already_downloaded: false, already_requested: true })).toBe(false);
  });
});
