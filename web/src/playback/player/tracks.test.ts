import { describe, expect, it, vi } from 'vitest';
import { INITIAL_STATE, type Engine } from '../engine/types';
import type { PlaybackSession } from '../session/types';
import { external_subtitle_vtt_url } from '../subtitles/external';
import { find_preferred_track_id } from './use_track_menus';
import { build_android_subtitle_menu } from './use_tracks';

function stub_android_engine(): Engine {
  return {
    kind: 'android',
    max_volume: 100,
    load: vi.fn(),
    play: vi.fn(),
    pause: vi.fn(),
    seek: vi.fn(),
    set_volume: vi.fn(),
    set_muted: vi.fn(),
    select_audio: vi.fn(),
    select_subtitle: vi.fn(),
    load_external_subtitle: vi.fn(),
    set_speed: vi.fn(),
    set_subtitle_offset: vi.fn(),
    destroy: vi.fn(),
    subscribe: () => () => undefined,
    state: () => INITIAL_STATE,
  };
}

describe('external_subtitle_vtt_url', () => {
  it('preserves server-signed fetch URLs and wraps raw URLs', () => {
    const signed = '/api/playback/subtitles/external/fetch?url=https%3A%2F%2Fsubs5.strem.io%2F1.srt&token=abc.def';
    expect(external_subtitle_vtt_url(signed)).toBe(signed);
    expect(external_subtitle_vtt_url('https://subs5.strem.io/1.srt')).toBe(
      '/api/playback/subtitles/external/fetch?url=https%3A%2F%2Fsubs5.strem.io%2F1.srt',
    );
  });
});

describe('Android sidecar subtitle menu', () => {
  it('includes external sidecar tracks and loads them through load_external_subtitle', () => {
    const engine = stub_android_engine();
    const state = {
      ...INITIAL_STATE,
      subtitle: 1,
      subtitle_tracks: [
        { id: 1, language: 'eng', title: 'Embedded English', codec: 'subrip', channels: null },
      ],
    };
    const session: PlaybackSession = {
      id: 'sess-1',
      mode: 'direct',
      protocol: 'file',
      url: '/api/torrents/abc/0/raw?token=t',
      duration_seconds: 120,
      video: null,
      audio_tracks: [],
      subtitle_tracks: [
        {
          index: 10000,
          language: 'spa',
          title: 'Movie.spa.srt',
          codec: 'subrip',
          default: false,
          url: '/api/playback/sessions/sess-1/subtitles/10000.srt?token=tok',
          external: true,
        },
      ],
    };

    let selected_sidecar: number | null = null;
    const menu = build_android_subtitle_menu(engine, state, session, selected_sidecar, id => {
      selected_sidecar = id;
    });

    expect(menu.options.map(option => option.id)).toEqual([1, 10000]);
    expect(menu.selected).toBe(1);

    menu.select(10000);
    expect(selected_sidecar).toBe(10000);
    expect(engine.load_external_subtitle).toHaveBeenCalledWith({
      label: 'Movie.spa.srt',
      lang: 'spa',
      url: '/api/playback/sessions/sess-1/subtitles/10000.srt?token=tok',
    });

    menu.select(1);
    expect(selected_sidecar).toBeNull();
    expect(engine.select_subtitle).toHaveBeenCalledWith(1);

    expect(find_preferred_track_id('spa', true, state.subtitle_tracks, session.subtitle_tracks)).toBe(10000);
    expect(find_preferred_track_id('eng', true, state.subtitle_tracks, session.subtitle_tracks)).toBe(1);
  });
});
