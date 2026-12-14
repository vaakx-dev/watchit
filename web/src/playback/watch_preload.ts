import { prefetch_fresh, read } from '../catalog/client';
import { TITLE_ID } from '../catalog/identity';
import { local_files_url, search_url } from '../torrents/api';
import { client_profile } from './engine/client_profile';

let watch_page_loader: Promise<typeof import('./watch_page')> | null = null;

export function load_watch_page() {
  watch_page_loader ??= import('./watch_page');
  return watch_page_loader;
}

export function watch_target_id(href: string | null | undefined): string | null {
  if (!href || !href.startsWith('#/watch/')) return null;
  const raw = href.slice('#/watch/'.length).split('?')[0];
  if (!raw) return null;
  try {
    const id = decodeURIComponent(raw);
    return TITLE_ID.test(id) ? id : null;
  } catch {
    return null;
  }
}

export function preload_watch(title_id?: string | null, { prefetch_title = false } = {}) {
  void load_watch_page();
  void client_profile();
  if (!title_id || !TITLE_ID.test(title_id)) return;
  if (prefetch_title) void read(`/api/titles/${encodeURIComponent(title_id)}`).catch(() => undefined);
  prefetch_fresh(local_files_url(title_id));
  prefetch_fresh(search_url(title_id));
}
