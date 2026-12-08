import type { ResizeMode } from '../../platform/android_player';
import type { SubtitleStyle } from '../player/subtitle_style';

export type TimeRange = { start: number; end: number };

export type EngineTrack = { id: number; language: string | null; title: string | null; codec: string | null; channels: number | null };

export type AudioDevice = { name: string; description: string };

export type EngineState = {
  paused: boolean;
  time: number;
  duration: number | null;
  buffered: TimeRange[];
  volume: number;
  muted: boolean;
  waiting: boolean;
  ended: boolean;
  error: string | null;
  audio_tracks: EngineTrack[];
  subtitle_tracks: EngineTrack[];
  audio_devices: AudioDevice[];
  audio_device: string | null;
  audio: number | null;
  subtitle: number | null;
  speed: number;
  subtitle_offset: number;
};

export type SubtitleFile = { id: number; url: string; language: string | null; title: string | null };

export type Media = {
  url: string;
  protocol: 'file' | 'hls';
  start: number;
  subtitles: SubtitleFile[];
  subtitle: number | null;
  title?: string;
  subtitle_text?: string;
  artwork_url?: string;
};

export type Engine = {
  kind: 'mpv' | 'android' | 'browser';
  max_volume: number;
  load: (media: Media) => void;
  play: () => void;
  pause: () => void;
  seek: (seconds: number) => void;
  set_volume: (volume: number) => void;
  set_muted: (muted: boolean) => void;
  select_audio: (id: number) => void;
  select_audio_device?: (name: string) => void;
  select_subtitle: (id: number | null) => void;
  load_external_subtitle: (sub: { label: string; lang: string; url: string }) => void;
  set_speed: (speed: number) => void;
  set_subtitle_offset: (seconds: number) => void;
  set_resize_mode?: (mode: ResizeMode) => void;
  set_subtitle_style?: (style: SubtitleStyle) => void;
  destroy: () => void;
  subscribe: (listener: () => void) => () => void;
  state: () => EngineState;
};

export const INITIAL_STATE: EngineState = {
  paused: true,
  time: 0,
  duration: null,
  buffered: [],
  volume: 100,
  muted: false,
  waiting: true,
  ended: false,
  error: null,
  audio_tracks: [],
  subtitle_tracks: [],
  audio_devices: [],
  audio_device: null,
  audio: null,
  subtitle: null,
  speed: 1,
  subtitle_offset: 0,
};
