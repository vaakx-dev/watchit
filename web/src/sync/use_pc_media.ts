import { useCallback, useEffect, useMemo, useSyncExternalStore } from 'react';
import { listen_network_changed } from '../platform/android_player';
import { IS_ANDROID_TAURI } from '../platform/platform';
import {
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
    const downloads = await fetch_pc_media_downloads();
    emit({ ...snapshot, downloads, error: null });
    schedule_poll();
  } catch {
    return;
  }
}

async function refresh_pc_media() {
  if (!IS_ANDROID_TAURI) return;
  try {
    const [items, status] = await Promise.all([
      fetch_pc_media().catch(() => [] as PcMediaItem[]),
      fetch_sync_status().catch(() => null),
    ]);
    const prefer_pc_now = Boolean(status?.paired && status.connection === 'lan' && status.prefer_pc_on_lan);
    const downloads = items.length > 0 ? await fetch_pc_media_downloads().catch(() => snapshot.downloads) : [];
    emit({ items, downloads, prefer_pc_now, error: null });
    schedule_poll();
  } catch {
    emit({ ...snapshot, items: [], prefer_pc_now: false });
  }
}

function ensure_started() {
  if (started || !IS_ANDROID_TAURI) return;
  started = true;
  void refresh_pc_media();
  listen_network_changed(() => {
    void refresh_pc_media();
  });
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  ensure_started();
  return () => {
    listeners.delete(listener);
  };
}

function watch_pc_href(title_id: string, media_id: string): string {
  return `#/watch/${title_id}?pc=${encodeURIComponent(media_id)}`;
}

function use_pc_media(title_id?: string) {
  const state = useSyncExternalStore(subscribe, () => snapshot, () => EMPTY);
  const items = useMemo(
    () => (title_id ? match_pc_media(state.items, title_id) : state.items.filter(item => item.ready)),
    [state.items, title_id],
  );

  useEffect(() => {
    if (IS_ANDROID_TAURI && listeners.size === 1) void refresh_pc_media();
  }, [title_id]);

  const progress_for = useCallback(
    (media_id: string) => state.downloads.find(item => item.media_id === media_id) ?? null,
    [state.downloads],
  );

  const download = useCallback(async (media_id: string) => {
    try {
      await start_pc_media_download(media_id);
      await refresh_downloads();
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : 'Download from PC failed.';
      emit({ ...snapshot, error: message });
    }
  }, []);

  return {
    items,
    downloads: state.downloads,
    prefer_pc_now: state.prefer_pc_now,
    error: state.error,
    progress_for,
    download,
    refresh: refresh_pc_media,
  };
}

export { refresh_pc_media, use_pc_media, watch_pc_href };
