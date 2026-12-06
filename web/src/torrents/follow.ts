import { useCallback, useEffect, useState } from 'react';
import { follow_show, list_followed, unfollow_show } from './api';
import type { FollowedShow } from './types';

export const AHEAD_COUNTS = [1, 2, 3, 4, 5] as const;
export const DEFAULT_AHEAD_COUNT = 2;

export function clamp_ahead_count(value: number): number {
  return Math.min(Math.max(Math.round(value), 1), 5);
}

export function find_followed(shows: readonly FollowedShow[], series_id: string): FollowedShow | null {
  return shows.find(show => show.series_id === series_id) ?? null;
}

export function follow_label(followed: FollowedShow | null): string {
  if (!followed) return 'Follow';
  return `Following · ${followed.ahead_count} ahead`;
}

export function use_followed_show(series_id: string) {
  const [followed, set_followed] = useState<FollowedShow | null>(null);
  const [busy, set_busy] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    void list_followed(controller.signal)
      .then(data => { if (!controller.signal.aborted) set_followed(find_followed(data.shows, series_id)); })
      .catch(() => undefined);
    return () => controller.abort();
  }, [series_id]);

  const follow = useCallback(async (ahead_count = DEFAULT_AHEAD_COUNT) => {
    set_busy(true);
    try {
      const saved = await follow_show(series_id, { ahead_count: clamp_ahead_count(ahead_count) });
      set_followed(saved);
    } finally {
      set_busy(false);
    }
  }, [series_id]);

  const unfollow = useCallback(async () => {
    set_busy(true);
    try {
      await unfollow_show(series_id);
      set_followed(null);
    } finally {
      set_busy(false);
    }
  }, [series_id]);

  return { followed, busy, follow, unfollow };
}
