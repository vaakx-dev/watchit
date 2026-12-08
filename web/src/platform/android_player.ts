import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { EngineState, EngineTrack, TimeRange } from '../playback/engine/types';
import { IS_ANDROID_TAURI } from './platform';

interface NativeAudioTrack {
  id: string;
  label: string;
  language: string | null;
  codec: string | null;
  channels: number | null;
  selected: boolean;
}

interface NativeSubtitleTrack {
  id: string;
  label: string;
  language: string | null;
  codec: string | null;
  selected: boolean;
}

interface NativePlayerState {
  active: boolean;
  playing: boolean;
  buffering: boolean;
  ended: boolean;
  position_ms: number;
  duration_ms: number;
  buffered_ms: number;
  speed: number;
  error: string | null;
  audio_tracks: NativeAudioTrack[];
  subtitle_tracks: NativeSubtitleTrack[];
}

interface NativeLoadOptions {
  url: string;
  title?: string;
  subtitle?: string;
  artwork_url?: string;
  subtitle_url?: string;
  start_position_ms?: number;
  headers?: Record<string, string>;
}

interface NativeSubtitleOptions {
  track_id?: string | null;
  external_url?: string | null;
  offset_ms?: number;
}

interface BackgroundActivityOptions {
  active: boolean;
  title?: string;
  subtitle?: string;
  progress?: number;
  paused?: boolean;
}

interface NetworkState {
  connected: boolean;
  wifi: boolean;
  cellular: boolean;
  vpn: boolean;
}

interface MappedNativeState {
  patch: Partial<EngineState>;
  audio_id_map: Map<number, string>;
  subtitle_id_map: Map<number, string>;
}

const NATIVE_PLAYER_EVENT = 'native-player-state';
const NETWORK_CHANGED_EVENT = 'network-changed';
const DEEP_LINK_EVENT = 'deep-link';
const BACKGROUND_PAUSE_TOGGLE_EVENT = 'background-pause-toggle-requested';

type ResizeMode = 'fit' | 'zoom' | 'fill';
type HapticKind = 'light' | 'medium' | 'heavy' | 'long_press';

interface NativeSubtitleStyle {
  font_scale: number;
  bg_opacity: number;
  bottom_padding_fraction: number;
}

interface NativeStorageInfo {
  free_bytes: number;
  total_bytes: number;
}

let cached_is_tv: Promise<boolean> | null = null;

