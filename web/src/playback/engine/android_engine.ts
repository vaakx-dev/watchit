import {
  absolute_media_url,
  listen_native_player_state,
  map_native_state,
  native_player_load,
  native_player_pause,
  native_player_play,
  native_player_seek,
  native_player_set_audio,
  native_player_set_muted,
  native_player_set_resize_mode,
  native_player_set_speed,
  native_player_set_subtitle,
  native_player_set_subtitle_style,
  native_player_set_volume,
  native_player_state,
  native_player_stop,
  type NativePlayerState,
} from '../../platform/android_player';
import { active_session } from '../../profiles/session';
import { SESSION_HEADER } from '../../profiles/types';
import { native_subtitle_style } from '../player/subtitle_style';
import { create_state_store } from './state_store';
import { clamp_subtitle_offset } from './subtitle_offset';
import type { Engine, Media } from './types';

function optional_string_field(source: object, key: string): string | undefined {
  if (!(key in source)) return undefined;
  const value = Reflect.get(source, key);
  return typeof value === 'string' && value.trim() ? value.trim() : undefined;
}

function same_origin_session_headers(url: string): Record<string, string> | undefined {
  if (!active_session?.token || typeof window === 'undefined') return undefined;
  try {
    if (new URL(url, window.location.href).origin !== window.location.origin) return undefined;
  } catch {
    return undefined;
  }
  return { [SESSION_HEADER]: active_session.token };
}

function create_android_engine(): Engine {
  const store = create_state_store();
  let audio_ids = new Map<number, string>();
  let subtitle_ids = new Map<number, string>();
  let active_sub_track: string | null = null;
  let active_external_url: string | null = null;
  let offset_ms = 0;

  function apply_native_state(native: NativePlayerState) {
    const mapped = map_native_state(native);
    if (mapped.audio_id_map !== undefined) audio_ids = mapped.audio_id_map;
    if (mapped.subtitle_id_map !== undefined) {
      subtitle_ids = mapped.subtitle_id_map;
      if (!active_external_url) {
        const selected = mapped.patch.subtitle ?? null;
        active_sub_track = selected !== null ? (subtitle_ids.get(selected) ?? null) : null;
      }
    }
    store.update(mapped.patch);
  }

  function apply_subtitle_selection() {
    void native_player_set_subtitle({
      track_id: active_sub_track,
      external_url: active_external_url,
      offset_ms,
    }).catch(() => undefined);
  }

  function report_failure(cause: unknown) {
    const message = cause instanceof Error ? cause.message : String(cause);
    store.update({ error: message || 'Native player failed.', waiting: false });
  }

  const unlisten = listen_native_player_state(apply_native_state);
  void native_player_state().then(apply_native_state).catch(() => undefined);

  return {
    kind: 'android',
    max_volume: 100,
    load(media: Media) {
      store.reset('volume', 'muted', 'paused', 'speed', 'subtitle_offset');
      audio_ids = new Map();
      subtitle_ids = new Map();
      active_sub_track = null;
      active_external_url = null;
      offset_ms = 0;
      const chosen_sub = media.subtitle !== null
        ? media.subtitles.find(sub => sub.id === media.subtitle)
        : undefined;
      const subtitle_url = chosen_sub ? absolute_media_url(chosen_sub.url) : undefined;
      if (subtitle_url) active_external_url = subtitle_url;
      const subtitle_text = optional_string_field(media, 'subtitle_text')
        ?? optional_string_field(media, 'episode_title');
      const raw_artwork = optional_string_field(media, 'artwork_url')
        ?? optional_string_field(media, 'poster_url');
      const artwork_url = raw_artwork ? absolute_media_url(raw_artwork) : undefined;
      const media_url = absolute_media_url(media.url);
      void native_player_load({
        url: media_url,
        title: media.title,
        subtitle: subtitle_text,
        artwork_url,
        subtitle_url,
        start_position_ms: media.start > 0 ? Math.round(media.start * 1000) : 0,
        headers: same_origin_session_headers(media_url),
      }).catch(report_failure);
    },
    play: () => {
      void native_player_play().catch(report_failure);
      store.update({ paused: false });
    },
    pause: () => {
      void native_player_pause().catch(report_failure);
      store.update({ paused: true });
    },
    seek: seconds => {
      const target = Math.max(0, seconds);
      void native_player_seek(target * 1000).catch(report_failure);
      store.update({ time: target });
    },
    set_volume: volume => {
      const clamped = Math.min(Math.max(volume, 0), 100);
      const muted = clamped <= 0;
      void native_player_set_volume(clamped / 100);
      void native_player_set_muted(muted);
      store.update({ volume: clamped, muted });
    },
    set_muted: muted => {
      void native_player_set_muted(muted);
      store.update({ muted });
    },
    select_audio: id => {
      const track_id = audio_ids.get(id);
      if (!track_id) return;
      void native_player_set_audio(track_id).catch(() => undefined);
      store.update({ audio: id });
    },
    select_subtitle: id => {
      active_external_url = null;
      active_sub_track = id === null ? 'off' : (subtitle_ids.get(id) ?? 'off');
      apply_subtitle_selection();
      store.update({ subtitle: id });
    },
    load_external_subtitle: sub => {
      active_sub_track = null;
      active_external_url = absolute_media_url(sub.url);
      apply_subtitle_selection();
    },
    set_speed: speed => {
      void native_player_set_speed(speed).catch(() => undefined);
      store.update({ speed });
    },
    set_subtitle_offset: seconds => {
      const clamped = clamp_subtitle_offset(seconds);
      offset_ms = Math.round(clamped * 1000);
      apply_subtitle_selection();
      store.update({ subtitle_offset: clamped });
    },
    set_resize_mode: mode => {
      void native_player_set_resize_mode(mode);
    },
    set_subtitle_style: style => {
      void native_player_set_subtitle_style(native_subtitle_style(style));
    },
    destroy: () => {
      void native_player_stop().catch(() => undefined);
      unlisten();
    },
    subscribe: store.subscribe,
    state: store.state,
  };
}

export { create_android_engine };
