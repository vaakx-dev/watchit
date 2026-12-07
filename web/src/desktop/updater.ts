import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { IS_DESKTOP } from '../platform/platform';

type UpdateChannel = 'stable' | 'nightly';
type DesktopUpdateStatus = 'idle' | 'checking' | 'up_to_date' | 'available' | 'downloading' | 'ready' | 'error';

interface DesktopUpdateProgress {
  downloaded: number;
  total: number | null;
  percent: number | null;
}

interface DesktopUpdateState {
  current_version: string;
  channel: UpdateChannel;
  auto_check: boolean;
  status: DesktopUpdateStatus;
  available_version: string | null;
  body: string | null;
  published_at: string | null;
  progress: DesktopUpdateProgress | null;
  error: string | null;
}

const STATE_EVENT = 'updater-state';

function get_desktop_update_state(): Promise<DesktopUpdateState | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<DesktopUpdateState>('get_update_state');
}

function set_desktop_update_channel(channel: UpdateChannel): Promise<DesktopUpdateState | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<DesktopUpdateState>('set_update_channel', { channel });
}

function set_desktop_auto_check(enabled: boolean): Promise<DesktopUpdateState | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<DesktopUpdateState>('set_auto_check_updates', { enabled });
}

function check_desktop_updates(): Promise<DesktopUpdateState | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<DesktopUpdateState>('check_for_updates');
}

function download_desktop_update(): Promise<DesktopUpdateState | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<DesktopUpdateState>('download_update');
}

function cancel_desktop_download(): Promise<DesktopUpdateState | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<DesktopUpdateState>('cancel_update_download');
}

function install_desktop_update(): Promise<void> {
  if (!IS_DESKTOP) return Promise.resolve();
  return invoke<void>('install_update');
}

async function listen_desktop_update_state(on_state: (state: DesktopUpdateState) => void): Promise<() => void> {
  if (!IS_DESKTOP) return () => {};
  return listen<DesktopUpdateState>(STATE_EVENT, event => on_state(event.payload));
}

export {
  cancel_desktop_download,
  check_desktop_updates,
  download_desktop_update,
  get_desktop_update_state,
  install_desktop_update,
  listen_desktop_update_state,
  set_desktop_auto_check,
  set_desktop_update_channel,
  type DesktopUpdateProgress,
  type DesktopUpdateState,
  type DesktopUpdateStatus,
  type UpdateChannel,
};