function absolute_media_url(raw: string, base?: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return '';
  if (/^https?:\/\//i.test(trimmed)) return trimmed;
  const origin = base ?? (typeof window !== 'undefined' ? window.location.href : 'http://127.0.0.1/');
  try {
    return new URL(trimmed, origin).href;
  } catch {
    return trimmed;
  }
}

function seconds_from_ms(ms: number): number {
  return Number.isFinite(ms) && ms > 0 ? ms / 1000 : 0;
}

function map_audio_tracks(tracks: readonly NativeAudioTrack[]) {
  const mapped: EngineTrack[] = [];
  const id_map = new Map<number, string>();
  let selected: number | null = null;
  tracks.forEach((track, index) => {
    const numeric_id = index + 1;
    id_map.set(numeric_id, track.id);
    if (track.selected) selected = numeric_id;
    mapped.push({
      id: numeric_id,
      language: track.language,
      title: track.label || null,
      codec: track.codec,
      channels: track.channels,
    });
  });
  return { tracks: mapped, id_map, selected };
}

function map_subtitle_tracks(tracks: readonly NativeSubtitleTrack[]) {
  const mapped: EngineTrack[] = [];
  const id_map = new Map<number, string>();
  let selected: number | null = null;
  tracks.forEach((track, index) => {
    const numeric_id = index + 1;
    id_map.set(numeric_id, track.id);
    if (track.selected) selected = numeric_id;
    mapped.push({
      id: numeric_id,
      language: track.language,
      title: track.label || null,
      codec: track.codec,
      channels: null,
    });
  });
  return { tracks: mapped, id_map, selected };
}

function map_buffered(buffered_ms: number): TimeRange[] {
  const end = seconds_from_ms(buffered_ms);
  return end > 0 ? [{ start: 0, end }] : [];
}

function map_native_state(native: NativePlayerState): MappedNativeState {
  const audio = map_audio_tracks(native.audio_tracks);
  const subtitle = map_subtitle_tracks(native.subtitle_tracks);
  const duration = native.duration_ms > 0 ? seconds_from_ms(native.duration_ms) : null;
  const speed = Number.isFinite(native.speed) && native.speed > 0 ? native.speed : 1;
  return {
    patch: {
      paused: !native.playing,
      waiting: native.buffering,
      ended: native.ended,
      time: seconds_from_ms(native.position_ms),
      duration,
      buffered: map_buffered(native.buffered_ms),
      speed,
      error: native.error,
      audio_tracks: audio.tracks,
      subtitle_tracks: subtitle.tracks,
      audio: audio.selected,
      subtitle: subtitle.selected,
    },
    audio_id_map: audio.id_map,
    subtitle_id_map: subtitle.id_map,
  };
}

function native_player_load(options: NativeLoadOptions): Promise<void> {
  return invoke<void>('native_player_load', {
    url: options.url,
    title: options.title,
    subtitle: options.subtitle,
    artwork_url: options.artwork_url,
    subtitle_url: options.subtitle_url,
    start_position_ms: options.start_position_ms,
    headers: options.headers,
  });
}

function native_player_play(): Promise<void> {
  return invoke<void>('native_player_play');
}

function native_player_pause(): Promise<void> {
  return invoke<void>('native_player_pause');
}

function native_player_seek(position_ms: number): Promise<void> {
  return invoke<void>('native_player_seek', { position_ms: Math.max(0, Math.round(position_ms)) });
}

function native_player_set_speed(speed: number): Promise<void> {
  return invoke<void>('native_player_set_speed', { speed });
}

function native_player_set_volume(level: number): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_player_set_volume', { level: Math.min(Math.max(level, 0), 1) }).catch(() => undefined);
}

function native_player_set_muted(muted: boolean): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_player_set_muted', { muted }).catch(() => undefined);
}

function native_player_set_controls_visible(visible: boolean): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_player_set_controls_visible', { visible }).catch(() => undefined);
}

function native_player_set_subtitle(options: NativeSubtitleOptions): Promise<void> {
  return invoke<void>('native_player_set_subtitle', {
    track_id: options.track_id ?? null,
    external_url: options.external_url ?? null,
    offset_ms: options.offset_ms !== undefined ? Math.round(options.offset_ms) : undefined,
  });
}

function native_player_set_audio(track_id: string): Promise<void> {
  return invoke<void>('native_player_set_audio', { track_id });
}

function native_player_stop(): Promise<void> {
  return invoke<void>('native_player_stop');
}

function native_player_enter_pip(): Promise<void> {
  return invoke<void>('native_player_enter_pip');
}

function native_player_state(): Promise<NativePlayerState> {
  return invoke<NativePlayerState>('native_player_state');
}

function listen_native_player_state(handler: (state: NativePlayerState) => void): () => void {
  const unlisten = listen<NativePlayerState>(NATIVE_PLAYER_EVENT, event => handler(event.payload));
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

function set_background_activity(options: BackgroundActivityOptions): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('set_background_activity', {
    active: options.active,
    title: options.title,
    subtitle: options.subtitle,
    progress: options.progress !== undefined ? Math.round(options.progress) : undefined,
    paused: options.paused,
  }).catch(() => undefined);
}

function listen_background_pause_toggle(handler: () => void): () => void {
  if (!IS_ANDROID_TAURI) return () => undefined;
  const unlisten = listen<unknown>(BACKGROUND_PAUSE_TOGGLE_EVENT, () => handler());
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

function listen_network_changed(handler: (state: NetworkState) => void): () => void {
  if (!IS_ANDROID_TAURI) return () => undefined;
  const unlisten = listen<NetworkState>(NETWORK_CHANGED_EVENT, event => handler(event.payload));
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

function native_player_set_resize_mode(mode: ResizeMode): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_player_set_resize_mode', { mode }).catch(() => undefined);
}

function native_set_orientation_lock(locked: boolean): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_set_orientation_lock', { locked }).catch(() => undefined);
}

function native_set_brightness(level: number): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_set_brightness', { level: Math.min(Math.max(level, 0), 1) }).catch(() => undefined);
}

