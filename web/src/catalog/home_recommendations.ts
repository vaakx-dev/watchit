import type { Library } from '../library/use_library';
import type { CatalogEntry } from './types';

export interface RankPickedInput {
  favorite_ids: readonly string[];
  favorite_entries?: readonly CatalogEntry[];
  related_groups: readonly (readonly CatalogEntry[])[];
  candidates: readonly CatalogEntry[];
  exclude_ids?: ReadonlySet<string>;
  limit?: number;
  current_year?: number;
}

const DEFAULT_LIMIT = 12;

export function resolve_favorite_ids(
  saved_favorite_ids: readonly string[],
  library?: Pick<Library, 'ready' | 'entries'> | null,
): string[] {
  if (library?.ready) {
    const live: string[] = [];
    for (const [id, entry] of Object.entries(library.entries ?? {})) {
      if (entry.favorite) live.push(id);
    }
    return live;
  }

  const seen = new Set<string>();
  const fallback: string[] = [];
  for (const id of saved_favorite_ids) {
    if (!id || seen.has(id)) continue;
    seen.add(id);
    fallback.push(id);
  }
  return fallback;
}

export function rank_picked_entries({
  favorite_ids,
  favorite_entries = [],
  related_groups,
  candidates,
  exclude_ids,
  limit = DEFAULT_LIMIT,
  current_year = new Date().getFullYear(),
}: RankPickedInput): CatalogEntry[] {
  const favorite_set = new Set(favorite_ids);
  const pool = new Map<string, { entry: CatalogEntry; order: number }>();
  const related_hits = new Map<string, number>();
  const genre_weights = new Map<string, number>();

  let order = 0;

  function add_to_pool(entry: CatalogEntry) {
    if (!pool.has(entry.id)) {
      pool.set(entry.id, { entry, order: order++ });
    }
  }

  for (const entry of favorite_entries) {
    for (const genre of entry.genres) {
      genre_weights.set(genre, (genre_weights.get(genre) ?? 0) + 2);
    }
  }

  for (const group of related_groups) {
    const seen_in_group = new Set<string>();
    for (const entry of group) {
      add_to_pool(entry);
      if (seen_in_group.has(entry.id)) continue;
      seen_in_group.add(entry.id);
      related_hits.set(entry.id, (related_hits.get(entry.id) ?? 0) + 1);
      for (const genre of entry.genres) {
        genre_weights.set(genre, (genre_weights.get(genre) ?? 0) + 1);
      }
    }
  }

  for (const entry of candidates) {
    add_to_pool(entry);
  }

  const max_genre_weight = Math.max(1, ...genre_weights.values());

  function score(entry: CatalogEntry): number {
    const hits = related_hits.get(entry.id) ?? 0;
    let genre_score = 0;
    for (const genre of entry.genres) {
      genre_score += (genre_weights.get(genre) ?? 0) / max_genre_weight;
    }
    const rating_score = (entry.imdb_rating ?? 0) * 1.5;
    const recency_bonus = entry.year !== null && entry.year >= current_year - 3 ? 2 : 0;
    return hits * 40 + genre_score * 8 + rating_score + recency_bonus;
  }

  const scored: { entry: CatalogEntry; score: number; order: number }[] = [];
  for (const { entry, order: item_order } of pool.values()) {
    if (favorite_set.has(entry.id)) continue;
    if (exclude_ids?.has(entry.id)) continue;
    scored.push({ entry, score: score(entry), order: item_order });
  }

  scored.sort((left, right) => {
    if (right.score !== left.score) return right.score - left.score;
    const right_rating = right.entry.imdb_rating ?? 0;
    const left_rating = left.entry.imdb_rating ?? 0;
    if (right_rating !== left_rating) return right_rating - left_rating;
    return left.order - right.order;
  });

  return scored.slice(0, limit).map(item => item.entry);
}
