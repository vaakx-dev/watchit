import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import type { Library } from '../library/use_library';
import { get_region_revision, subscribe_region_changed } from '../region/regions';
import { use_catalog } from './api';
import { read } from './client';
import { rank_picked_entries, resolve_favorite_ids } from './home_recommendations';
import type { CatalogEntry, RelatedTitles } from './types';
import { use_trending } from './use_trending';

const MAX_FAVORITE_SEEDS = 5;
const TOP_RATED_QUERY = { sort: 'top_rated', kind: 'all', page: 1 } as const;

export interface PickedResult {
  items: CatalogEntry[];
  loading: boolean;
  has_favorites: boolean;
}

export function use_picked(
  favorite_ids: readonly string[],
  library?: Library | null,
  extra_candidates: readonly CatalogEntry[] = [],
  limit = 12,
): PickedResult {
  const effective_favorite_ids = useMemo(
    () => resolve_favorite_ids(favorite_ids, library),
    [favorite_ids, library],
  );

  const region_revision = useSyncExternalStore(subscribe_region_changed, get_region_revision, get_region_revision);
  const seed_key = effective_favorite_ids.slice(0, MAX_FAVORITE_SEEDS).join(',');
  const fetch_key = seed_key ? `${seed_key}:${region_revision}` : '';
  const trending = use_trending({});
  const top_rated = use_catalog(TOP_RATED_QUERY);

  const [related_state, set_related_state] = useState<{ key: string; groups: CatalogEntry[][]; loading: boolean }>({
    key: '',
    groups: [],
    loading: false,
  });

  useEffect(() => {
    if (!seed_key) {
      set_related_state({ key: '', groups: [], loading: false });
      return;
    }
    const ids = seed_key.split(',');
    const controller = new AbortController();
    set_related_state({ key: fetch_key, groups: [], loading: true });

    void Promise.allSettled(
      ids.map(id => read<RelatedTitles>(`/api/titles/${encodeURIComponent(id)}/related`, controller.signal)),
    ).then(results => {
      if (controller.signal.aborted) return;
      const groups: CatalogEntry[][] = [];
      for (const result of results) {
        if (result.status !== 'fulfilled') continue;
        const items = [...(result.value.franchise?.items ?? []), ...result.value.similar];
        if (items.length) groups.push(items);
      }
      set_related_state({ key: fetch_key, groups, loading: false });
    });

    return () => controller.abort();
  }, [seed_key, fetch_key]);

  const candidates = useMemo(() => {
    const trending_items = trending.resource.status === 'ready' ? trending.resource.data.items : [];
    const top_rated_items = top_rated.resource.status === 'ready' ? top_rated.resource.data.items : [];
    return [...extra_candidates, ...top_rated_items, ...trending_items];
  }, [extra_candidates, top_rated.resource, trending.resource]);

  const favorite_entries = useMemo(() => {
    if (!effective_favorite_ids.length) return [];
    const wanted = new Set(effective_favorite_ids);
    const matched: CatalogEntry[] = [];
    const seen = new Set<string>();
    for (const entry of candidates) {
      if (!wanted.has(entry.id) || seen.has(entry.id)) continue;
      seen.add(entry.id);
      matched.push(entry);
    }
    return matched;
  }, [candidates, effective_favorite_ids]);

  const exclude_ids = useMemo(() => {
    if (!library) return undefined;
    const excluded = new Set<string>();
    for (const [id, entry] of Object.entries(library.entries ?? {})) {
      if (entry.status === 'watched' || entry.status === 'dropped') excluded.add(id);
    }
    return excluded;
  }, [library]);

  const related_groups = fetch_key && related_state.key === fetch_key ? related_state.groups : [];
  const related_loading = Boolean(fetch_key) && (related_state.key !== fetch_key || related_state.loading);

  const items = useMemo(() => rank_picked_entries({
    favorite_ids: effective_favorite_ids,
    favorite_entries,
    related_groups,
    candidates,
    exclude_ids,
    limit,
  }), [effective_favorite_ids, favorite_entries, related_groups, candidates, exclude_ids, limit]);

  const catalogs_loading = trending.resource.status === 'loading' && top_rated.resource.status === 'loading';
  const loading = items.length === 0 && (related_loading || catalogs_loading);

  return {
    items,
    loading,
    has_favorites: effective_favorite_ids.length > 0,
  };
}
