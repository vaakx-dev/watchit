import { useCallback, useEffect, useState, type RefObject } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { desktop } from '../engine/mpv_bridge';

interface WebKitVideoElement extends HTMLVideoElement {
  webkitDisplayingFullscreen?: boolean;
  webkitSupportsFullscreen?: boolean;
  webkitEnterFullscreen?: () => void;
  webkitExitFullscreen?: () => void;
}

function set_window_fullscreen(fullscreen: boolean) {
  return invoke('set_fullscreen', { fullscreen }).catch(() => undefined);
}

function video_in(root: RefObject<HTMLElement | null>): WebKitVideoElement | null {
  return root.current?.querySelector<HTMLVideoElement>('video') ?? null;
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
    const read = () => set_active(document.fullscreenElement !== null || Boolean(video_in(root)?.webkitDisplayingFullscreen));
    const on_webkit_begin = () => set_active(true);
    const on_webkit_end = () => set_active(false);
    document.addEventListener('fullscreenchange', read);
    document.addEventListener('webkitbeginfullscreen', on_webkit_begin, true);
    document.addEventListener('webkitendfullscreen', on_webkit_end, true);
    return () => {
      document.removeEventListener('fullscreenchange', read);
      document.removeEventListener('webkitbeginfullscreen', on_webkit_begin, true);
      document.removeEventListener('webkitendfullscreen', on_webkit_end, true);
    };
  }, [root]);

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
    const video = video_in(root);
    if (document.fullscreenElement) {
      void document.exitFullscreen().catch(() => undefined);
      return;
    }
    if (video?.webkitDisplayingFullscreen) {
      video.webkitExitFullscreen?.();
      return;
    }
    const element = root.current;
    if (element && typeof element.requestFullscreen === 'function') {
      void element.requestFullscreen().catch(() => {
        video?.webkitEnterFullscreen?.();
      });
      return;
    }
    video?.webkitEnterFullscreen?.();
  }, [root]);

  return { active, toggle };
}
