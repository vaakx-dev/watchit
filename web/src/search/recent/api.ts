import { send } from '../../catalog/client';
import type { RecentSearches } from '../../generated/library/RecentSearches';

const URL = '/api/searches';

let current: readonly string[] | null = null;
let sequence = 0;
const listeners = new Set<() => void>();

function publish(searches: readonly string[]) {
  current = searches;
  for (const listener of listeners) listener();
}

function save(operation: Promise<RecentSearches>, token: number) {
  return operation
    .then(data => {
      if (token === sequence) publish(data.searches);
    })
    .catch(() => undefined);
}

export function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export function recent_searches() {
  return current;
}

export function recent_search_version() {
  return sequence;
}

export function set_recent_searches(searches: readonly string[], token?: number) {
  if (token !== undefined && token !== sequence) return;
  publish(searches);
}

export function remember_search(query: string) {
  const token = ++sequence;
  return save(send<RecentSearches>(URL, 'POST', { query: query.trim() }), token);
}

export function forget_search(query: string) {
  const token = ++sequence;
  if (current) publish(current.filter(search => search !== query));
  return save(send<RecentSearches>(`${URL}?query=${encodeURIComponent(query)}`, 'DELETE'), token);
}

export function clear_searches() {
  const token = ++sequence;
  publish([]);
  return save(send<RecentSearches>(URL, 'DELETE'), token);
}
