import { useEffect, useRef } from 'react';
import { episode_code } from '../../catalog/episodes';
import type { Title } from '../../catalog/types';
import { IS_ANDROID_TAURI } from '../../platform/platform';

export interface MediaSessionInput {
  title: Title;
  playing: boolean;
  ended: boolean;
  time: number;
  duration: number | null;
  speed: number;
  has_next: boolean;
  on_play: () => void;
  on_pause: () => void;
  on_seek: (seconds: number) => void;
  on_next: () => void;
}

const SEEK_OFFSET_SECONDS = 10;

export function use_media_session(input: MediaSessionInput) {
  const latest = useRef(input);
  latest.current = input;

  useEffect(() => {
    if (IS_ANDROID_TAURI || typeof navigator === 'undefined' || !('mediaSession' in navigator)) return;
    const { title } = input;
    const artist = title.series
      ? `${title.series.title}${title.season !== null && title.episode !== null ? ` · ${episode_code(title)}` : ''}`
      : (title.year ? String(title.year) : 'Watchit');
    const artwork_url = title.backdrop || title.artwork;
    const artwork = artwork_url ? [{ src: new URL(artwork_url, window.location.href).href }] : [];

    if (typeof MediaMetadata !== 'undefined') {
      navigator.mediaSession.metadata = new MediaMetadata({
        title: title.title,
        artist,
        album: title.series?.title ?? 'Watchit',
        artwork,
      });
    }

    const bind = (action: MediaSessionAction, handler: MediaSessionActionHandler | null) => {
      try {
        navigator.mediaSession.setActionHandler(action, handler);
      } catch {
        undefined;
      }
    };

    bind('play', () => latest.current.on_play());
    bind('pause', () => latest.current.on_pause());
    bind('seekbackward', details => {
      const offset = details.seekOffset ?? SEEK_OFFSET_SECONDS;
      latest.current.on_seek(Math.max(0, latest.current.time - offset));
    });
    bind('seekforward', details => {
      const offset = details.seekOffset ?? SEEK_OFFSET_SECONDS;
      latest.current.on_seek(latest.current.time + offset);
    });
    bind('seekto', details => {
      if (typeof details.seekTime === 'number') latest.current.on_seek(details.seekTime);
    });
    bind('nexttrack', input.has_next ? () => latest.current.on_next() : null);

    return () => {
      bind('play', null);
      bind('pause', null);
      bind('seekbackward', null);
      bind('seekforward', null);
      bind('seekto', null);
      bind('nexttrack', null);
    };
  }, [input.title, input.has_next]);

  useEffect(() => {
    if (IS_ANDROID_TAURI || typeof navigator === 'undefined' || !('mediaSession' in navigator)) return;
    navigator.mediaSession.playbackState = input.playing ? 'playing' : 'paused';
    if (input.duration && input.duration > 0 && Number.isFinite(input.time)) {
      try {
        navigator.mediaSession.setPositionState({
          duration: input.duration,
          playbackRate: input.speed,
          position: Math.min(Math.max(input.time, 0), input.duration),
        });
      } catch {
        undefined;
      }
    }
  }, [input.playing, input.time, input.duration, input.speed]);

  useEffect(() => {
    if (typeof navigator === 'undefined' || !('wakeLock' in navigator) || !input.playing || input.ended) return;
    let active = true;
    let sentinel: WakeLockSentinel | null = null;

    const acquire = () => {
      if (!active || document.visibilityState !== 'visible') return;
      void navigator.wakeLock.request('screen')
        .then(lock => {
          if (!active) {
            void lock.release().catch(() => undefined);
            return;
          }
          sentinel = lock;
        })
        .catch(() => undefined);
    };

    const on_visibility = () => {
      if (document.visibilityState === 'visible') acquire();
    };

    acquire();
    document.addEventListener('visibilitychange', on_visibility);
    return () => {
      active = false;
      document.removeEventListener('visibilitychange', on_visibility);
      void sentinel?.release().catch(() => undefined);
    };
  }, [input.playing, input.ended]);
}
