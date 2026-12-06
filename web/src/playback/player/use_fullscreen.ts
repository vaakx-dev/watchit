import { useCallback, useEffect, useState, type RefObject } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { desktop } from '../engine/mpv_bridge';

function set_window_fullscreen(fullscreen: boolean) {
  return invoke('set_fullscreen', { fullscreen }).catch(() => undefined);
}

export function use_fullscreen(root: RefObject<HTMLElement | null>) {
  const [active, set_active] = useState(false);

  useEffect(() => {
    if (desktop) {
      const window_handle = getCurrentWindow();
      const read = () => { void window_handle.isFullscreen().then(set_active).catch(() => undefined); };
      const unlisten = window_handle.onResized(read);
      read();
      return () => {
        void unlisten.then(stop => stop()).catch(() => undefined);
        void set_window_fullscreen(false);
      };
    }
    const read = () => set_active(document.fullscreenElement !== null);
    document.addEventListener('fullscreenchange', read);
    return () => document.removeEventListener('fullscreenchange', read);
  }, []);

  const toggle = useCallback(() => {
    if (desktop) {
      const window_handle = getCurrentWindow();
      void window_handle.isFullscreen()
        .then(now => set_window_fullscreen(!now))
        .then(() => window_handle.isFullscreen())
        .then(set_active)
        .catch(() => undefined);
      return;
    }
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
    else void root.current?.requestFullscreen().catch(() => undefined);
  }, [root]);

  return { active, toggle };
}
