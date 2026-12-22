import { describe, expect, it } from 'vitest';
import { parse_episode_id, series_id_of } from './identity';

describe('catalog identity', () => {
  it('extracts the series id from movie and episode ids', () => {
    expect(series_id_of('tt0133093')).toBe('tt0133093');
    expect(series_id_of('tt0903747:1:2')).toBe('tt0903747');
    expect(series_id_of('tt0903747:0:1')).toBe('tt0903747');
  });

  it('parses valid episode ids including season 0 specials', () => {
    expect(parse_episode_id('tt0903747:1:2')).toEqual({
      series_id: 'tt0903747',
      season: 1,
      episode: 2,
    });
    expect(parse_episode_id('tt0903747:0:1')).toEqual({
      series_id: 'tt0903747',
      season: 0,
      episode: 1,
    });
  });

  it('returns null for movies and malformed episode ids', () => {
    expect(parse_episode_id('tt0133093')).toBeNull();
    expect(parse_episode_id('tt0903747:1')).toBeNull();
    expect(parse_episode_id('tt0903747:1:2:3')).toBeNull();
    expect(parse_episode_id('tt0903747:a:2')).toBeNull();
    expect(parse_episode_id(':1:2')).toBeNull();
  });
});
