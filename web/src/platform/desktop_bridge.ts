import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { IS_DESKTOP } from './platform';

interface DesktopFileDropPayload {
  paths: string[];
  subtitles: string[];
  torrents: string[];
  videos: string[];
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

function listen_desktop_file_drop(handler: (payload: DesktopFileDropPayload) => void): () => void {
  if (!IS_DESKTOP) return () => undefined;
  const unlisten = listen<DesktopFileDropPayload | string[]>('desktop-file-drop', event => {
    const normalized = normalize_drop_payload(event.payload);
    if (normalized) handler(normalized);
  });
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

export { listen_desktop_file_drop, set_always_on_top, type DesktopFileDropPayload };
