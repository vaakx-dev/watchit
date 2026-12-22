import { useCallback, useMemo, useSyncExternalStore } from 'react';
import { parse_episode_id, series_id_of } from '../catalog/identity';
import type { TitleResult } from '../catalog/types';
import { listen_network_changed } from '../platform/android_player';
import { IS_ANDROID_TAURI } from '../platform/platform';
import {
  delete_pc_media_download,
  fetch_pc_media,
  fetch_pc_media_downloads,
  fetch_sync_status,
  match_pc_media,
  start_pc_media_download,
  type PcDownloadProgress,
  type PcMediaItem,
} from './api';

interface PcMediaSnapshot {
  items: PcMediaItem[];
  downloads: PcDownloadProgress[];
  prefer_pc_now: boolean;
  error: string | null;
}

const EMPTY: PcMediaSnapshot = { items: [], downloads: [], prefer_pc_now: false, error: null };
const POLL_MS = 2000;

let snapshot: PcMediaSnapshot = EMPTY;
let started = false;
let download_revision = 0;
let media_revision = 0;
let poll_timer: number | null = null;
const listeners = new Set<() => void>();

function emit(next: PcMediaSnapshot) {
  snapshot = next;
  for (const listener of listeners) listener();
}

function has_active_downloads(list: readonly PcDownloadProgress[]) {
  return list.some(item => item.state === 'queued' || item.state === 'downloading');
}

function schedule_poll() {
  if (poll_timer !== null) return;
  if (!has_active_downloads(snapshot.downloads)) return;
  poll_timer = window.setTimeout(async () => {
    poll_timer = null;
    await refresh_downloads();
    schedule_poll();
  }, POLL_MS);
}

async function refresh_downloads() {
  if (!IS_ANDROID_TAURI) return;
  try {
    const revision = ++download_revision;
    const downloads = await fetch_pc_media_downloads();
    if (revision !== download_revision) return;
    emit({ ...snapshot, downloads });
    schedule_poll();
  } catch {
    return;
  }
}

async function refresh_pc_media() {
  if (!IS_ANDROID_TAURI) return;
  void refresh_downloads();
  const revision = ++media_revision;
  const [items, status] = await Promise.all([
    fetch_pc_media().catch(() => []),
    fetch_sync_status().catch(() => null),
  ]);
  const prefer_pc_now = Boolean(status?.paired && status.connection === 'lan' && status.prefer_pc_on_lan);
  if (revision === media_revision) emit({ ...snapshot, items, prefer_pc_now });
}

function ensure_started() {
  if (started || !IS_ANDROID_TAURI) return;
  started = true;
  listen_network_changed(() => {
    void refresh_pc_media();
  });
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  ensure_started();
  if (listeners.size === 1) void refresh_pc_media();
  return () => {
    listeners.delete(listener);
  };
}

function watch_pc_href(title_id: string, media_id: string): string {
  return `#/watch/${title_id}?pc=${encodeURIComponent(media_id)}`;
}

function phone_items(downloads: readonly PcDownloadProgress[]): PcMediaItem[] {
  return downloads.flatMap(copy => copy.state === 'completed' && copy.title_id ? [{
    id: copy.media_id,
    title_id: copy.title_id,
    name: copy.file_name,
    resolution: null,
    size_bytes: copy.total_bytes,
    ready: true,
    offline: true,
    stream_url: copy.stream_url,
  }] : []);
}

async function change_copy(media_id: string, operation: (id: string) => Promise<unknown>) {
  emit({ ...snapshot, error: null });
  try {
    await operation(media_id);
    await refresh_downloads();
  } catch (cause) {
    emit({ ...snapshot, error: cause instanceof Error ? cause.message : 'Could not update phone copy.' });
  }
}

function use_pc_media(title_id?: string) {
  const state = useSyncExternalStore(subscribe, () => snapshot, () => EMPTY);
  const items = useMemo(
    () => {
      const phone = phone_items(state.downloads);
      const saved = new Set(phone.map(item => item.id));
      const all = [...phone, ...state.items.filter(item => !saved.has(item.id))];
      return title_id ? match_pc_media(all, title_id) : all.filter(item => item.ready);
    },
    [state.items, state.downloads, title_id],
  );

  const progress_for = useCallback(
    (media_id: string) => state.downloads.find(item => item.media_id === media_id) ?? null,
    [state.downloads],
  );

  const download = useCallback((id: string) => change_copy(id, start_pc_media_download), []);
  const remove = useCallback((id: string) => change_copy(id, delete_pc_media_download), []);

  return {
    items,
    downloads: state.downloads,
    prefer_pc_now: items[0]?.offline || state.prefer_pc_now,
    remove,
    error: state.error,
    progress_for,
    download,
    refresh: refresh_pc_media,
  };
}

function skip_subscription() {
  return () => {};
}

function use_saved_title(title_id?: string, media_id?: string) {
  const file_name = useSyncExternalStore(media_id ? subscribe : skip_subscription,
    () => snapshot.downloads.find(copy => copy.media_id === media_id && copy.title_id === title_id && copy.state === 'completed')?.file_name,
    () => undefined);
  return useMemo((): TitleResult | undefined => {
    if (!file_name || !title_id) return undefined;
    const parsed = parse_episode_id(title_id);
    return {
      title: {
        id: title_id, title: file_name, kind: parsed ? 'episode' : 'movie',
        season: parsed?.season ?? null, episode: parsed?.episode ?? null,
        imdb_id: parsed?.series_id ?? (series_id_of(title_id) || null), tmdb_id: null, series: null, year: null, minutes: null,
        anime: false, imdb_rating: null, popularity: null, genres: [], related: [], images: [], trailers: [],
        backdrop: '', artwork: '', synopsis: '', director: '', cast: '', source_url: '',
      },
      freshness: { updated_at: '', stale: true },
      playback_source: null, progress: null, resume: null,
      imports: { enabled: false, pending: false, running: false, imported: 0, error: null, next_retry_at: null },
      artwork_status: { pending: false, running: false, error: null },
    };
  }, [file_name, title_id]);
}

export { use_pc_media, use_saved_title, watch_pc_href };
