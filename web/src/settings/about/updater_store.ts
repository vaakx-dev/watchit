import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useSyncExternalStore } from 'react';
import {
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
} from '../../desktop/updater';
import {
  check_android_update,
  format_install_error,
  read_android_update_channel,
  write_android_update_channel,
  type AndroidUpdateInfo,
} from '../../platform/android_updates';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import { read_storage, write_storage } from '../../platform/storage';

type UpdatePlatform = 'desktop' | 'android' | 'web';
type UpdateStatus = DesktopUpdateStatus;
type UpdateErrorStage = 'check' | 'download' | 'install';

interface UnifiedUpdateState {
  platform: UpdatePlatform;
  current_version: string | null;
  channel: UpdateChannel;
  auto_check: boolean;
  status: UpdateStatus;
  available_version: string | null;
  tag: string | null;
  notes: string;
  published_at: string | null;
  download_url: string | null;
  progress: DesktopUpdateProgress | null;
  error: string | null;
  error_stage: UpdateErrorStage | null;
  checked_at: number | null;
}

const ANDROID_AUTO_CHECK_KEY = 'watchit.android.auto_check_updates';
const ANDROID_PROGRESS_EVENT = 'android-update-progress';

const listeners = new Set<() => void>();
let initialized = false;
let android_request_id = 0;
let pending_error_stage: UpdateErrorStage | null = null;

function current_platform(): UpdatePlatform {
  if (IS_DESKTOP) return 'desktop';
  if (IS_ANDROID_TAURI) return 'android';
  return 'web';
}

function read_android_auto_check(storage?: Pick<Storage, 'getItem'>): boolean {
  return read_storage(ANDROID_AUTO_CHECK_KEY, storage) !== 'false';
}

function write_android_auto_check(enabled: boolean, storage?: Pick<Storage, 'setItem'>): void {
  write_storage(ANDROID_AUTO_CHECK_KEY, String(enabled), storage);
}

function initial_state(): UnifiedUpdateState {
  const platform = current_platform();
  return {
    platform,
    current_version: null,
    channel: platform === 'android' ? read_android_update_channel() : 'stable',
    auto_check: platform === 'android' ? read_android_auto_check() : true,
    status: 'idle',
    available_version: null,
    tag: null,
    notes: '',
    published_at: null,
    download_url: null,
    progress: null,
    error: null,
    error_stage: null,
    checked_at: null,
  };
}

let state: UnifiedUpdateState = initial_state();

function emit() {
  for (const listener of listeners) listener();
}

function set_state(next: UnifiedUpdateState) {
  state = next;
  emit();
}

function has_pending_update(snapshot: Pick<UnifiedUpdateState, 'status'>): boolean {
  return snapshot.status === 'available' || snapshot.status === 'ready';
}

function tag_for_desktop(channel: UpdateChannel, version: string | null): string | null {
  if (!version) return null;
  if (channel === 'nightly') return 'nightly';
  return version.startsWith('v') ? version : `v${version}`;
}

function infer_error_stage(error: string | null): UpdateErrorStage | null {
  if (!error) return null;
  if (/install|staged update/i.test(error)) return 'install';
  return null;
}

function error_heading(stage: UpdateErrorStage | null): string {
  switch (stage) {
    case 'check':
      return 'Update check failed';
    case 'download':
      return 'Update download failed';
    case 'install':
      return 'Update install failed';
    default:
      return 'Update failed';
  }
}

function map_desktop_state(
  desktop: DesktopUpdateState,
  previous_checked_at: number | null,
  stage_hint: UpdateErrorStage | null = null,
): UnifiedUpdateState {
  const checked_now = desktop.status === 'up_to_date' || desktop.status === 'available';
  const error_stage = desktop.status === 'error'
    ? (stage_hint ?? infer_error_stage(desktop.error))
    : null;
  return {
    platform: 'desktop',
    current_version: desktop.current_version,
    channel: desktop.channel,
    auto_check: desktop.auto_check,
    status: desktop.status,
    available_version: desktop.available_version,
    tag: tag_for_desktop(desktop.channel, desktop.available_version),
    notes: desktop.body?.trim() ?? '',
    published_at: desktop.published_at,
    download_url: null,
    progress: desktop.progress,
    error: desktop.error,
    error_stage,
    checked_at: checked_now ? Date.now() : previous_checked_at,
  };
}

