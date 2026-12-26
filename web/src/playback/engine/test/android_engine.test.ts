import { afterEach, expect, it, vi } from 'vitest';
import type { NativePlayerState } from '../../../platform/android_player';
import { SESSION_HEADER } from '../../../profiles/types';
import { create_android_engine } from '../android_engine';

const session_state = vi.hoisted(() => ({
  current: null as { token: string; profile: number } | null,
}));

vi.mock('../../../profiles/session', () => ({
  get active_session() {
    return session_state.current;
  },
}));

const bridge = vi.hoisted(() => {
  let listener: ((state: NativePlayerState) => void) | null = null;
  return {
    emit(state: NativePlayerState) {
      listener?.(state);
    },
    listen_native_player_state: vi.fn((handler: (state: NativePlayerState) => void) => {
      listener = handler;
      return () => {
        if (listener === handler) listener = null;
      };
    }),
    native_player_state: vi.fn(async (): Promise<NativePlayerState> => ({
      active: false,
      playing: false,
      buffering: false,
      ended: false,
      position_ms: 0,
      duration_ms: 0,
      buffered_ms: 0,
      speed: 1,
      error: null,
      audio_tracks: [],
      subtitle_tracks: [],
    })),
    native_player_load: vi.fn(async () => undefined),
    native_player_play: vi.fn(async () => undefined),
    native_player_pause: vi.fn(async () => undefined),
    native_player_seek: vi.fn(async () => undefined),
    native_player_set_audio: vi.fn(async () => undefined),
    native_player_set_muted: vi.fn(async () => undefined),
    native_player_set_resize_mode: vi.fn(async () => undefined),
    native_player_set_speed: vi.fn(async () => undefined),
    native_player_set_subtitle: vi.fn(async () => undefined),
    native_player_set_subtitle_style: vi.fn(async () => undefined),
    native_player_set_volume: vi.fn(async () => undefined),
    native_player_stop: vi.fn(async () => undefined),
  };
});

vi.mock('../../../platform/android_player', async import_original => {
  const actual = await import_original<typeof import('../../../platform/android_player')>();
  return {
    ...actual,
    listen_native_player_state: bridge.listen_native_player_state,
    native_player_state: bridge.native_player_state,
    native_player_load: bridge.native_player_load,
    native_player_play: bridge.native_player_play,
    native_player_pause: bridge.native_player_pause,
    native_player_seek: bridge.native_player_seek,
    native_player_set_audio: bridge.native_player_set_audio,
    native_player_set_muted: bridge.native_player_set_muted,
    native_player_set_resize_mode: bridge.native_player_set_resize_mode,
    native_player_set_speed: bridge.native_player_set_speed,
    native_player_set_subtitle: bridge.native_player_set_subtitle,
    native_player_set_subtitle_style: bridge.native_player_set_subtitle_style,
    native_player_set_volume: bridge.native_player_set_volume,
    native_player_stop: bridge.native_player_stop,
  };
});

