import { useEffect, useSyncExternalStore } from 'react';
import { IMDB_ID, TITLE_ID } from '../catalog/identity';
import type { CatalogKind } from '../catalog/types';
import { SHELVES, type Shelf } from '../library/types';
import { discover_href, parse_discover, type DiscoverQuery } from './discover';
import { parse_rankings, type RankingsQuery } from './rankings';
import { ensure_navigation_listeners, sync_navigation_entry } from './scroll';

export type Route =
  | { view: 'tonight' | 'profiles' | 'missing' }
  | { view: 'rankings' | 'rate'; query: RankingsQuery }
  | { view: 'downloads'; show: string | null }
  | { view: 'settings'; section: string | null }
  | { view: 'discover'; query: DiscoverQuery }
  | { view: 'mine'; shelf: Shelf }
  | { view: 'search'; query: string }
  | { view: 'title'; id: string }
  | { view: 'watch'; id: string; pc?: string };

export function search_route(query: string) {
  return query ? `#/search?${new URLSearchParams({ q: query })}` : '#/search';
}

export function discover_route(kind: CatalogKind) {
  return discover_href({ kind });
}

export function mine_route(shelf: Shelf) {
  return shelf === 'recent' ? '#/mine?view=recent' : `#/mine?status=${shelf}`;
}

const LEGACY: Record<string, string> = {
  '/movies': discover_route('movie'),
  '/series': discover_route('series'),
  '/anime': discover_route('anime'),
  '/saved': mine_route('saved'),
  '/history': mine_route('recent'),
};

function split(hash: string) {
  const [pathname = '/', search = ''] = (hash.slice(1) || '/').split('?');
  return { pathname, params: new URLSearchParams(search) };
}

function mine_shelf(params: URLSearchParams): Shelf {
  if (params.get('view') === 'recent') return 'recent';
  return SHELVES.find(shelf => shelf !== 'recent' && shelf === params.get('status')) ?? 'watching';
}

export function legacy_target(hash: string): string | undefined {
  return LEGACY[split(hash).pathname];
}

function decode_route_segment(raw: string): string | null {
  try {
    return decodeURIComponent(raw);
  } catch {
    return null;
  }
}

export function parse_route(hash: string): Route {
  const target = legacy_target(hash);
  if (target) return parse_route(target);
  const { pathname, params } = split(hash);
  if (pathname === '/') return { view: 'tonight' };
  if (pathname === '/rankings') return { view: 'rankings', query: parse_rankings(params) };
  if (pathname === '/rankings/rate') return { view: 'rate', query: parse_rankings(params) };
  if (pathname === '/profiles') return { view: 'profiles' };
  const downloads = /^\/downloads(?:\/([^/]+))?$/.exec(pathname);
  const show = downloads?.[1];
  if (downloads && (!show || IMDB_ID.test(show))) return { view: 'downloads', show: show ?? null };
  const settings = /^\/settings(?:\/([a-z]+))?$/.exec(pathname);
  if (settings) return { view: 'settings', section: settings[1] ?? null };
  if (pathname === '/discover') return { view: 'discover', query: parse_discover(params) };
  if (pathname === '/mine') return { view: 'mine', shelf: mine_shelf(params) };
  if (pathname === '/search') return { view: 'search', query: params.get('q') ?? '' };
  const match = /^\/(title|watch)\/([^/]+)$/.exec(pathname);
  const id = match?.[2] ? decode_route_segment(match[2]) : null;
  if (id && TITLE_ID.exec(id)?.[0] === id) {
    if (match?.[1] === 'title') return { view: 'title', id };
    if (match?.[1] === 'watch') {
      const pc = params.get('pc') ?? undefined;
      return pc ? { view: 'watch', id, pc } : { view: 'watch', id };
    }
  }
  return { view: 'missing' };
}

export function section(route: Route): Route['view'] {
  return route.view === 'rate' ? 'rankings' : route.view;
}

function subscribe(notify: () => void) {
  ensure_navigation_listeners();
  function on_hash_change() {
    sync_navigation_entry();
    notify();
  }
  window.addEventListener('hashchange', on_hash_change);
  return () => window.removeEventListener('hashchange', on_hash_change);
}

export function use_route() {
  const hash = useSyncExternalStore(subscribe, () => window.location.hash);

  useEffect(() => {
    const target = legacy_target(hash);
    if (target) window.location.replace(target);
  }, [hash]);

  return parse_route(hash);
}
