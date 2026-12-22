import { useState } from 'react';
import { awaiting_items, use_episode_navigation } from './api';
import type { EpisodeNavigation } from './types';

export function use_season_navigation(anchor_id: string | null) {
  const [selection, set_selection] = useState<{ anchor: string | null; season: number; page: number }>();
  const [shown, set_shown] = useState<{ anchor: string | null; data: EpisodeNavigation }>();
  const active_selection = selection?.anchor === anchor_id ? { season: selection.season, page: selection.page } : undefined;
  const { resource, retry } = use_episode_navigation(anchor_id, active_selection);
  const loaded = resource.status === 'ready' ? resource.data : undefined;
  if (loaded && (shown?.anchor !== anchor_id || shown.data !== loaded)) set_shown({ anchor: anchor_id, data: loaded });
  const navigation = loaded ?? (shown?.anchor === anchor_id ? shown.data : undefined);
  const season = active_selection?.season ?? navigation?.season ?? 1;
  const failure = resource.status === 'error' ? resource.error
    : loaded && !loaded.items.length ? loaded.imports?.error ?? null : null;

  return {
    navigation,
    season,
    loading: awaiting_items(resource),
    failure,
    retry,
    select_season: (value: number) => set_selection({ anchor: anchor_id, season: value, page: 1 }),
    select_page: (page: number) => set_selection({ anchor: anchor_id, season, page }),
  };
}

export type SeasonNavigation = ReturnType<typeof use_season_navigation>;
