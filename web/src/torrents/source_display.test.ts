import { describe, expect, it } from 'vitest';
import type { TorrentResult } from './types';
import {
  filter_quick_sources,
  quality_title,
  recommended_reason,
  source_pills,
  speed_indicator,
  technical_details,
} from './source_display';

function make_result(overrides: Partial<TorrentResult> = {}): TorrentResult {
  const resolution = overrides.resolution !== undefined ? overrides.resolution : '1080p';
  const quality_label = overrides.quality_label ?? (resolution === '2160p' ? '4K' : resolution ?? 'Unknown');
  return {
    info_hash: 'abc123',
    file_index: 0,
    name: 'Show.S01E01.1080p.WEB-DL.x265',
    filename: 'Show.S01E01.1080p.WEB-DL.x265.mkv',
    resolution,
    hdr: [],
    video_codec: 'HEVC',
    audio: 'DDP 5.1',
    size_bytes: 1_500_000_000,
    seeders: 120,
    site: 'Torrentio',
    languages: ['en'],
    season_pack: false,
    quality_label,
    health: 'fast',
    summary: '1080p · Fast',
    recommended_reason: null,
    tags: [],
    ...overrides,
  };
}

describe('source_display', () => {
  it('prefers server quality_label and falls back to resolution', () => {
    expect(quality_title('720p', '4K')).toBe('4K UHD');
    expect(quality_title(null, 'SD')).toBe('SD');
    expect(quality_title('2160p')).toBe('4K UHD');
    expect(quality_title('1080p')).toBe('1080p HD');
    expect(quality_title('720p')).toBe('720p HD');
    expect(quality_title('480p')).toBe('480p SD');
    expect(quality_title(null)).toBe('Standard');
  });

  it('prefers server health and falls back to seeder counts', () => {
    expect(speed_indicator(12, 'fast')).toEqual({ tone: 'fast', label: 'Fast · 12 seeds' });
    expect(speed_indicator(null, 'good')).toEqual({ tone: 'good', label: 'Good' });
    expect(speed_indicator(3, 'poor')).toEqual({ tone: 'slow', label: 'Slow · 3 seeds' });
    expect(speed_indicator(142)).toEqual({ tone: 'fast', label: 'Fast · 142 seeds' });
    expect(speed_indicator(28)).toEqual({ tone: 'good', label: 'Good · 28 seeds' });
    expect(speed_indicator(4)).toEqual({ tone: 'slow', label: 'Slow · 4 seeds' });
    expect(speed_indicator(1)).toEqual({ tone: 'slow', label: 'Slow · 1 seed' });
    expect(speed_indicator(0)).toEqual({ tone: 'slow', label: 'No seeds' });
    expect(speed_indicator(null)).toEqual({ tone: 'unknown', label: 'Availability unknown' });
  });

  it('prefers server tags and falls back to deduplicated local pills', () => {
    expect(source_pills({ hdr: [], tags: ['Downloaded', 'Same season pack', 'HDR', 'Small file', 'HDR'] })).toEqual([
      { label: 'Downloaded', tone: 'ready' },
      { label: 'Same season pack', tone: 'pack' },
      { label: 'HDR', tone: 'hdr' },
      { label: 'Small file', tone: 'ready' },
    ]);
    expect(source_pills({ hdr: ['HDR', 'HDR', 'Dolby Vision'], season_pack: true, downloaded: true })).toEqual([
      { label: 'Downloaded', tone: 'ready' },
      { label: 'HDR', tone: 'hdr' },
      { label: 'Dolby Vision', tone: 'hdr' },
      { label: 'Season pack', tone: 'pack' },
    ]);
  });

  it('prefers server recommended_reason and falls back cleanly', () => {
    expect(recommended_reason({ recommended_reason: 'Best balance · Fast start', local: true })).toBe('Best balance · Fast start');
    expect(recommended_reason({ local: true, season_pack: true, seeders: 200 })).toBe('Already downloaded');
    expect(recommended_reason({ season_pack: true, seeders: 200 })).toBe('Same season pack');
    expect(recommended_reason({ resolution: '1080p', seeders: 80 })).toBe('Best balance · Fast start');
    expect(recommended_reason({ resolution: '2160p', seeders: 80 })).toBe('Fast start');
    expect(recommended_reason({ resolution: '720p', seeders: 5 })).toBe('Best match');
  });

  it('filters quick source presets without mutating the input array', () => {
    const list = [
      make_result({ info_hash: 'h4k', resolution: '2160p', size_bytes: 8_000_000_000 }),
      make_result({ info_hash: 'h1080-big', resolution: '1080p', size_bytes: 3_000_000_000 }),
      make_result({ info_hash: 'h720-small', resolution: '720p', size_bytes: 700_000_000 }),
      make_result({ info_hash: 'h1080-mid', resolution: '1080p', size_bytes: 1_400_000_000 }),
      make_result({ info_hash: 'h-unknown', resolution: '1080p', size_bytes: null }),
    ];
    const original_order = list.map(item => item.info_hash);

    expect(filter_quick_sources(list, 'all').map(item => item.info_hash)).toEqual(original_order);
    expect(filter_quick_sources(list, '1080p').map(item => item.info_hash)).toEqual(['h1080-big', 'h1080-mid', 'h-unknown']);
    expect(filter_quick_sources(list, '4k').map(item => item.info_hash)).toEqual(['h4k']);
    expect(filter_quick_sources(list, 'smallest').map(item => item.info_hash)).toEqual(['h720-small', 'h1080-mid', 'h1080-big', 'h4k', 'h-unknown']);
    expect(list.map(item => item.info_hash)).toEqual(original_order);
  });

  it('extracts technical details cleanly for the expandable details view', () => {
    expect(technical_details(make_result({ languages: ['en', 'es'] }))).toEqual(['HEVC', 'DDP 5.1', 'Torrentio', 'English / Spanish']);
    expect(technical_details(make_result({ video_codec: null, audio: null, site: null, languages: [] }))).toEqual([]);
  });
});
