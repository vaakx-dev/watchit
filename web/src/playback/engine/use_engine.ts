import { useEffect, useRef, useState, useSyncExternalStore, type RefObject } from 'react';
import type { PlaybackSession } from '../session/types';
import { create_android_engine } from './android_engine';
import { IS_ANDROID_TAURI } from '../../platform/platform';
import { create_browser_engine } from './browser_engine';
import { desktop } from './mpv_bridge';
import { create_mpv_engine } from './mpv_engine';
import { INITIAL_STATE, type Engine } from './types';

const idle = () => () => undefined;

export function use_engine(video: RefObject<HTMLVideoElement | null>, session: PlaybackSession | null) {
  const muted = useRef(false);
  const [active, set_active] = useState<{ session: PlaybackSession; engine: Engine } | null>(null);
  const engine = active?.session === session ? active.engine : null;

  useEffect(() => {
    if (!session) {
      set_active(null);
      return;
    }
    const element = video.current;
    if (!desktop && !IS_ANDROID_TAURI && !element) return;
    if (element) element.muted = muted.current;
    const created = desktop
      ? create_mpv_engine()
      : IS_ANDROID_TAURI
        ? create_android_engine()
        : create_browser_engine(element!);
    set_active({ session, engine: created });
    return () => {
      if (element) muted.current = element.muted;
      created.destroy();
    };
  }, [video, session]);

  const state = useSyncExternalStore(engine?.subscribe ?? idle, engine?.state ?? (() => INITIAL_STATE));
  return { engine, state };
}