function native_get_brightness(): Promise<number> {
  if (!IS_ANDROID_TAURI) return Promise.resolve(0.5);
  return invoke<number>('native_get_brightness').catch(() => 0.5);
}

function native_set_volume(level: number): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_set_volume', { level: Math.min(Math.max(level, 0), 1) }).catch(() => undefined);
}

function native_get_volume(): Promise<number> {
  if (!IS_ANDROID_TAURI) return Promise.resolve(0.5);
  return invoke<number>('native_get_volume').catch(() => 0.5);
}

function native_player_set_subtitle_style(style: NativeSubtitleStyle): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_player_set_subtitle_style', {
    font_scale: style.font_scale,
    bg_opacity: style.bg_opacity,
    bottom_padding_fraction: style.bottom_padding_fraction,
  }).catch(() => undefined);
}

function native_haptic(kind: HapticKind): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_haptic', { kind }).catch(() => undefined);
}

function native_storage_info(): Promise<NativeStorageInfo | null> {
  if (!IS_ANDROID_TAURI) return Promise.resolve(null);
  return invoke<NativeStorageInfo>('native_storage_info').catch(() => null);
}

function take_pending_deep_link(): Promise<string | null> {
  if (!IS_ANDROID_TAURI) return Promise.resolve(null);
  return invoke<string | null>('native_take_pending_deep_link')
    .catch(() => invoke<string | null>('take_pending_deep_link'))
    .catch(() => null);
}

function native_take_pending_deep_link(): Promise<string | null> {
  return take_pending_deep_link();
}

async function native_copy_sensitive_text(text: string): Promise<boolean> {
  if (IS_ANDROID_TAURI) {
    try {
      await invoke<void>('native_copy_sensitive_text', { text });
      return true;
    } catch {
      return false;
    }
  }
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      return false;
    }
  }
  return false;
}

function native_set_system_bars_theme(theme: 'dark' | 'light'): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_set_system_bars_theme', { theme }).catch(() => undefined);
}

function native_set_shake_to_report(enabled: boolean): Promise<void> {
  if (!IS_ANDROID_TAURI) return Promise.resolve();
  return invoke<void>('native_set_shake_to_report', { enabled }).catch(() => undefined);
}

function listen_deep_link(handler: (url: string) => void): () => void {
  if (!IS_ANDROID_TAURI) return () => undefined;
  const unlisten = listen<string>(DEEP_LINK_EVENT, event => {
    if (typeof event.payload === 'string') handler(event.payload);
  });
  return () => { void unlisten.then(stop => stop()).catch(() => undefined); };
}

function is_tv(): Promise<boolean> {
  if (!IS_ANDROID_TAURI) return Promise.resolve(false);
  if (!cached_is_tv) {
    cached_is_tv = invoke<boolean>('native_is_tv').catch(() => false);
  }
  return cached_is_tv;
}

export {
  absolute_media_url,
  is_tv,
  listen_background_pause_toggle,
  listen_deep_link,
  listen_native_player_state,
  listen_network_changed,
  map_native_state,
  native_copy_sensitive_text,
  native_get_brightness,
  native_get_volume,
  native_haptic,
  native_player_enter_pip,
  native_player_load,
  native_player_pause,
  native_player_play,
  native_player_seek,
  native_player_set_audio,
  native_player_set_controls_visible,
  native_player_set_muted,
  native_player_set_resize_mode,
  native_player_set_speed,
  native_player_set_subtitle,
  native_player_set_subtitle_style,
  native_player_set_volume,
  native_player_state,
  native_player_stop,
  native_set_brightness,
  native_set_orientation_lock,
  native_set_shake_to_report,
  native_set_system_bars_theme,
  native_set_volume,
  native_storage_info,
  native_take_pending_deep_link,
  set_background_activity,
  take_pending_deep_link,
  type BackgroundActivityOptions,
  type HapticKind,
  type MappedNativeState,
  type NativeAudioTrack,
  type NativeLoadOptions,
  type NativePlayerState,
  type NativeStorageInfo,
  type NativeSubtitleOptions,
  type NativeSubtitleStyle,
  type NativeSubtitleTrack,
  type NetworkState,
  type ResizeMode,
};
