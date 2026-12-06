import { describe, expect, it } from 'vitest';
import { clean_result_message, storage_breakdown } from '../settings/downloads/storage_panel';
import { clamp_ahead_count, find_followed, follow_label } from './follow';
import type { FollowedShow, StorageSummary } from './types';

describe('follow show helpers', () => {
  it('clamps ahead counts to 1..5 and formats follow labels', () => {
    expect(clamp_ahead_count(0)).toBe(1);
    expect(clamp_ahead_count(3)).toBe(3);
    expect(clamp_ahead_count(12)).toBe(5);

    const show: FollowedShow = { series_id: 'tt0903747', ahead_count: 2, quality_profile: 'balanced', created_at: 100 };
    expect(find_followed([show], 'tt0903747')).toEqual(show);
    expect(find_followed([show], 'tt9999999')).toBeNull();
    expect(follow_label(null)).toBe('Follow');
    expect(follow_label(show)).toBe('Following · 2 ahead');
  });
});

describe('storage control center helpers', () => {
  it('computes bounded percentage bars and formats clean results', () => {
    const summary: StorageSummary = {
      stream_cache_bytes: 10 * 1024 ** 3,
      stream_cache_budget_bytes: 50 * 1024 ** 3,
      downloads_bytes: 25 * 1024 ** 3,
      watched_reclaimable_bytes: 5 * 1024 ** 3,
      watched_reclaimable_count: 2,
      pinned_count: 1,
      total_transfers: 4,
    };

    const bar = storage_breakdown(summary);
    expect(bar.cache_percent).toBe(20);
    expect(bar.downloads_percent).toBe(50);
    expect(bar.reclaimable_percent).toBe(10);
    expect(bar.budget_label).toContain('/');

    expect(clean_result_message({ removed_count: 0, freed_bytes: 0, storage: summary })).toBe('Nothing to clean right now.');
    expect(clean_result_message({ removed_count: 1, freed_bytes: 2_000_000_000, storage: summary })).toContain('Cleaned 1 item');
    expect(clean_result_message({ removed_count: 3, freed_bytes: 4_500_000_000, storage: summary })).toContain('Cleaned 3 items');
  });
});
