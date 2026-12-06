import { invoke } from '@tauri-apps/api/core';
import { IS_ANDROID_TAURI } from './platform';

const CHANNEL_STORAGE_KEY = 'watchit.android.update_channel';
const DEFAULT_NOTES_LIMIT = 240;

export type AndroidUpdateChannel = 'stable' | 'nightly';

export interface AndroidUpdateInfo {
  available: boolean;
  channel: AndroidUpdateChannel;
  current_version: string;
  latest_version: string;
  tag: string;
  release_notes: string;
  download_url: string | null;
  asset_name: string | null;
  published_at: string | null;
}

export type AndroidUpdateStep =
  | { kind: 'idle' }
  | { kind: 'checking' }
  | { kind: 'current'; info: AndroidUpdateInfo }
  | { kind: 'available'; info: AndroidUpdateInfo }
  | { kind: 'downloading'; info: AndroidUpdateInfo }
  | { kind: 'opening_installer'; info: AndroidUpdateInfo }
  | { kind: 'failed'; error: string; info: AndroidUpdateInfo | null };

export function read_android_update_channel(storage?: Pick<Storage, 'getItem'>): AndroidUpdateChannel {
  try {
    const store = storage ?? window.localStorage;
    const raw = store.getItem(CHANNEL_STORAGE_KEY);
    return raw === 'nightly' ? 'nightly' : 'stable';
  } catch {
    return 'stable';
  }
}

export function write_android_update_channel(channel: AndroidUpdateChannel, storage?: Pick<Storage, 'setItem'>): void {
  try {
    const store = storage ?? window.localStorage;
    store.setItem(CHANNEL_STORAGE_KEY, channel);
  } catch {
    undefined;
  }
}

export function step_from_update_info(info: AndroidUpdateInfo): AndroidUpdateStep {
  if (info.available && info.download_url) return { kind: 'available', info };
  return { kind: 'current', info };
}

export function format_install_error(cause: unknown): string {
  const message = typeof cause === 'string' ? cause.trim() : cause instanceof Error ? cause.message.trim() : '';
  if (/permission|unknown\s*(apps|sources)|install_packages|not\s*allowed|denied/i.test(message)) {
    return 'Allow "Install unknown apps" for Watchit in Android Settings, then try again.';
  }
  return message || 'Could not install the update. Try again later.';
}

export function trim_release_notes(notes: string, max_length = DEFAULT_NOTES_LIMIT): { preview: string; truncated: boolean } {
  const cleaned = notes.trim();
  if (cleaned.length <= max_length) return { preview: cleaned, truncated: false };
  const slice = cleaned.slice(0, max_length).trimEnd();
  return { preview: `${slice}…`, truncated: true };
}

export function check_android_update(channel: AndroidUpdateChannel): Promise<AndroidUpdateInfo> {
  if (!IS_ANDROID_TAURI) return Promise.reject(new Error('Android updates are only available in the Android app.'));
  return invoke<AndroidUpdateInfo>('check_android_update', { channel });
}

export function install_android_update(url: string): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.reject(new Error('Android updates are only available in the Android app.'));
  return invoke<void>('install_android_update', { url });
}
