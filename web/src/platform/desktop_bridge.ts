import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { IS_DESKTOP } from './platform';

interface DesktopFileDropPayload {
  paths: string[];
  subtitles: string[];
  torrents: string[];
  videos: string[];
}

interface DesktopMediaMetadata {
  title: string;
  subtitle?: string;
  artwork_url?: string;
  playing: boolean;
  position_secs?: number;
  duration_secs?: number;
}

type DesktopMediaKey = 'play' | 'pause' | 'toggle' | 'next' | 'previous' | 'stop';

interface RecoveryState {
  recovered: boolean;
  reason?: string | null;
}

function normalize_drop_payload(payload: DesktopFileDropPayload | string[]): DesktopFileDropPayload | null {
  if (Array.isArray(payload)) {
    return payload.length > 0 ? { paths: payload, subtitles: [], torrents: [], videos: [] } : null;
  }
  if (!payload || !Array.isArray(payload.paths) || payload.paths.length === 0) return null;
  return payload;
}

function set_always_on_top(enabled: boolean): Promise<void> {
  if (!IS_DESKTOP) return Promise.resolve();
  return invoke<void>('set_always_on_top', { enabled }).catch(() => undefined);
}

function set_media_metadata(metadata: DesktopMediaMetadata): Promise<void> {
  if (!IS_DESKTOP) return Promise.resolve();
  return invoke<void>('set_media_metadata', { metadata }).catch(() => undefined);
}

function set_taskbar_progress(progress: number | null, paused = false): Promise<void> {
  if (!IS_DESKTOP) return Promise.resolve();
  const state = progress === null ? 'none' : paused ? 'paused' : 'normal';
  return invoke<void>('set_taskbar_progress', { payload: { state, progress } }).catch(() => undefined);
}

function listen_desktop_media_key(handler: (key: DesktopMediaKey) => void): () => void {
  if (!IS_DESKTOP) return () => undefined;
  const unlisten = listen<{ action?: DesktopMediaKey }>('desktop-media-key', event => {
    if (typeof event.payload?.action === 'string') handler(event.payload.action);
  });
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

function listen_desktop_open_url(handler: (url: string) => void): () => void {
  if (!IS_DESKTOP) return () => undefined;
  const unlisten = listen<{ url?: string }>('desktop-open-url', event => {
    if (typeof event.payload?.url === 'string' && event.payload.url) handler(event.payload.url);
  });
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

function take_pending_launch_args(): Promise<string[]> {
  if (!IS_DESKTOP) return Promise.resolve([]);
  return invoke<string[]>('take_pending_launch_args').catch(() => []);
}

async function copy_sensitive_text(text: string): Promise<boolean> {
  if (IS_DESKTOP) {
    try {
      await invoke<void>('copy_sensitive_text', { text });
      return true;
    } catch {
      return false;
    }
  }
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      return false;
    }
  }
  return false;
}

function get_recovery_state(): Promise<RecoveryState | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<RecoveryState>('get_recovery_state').catch(() => null);
}

function archive_recovered_session(): Promise<void> {
  if (!IS_DESKTOP) return Promise.resolve();
  return invoke<void>('archive_recovered_session').catch(() => undefined);
}

function listen_desktop_file_drop(handler: (payload: DesktopFileDropPayload) => void): () => void {
  if (!IS_DESKTOP) return () => undefined;
  const unlisten = listen<DesktopFileDropPayload | string[]>('desktop-file-drop', event => {
    const normalized = normalize_drop_payload(event.payload);
    if (normalized) handler(normalized);
  });
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

export {
  archive_recovered_session,
  copy_sensitive_text,
  get_recovery_state,
  listen_desktop_file_drop,
  listen_desktop_media_key,
  listen_desktop_open_url,
  set_always_on_top,
  set_media_metadata,
  set_taskbar_progress,
  take_pending_launch_args,
  type DesktopFileDropPayload,
  type DesktopMediaKey,
  type DesktopMediaMetadata,
  type RecoveryState,
};
