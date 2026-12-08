import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { IS_ANDROID_TAURI } from './platform';

const PERMISSIONS_CHANGED_EVENT = 'permissions-changed';

type AndroidPermissionName = 'notifications' | 'install_updates' | 'battery_optimization';

interface PermissionStatus {
  granted: boolean;
  can_request: boolean;
}

interface AndroidPermissions {
  notifications: PermissionStatus;
  install_updates: PermissionStatus;
  battery_optimization: PermissionStatus;
}

function get_android_permissions(): Promise<AndroidPermissions> {
  if (!IS_ANDROID_TAURI) {
    return Promise.reject(new Error('Android permissions are only available in the Android app.'));
  }
  return invoke<AndroidPermissions>('native_get_permissions');
}

function request_android_permission(name: AndroidPermissionName): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_request_permission', { name });
}

function open_android_app_settings(): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_open_app_settings');
}

function subscribe_android_permissions(on_change: (permissions: AndroidPermissions) => void): () => void {
  if (!IS_ANDROID_TAURI) return () => {};
  let disposed = false;
  let unlisten: (() => void) | null = null;
  void listen<AndroidPermissions>(PERMISSIONS_CHANGED_EVENT, event => {
    if (!disposed) on_change(event.payload);
  }).then(fn => {
    if (disposed) fn();
    else unlisten = fn;
  }).catch(() => undefined);
  return () => {
    disposed = true;
    unlisten?.();
  };
}

export {
  get_android_permissions,
  open_android_app_settings,
  request_android_permission,
  subscribe_android_permissions,
  type AndroidPermissionName,
  type AndroidPermissions,
  type PermissionStatus,
};
