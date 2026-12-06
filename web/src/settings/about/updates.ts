import { invoke } from '@tauri-apps/api/core';
import { IS_DESKTOP } from '../../platform/platform';

export function check_for_updates(): Promise<string | null> {
  if (!IS_DESKTOP) return Promise.resolve(null);
  return invoke<string | null>('check_for_updates');
}

export function install_update(): Promise<void> {
  if (!IS_DESKTOP) return Promise.resolve();
  return invoke<void>('install_update');
}