function map_android_info(info: AndroidUpdateInfo, auto_check: boolean, checked_at: number): UnifiedUpdateState {
  const available = info.available && Boolean(info.download_url);
  return {
    platform: 'android',
    current_version: info.current_version,
    channel: info.channel,
    auto_check,
    status: available ? 'available' : 'up_to_date',
    available_version: available ? info.latest_version : null,
    tag: available ? info.tag : null,
    notes: info.release_notes.trim(),
    published_at: info.published_at,
    download_url: available ? info.download_url : null,
    progress: null,
    error: null,
    error_stage: null,
    checked_at,
  };
}

function parse_release_notes(notes: string): string[] {
  return notes
    .split(/\r?\n/)
    .map(line => line.replace(/^\s*(?:[-*+]|\d+\.)\s+/, '').trim())
    .filter(Boolean);
}

function format_bytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(0)} KB`;
  const mb = kb / 1024;
  return `${mb.toFixed(1)} MB`;
}

function format_error(cause: unknown): string {
  if (typeof cause === 'string' && cause.trim()) return cause.trim();
  if (cause instanceof Error && cause.message.trim()) return cause.message.trim();
  return 'Could not reach GitHub. Try again later.';
}

function is_cancel_error(cause: unknown): boolean {
  const text = typeof cause === 'string' ? cause : cause instanceof Error ? cause.message : '';
  return /cancel/i.test(text);
}

async function run_android_check(channel: UpdateChannel): Promise<void> {
  if (state.status === 'downloading') return;
  const request_id = ++android_request_id;
  const switched = channel !== state.channel;
  set_state({
    ...state,
    channel,
    available_version: null,
    tag: null,
    notes: '',
    published_at: null,
    download_url: null,
    checked_at: switched ? null : state.checked_at,
    status: 'checking',
    error: null,
    error_stage: null,
    progress: null,
  });
  try {
    const info = await check_android_update(channel, switched);
    if (android_request_id !== request_id) return;
    set_state(map_android_info(info, state.auto_check, Date.now()));
  } catch (cause) {
    if (android_request_id !== request_id) return;
    set_state({
      ...state,
      channel,
      status: 'error',
      error: format_error(cause),
      error_stage: 'check',
      progress: null,
    });
  }
}

function ensure_initialized() {
  if (initialized) return;
  initialized = true;
  if (IS_DESKTOP) {
    void get_desktop_update_state().then(snapshot => {
      if (snapshot) set_state(map_desktop_state(snapshot, state.checked_at, pending_error_stage));
    });
    void listen_desktop_update_state(snapshot => {
      const stage_hint = snapshot.status === 'error' ? pending_error_stage : null;
      if (snapshot.status !== 'checking' && snapshot.status !== 'downloading') {
        pending_error_stage = null;
      }
      set_state(map_desktop_state(snapshot, state.checked_at, stage_hint));
    });
    return;
  }
  if (IS_ANDROID_TAURI) {
    void listen<DesktopUpdateProgress>(ANDROID_PROGRESS_EVENT, event => {
      if (state.status !== 'downloading') return;
      set_state({ ...state, progress: event.payload });
    });
    if (state.auto_check) {
      void run_android_check(state.channel);
    }
  }
}

function subscribe(listener: () => void): () => void {
  ensure_initialized();
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function get_snapshot(): UnifiedUpdateState {
  return state;
}

function use_update_state(): UnifiedUpdateState {
  return useSyncExternalStore(subscribe, get_snapshot, get_snapshot);
}

function use_has_update(): boolean {
  return has_pending_update(use_update_state());
}

async function check_for_app_updates(): Promise<void> {
  if (state.platform === 'desktop') {
    pending_error_stage = 'check';
    try {
      const snapshot = await check_desktop_updates();
      pending_error_stage = null;
      if (snapshot) set_state(map_desktop_state(snapshot, state.checked_at, 'check'));
    } catch (cause) {
      pending_error_stage = null;
      set_state({ ...state, status: 'error', error: format_error(cause), error_stage: 'check', progress: null });
    }
    return;
  }
  if (state.platform === 'android') {
    await run_android_check(state.channel);
  }
}

async function select_update_channel(channel: UpdateChannel): Promise<void> {
  if (channel === state.channel || state.status === 'downloading') return;
  if (state.platform === 'desktop') {
    const snapshot = await set_desktop_update_channel(channel);
    if (snapshot) set_state(map_desktop_state(snapshot, null));
    await check_for_app_updates();
    return;
  }
  if (state.platform === 'android') {
    write_android_update_channel(channel);
    await run_android_check(channel);
  }
}

async function toggle_auto_check(enabled: boolean): Promise<void> {
  if (state.platform === 'desktop') {
    const snapshot = await set_desktop_auto_check(enabled);
    if (snapshot) set_state(map_desktop_state(snapshot, state.checked_at));
    return;
  }
  if (state.platform === 'android') {
    write_android_auto_check(enabled);
    set_state({ ...state, auto_check: enabled });
  }
}

async function download_app_update(): Promise<void> {
  if (state.platform === 'desktop') {
    pending_error_stage = 'download';
    try {
      const snapshot = await download_desktop_update();
      pending_error_stage = null;
      if (snapshot) set_state(map_desktop_state(snapshot, state.checked_at, 'download'));
    } catch (cause) {
      pending_error_stage = null;
      set_state({ ...state, status: 'error', error: format_error(cause), error_stage: 'download', progress: null });
    }
    return;
  }
  if (state.platform === 'android' && state.download_url) {
    set_state({
      ...state,
      status: 'downloading',
      progress: { downloaded: 0, total: null, percent: null },
      error: null,
      error_stage: null,
    });
    try {
      await invoke<string>('download_android_update', { url: state.download_url });
      set_state({ ...state, status: 'ready', progress: null, error: null, error_stage: null });
    } catch (cause) {
      if (is_cancel_error(cause)) {
        set_state({ ...state, status: 'available', progress: null, error: null, error_stage: null });
        return;
      }
      set_state({ ...state, status: 'error', progress: null, error: format_install_error(cause), error_stage: 'download' });
    }
  }
}

async function cancel_app_download(): Promise<void> {
  if (state.platform === 'desktop') {
    pending_error_stage = null;
    const snapshot = await cancel_desktop_download();
    if (snapshot) set_state(map_desktop_state(snapshot, state.checked_at));
    return;
  }
  if (state.platform === 'android') {
    await invoke<void>('cancel_android_update_download').catch(() => undefined);
    set_state({ ...state, status: 'available', progress: null, error: null, error_stage: null });
  }
}

async function apply_app_update(): Promise<void> {
  if (state.platform === 'desktop') {
    pending_error_stage = 'install';
    try {
      await install_desktop_update();
      pending_error_stage = null;
    } catch (cause) {
      pending_error_stage = null;
      set_state({ ...state, status: 'error', error: format_error(cause), error_stage: 'install' });
    }
    return;
  }
  if (state.platform === 'android' && (state.status === 'ready' || state.error_stage === 'install')) {
    try {
      await invoke<void>('launch_android_update');
    } catch (cause) {
      set_state({ ...state, status: 'error', error: format_install_error(cause), error_stage: 'install' });
    }
  }
}

async function retry_failed_update(): Promise<void> {
  const has_target = Boolean(state.available_version || state.download_url);
  if (state.error_stage === 'download' && has_target) {
    await download_app_update();
    return;
  }
  if (state.error_stage === 'install' && has_target) {
    await apply_app_update();
    return;
  }
  await check_for_app_updates();
}

function dismiss_ready_update(): void {
  if (state.status !== 'ready') return;
  set_state({ ...state, status: 'available' });
}

export {
  apply_app_update,
  cancel_app_download,
  check_for_app_updates,
  dismiss_ready_update,
  download_app_update,
  error_heading,
  format_bytes,
  has_pending_update,
  map_android_info,
  map_desktop_state,
  parse_release_notes,
  read_android_auto_check,
  retry_failed_update,
  select_update_channel,
  toggle_auto_check,
  use_has_update,
  use_update_state,
  write_android_auto_check,
  type UnifiedUpdateState,
  type UpdateErrorStage,
  type UpdatePlatform,
  type UpdateStatus,
};