afterEach(() => {
  session_state.current = null;
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

it('preserves track lists and track id mappings across minimal playback ticks', async () => {
  const engine = create_android_engine();
  try {
    await Promise.resolve();
    bridge.emit({
      active: true,
      playing: true,
      buffering: false,
      ended: false,
      position_ms: 10_000,
      duration_ms: 120_000,
      buffered_ms: 30_000,
      speed: 1,
      error: null,
      audio_tracks: [
        { id: 'g0:t0', label: 'Japanese', language: 'ja', codec: 'aac', channels: 6, selected: true },
        { id: 'g0:t1', label: 'English', language: 'en', codec: 'aac', channels: 2, selected: false },
      ],
      subtitle_tracks: [
        { id: 'g1:t0', label: 'English', language: 'en', codec: 'vtt', selected: true },
      ],
    });

    const tracks_before_tick = engine.state().audio_tracks;
    const subs_before_tick = engine.state().subtitle_tracks;

    bridge.emit({
      active: true,
      playing: true,
      buffering: false,
      ended: false,
      position_ms: 10_250,
      duration_ms: 120_000,
      buffered_ms: 31_000,
      speed: 1,
      error: null,
    });

    expect(engine.state().time).toBe(10.25);
    expect(engine.state().audio_tracks).toBe(tracks_before_tick);
    expect(engine.state().subtitle_tracks).toBe(subs_before_tick);
    expect(engine.state().audio).toBe(1);
    expect(engine.state().subtitle).toBe(1);

    engine.select_audio(2);
    expect(bridge.native_player_set_audio).toHaveBeenCalledWith('g0:t1');

    engine.select_subtitle(1);
    expect(bridge.native_player_set_subtitle).toHaveBeenCalledWith({
      track_id: 'g1:t0',
      external_url: null,
      offset_ms: 0,
    });

    bridge.emit({
      active: false,
      playing: false,
      buffering: false,
      ended: false,
      position_ms: 0,
      duration_ms: 0,
      buffered_ms: 0,
      speed: 1,
      error: null,
      audio_tracks: [],
      subtitle_tracks: [],
    });

    expect(engine.state().audio_tracks).toEqual([]);
    expect(engine.state().subtitle_tracks).toEqual([]);
    expect(engine.state().audio).toBeNull();
    expect(engine.state().subtitle).toBeNull();
  } finally {
    engine.destroy();
  }
});

it('preserves active embedded and external subtitle selection when adjusting subtitle offset', async () => {
  const engine = create_android_engine();
  try {
    await Promise.resolve();
    bridge.emit({
      active: true,
      playing: true,
      buffering: false,
      ended: false,
      position_ms: 1_000,
      duration_ms: 120_000,
      buffered_ms: 10_000,
      speed: 1,
      error: null,
      audio_tracks: [],
      subtitle_tracks: [
        { id: 'g1:t0', label: 'English', language: 'en', codec: 'subrip', selected: true },
        { id: 'g1:t1', label: 'Spanish', language: 'es', codec: 'subrip', selected: false },
      ],
    });

    engine.set_subtitle_offset(0.5);
    expect(bridge.native_player_set_subtitle).toHaveBeenLastCalledWith({
      track_id: 'g1:t0',
      external_url: null,
      offset_ms: 500,
    });

    engine.load_external_subtitle({
      label: 'English',
      lang: 'eng',
      url: '/api/playback/subtitles/external/fetch?url=https%3A%2F%2Fsubs5.strem.io%2Fa.srt&token=signed',
    });
    engine.set_subtitle_offset(-0.25);
    expect(bridge.native_player_set_subtitle).toHaveBeenLastCalledWith({
      track_id: null,
      external_url: expect.stringContaining('/api/playback/subtitles/external/fetch?url=https%3A%2F%2Fsubs5.strem.io%2Fa.srt&token=signed'),
      offset_ms: -250,
    });
  } finally {
    engine.destroy();
  }
});

it('attaches X-Watchit-Session header only for same-origin loads', () => {
  vi.stubGlobal('window', {
    location: {
      href: 'http://127.0.0.1:4242/#/watch/tt1',
      origin: 'http://127.0.0.1:4242',
    },
  });
  session_state.current = { token: 'session-secret-token', profile: 1 };
  const engine = create_android_engine();
  try {
    engine.load({
      url: '/api/sync/pc-media/clip-1/stream',
      protocol: 'file',
      start: 0,
      subtitles: [],
      subtitle: null,
      title: 'Clip',
    });
    expect(bridge.native_player_load).toHaveBeenLastCalledWith(
      expect.objectContaining({
        headers: { [SESSION_HEADER]: 'session-secret-token' },
      }),
    );

    engine.load({
      url: 'https://cdn.example.invalid/video.mp4',
      protocol: 'file',
      start: 0,
      subtitles: [],
      subtitle: null,
      title: 'Remote',
    });
    expect(bridge.native_player_load).toHaveBeenLastCalledWith(
      expect.objectContaining({
        headers: undefined,
      }),
    );
  } finally {
    engine.destroy();
  }
});
