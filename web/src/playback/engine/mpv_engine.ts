import { mpv_subtitle_props } from '../player/subtitle_style';
import { mpv_listen, mpv_send, type MpvValue } from './mpv_bridge';
import { create_state_store } from './state_store';
import { clamp_subtitle_offset } from './subtitle_offset';
import type { AudioDevice, Engine, EngineTrack, SubtitleFile, TimeRange } from './types';
import { remember_volume, saved_volume } from './volume_memory';

const OBSERVED = ['pause', 'time-pos', 'duration', 'volume', 'mute', 'speed', 'sub-delay', 'track-list', 'aid', 'sid', 'paused-for-cache', 'seeking', 'eof-reached', 'demuxer-cache-state', 'audio-device-list', 'audio-device'];
const MAX_MPV_VOLUME = 200;

type MpvTrack = { id: number; type: string; lang?: string; title?: string; codec?: string; 'demux-channel-count'?: number };
type MpvAudioDevice = { name?: unknown; description?: unknown };

const number = (value: unknown) => typeof value === 'number' && Number.isFinite(value) ? value : null;

function parse_audio_devices(list: unknown): AudioDevice[] {
  if (!Array.isArray(list)) return [];
  return (list as MpvAudioDevice[])
    .filter(item => typeof item?.name === 'string' && item.name.length > 0)
    .map(item => ({
      name: String(item.name),
      description: typeof item.description === 'string' && item.description.length > 0 ? item.description : String(item.name),
    }));
}

function tracks(list: unknown, type: string): EngineTrack[] {
  if (!Array.isArray(list)) return [];
  return (list as MpvTrack[]).filter(track => track.type === type).map(track => ({
    id: track.id,
    language: track.lang ?? null,
    title: track.title ?? null,
    codec: track.codec ?? null,
    channels: track['demux-channel-count'] ?? null,
  }));
}

function seekable(cache: unknown): TimeRange[] {
  const list = cache && typeof cache === 'object' && 'seekable-ranges' in cache ? cache['seekable-ranges'] : null;
  return Array.isArray(list) ? list.filter(range => number(range?.start) !== null && number(range?.end) !== null) : [];
}

const set = (name: string, value: MpvValue) => mpv_send(['mpv-set-prop', [name, value]]);

export function create_mpv_engine(): Engine {
  const store = create_state_store();
  const flags = { cache: false, seeking: false };
  const waiting = () => flags.cache || flags.seeking;
  let pending: SubtitleFile[] = [];

  function change(name: string, data: unknown) {
    if (name === 'pause') store.update({ paused: data === true });
    if (name === 'time-pos') store.update({ time: number(data) ?? 0 });
    if (name === 'duration') store.update({ duration: number(data) });
    if (name === 'volume') store.update({ volume: number(data) ?? 100 });
    if (name === 'mute') store.update({ muted: data === true });
    if (name === 'speed') store.update({ speed: number(data) ?? 1 });
    if (name === 'sub-delay') store.update({ subtitle_offset: clamp_subtitle_offset(number(data) ?? 0) });
    if (name === 'track-list') add_subtitles();
    if (name === 'track-list') store.update({ audio_tracks: tracks(data, 'audio'), subtitle_tracks: tracks(data, 'sub') });
    if (name === 'audio-device-list') store.update({ audio_devices: parse_audio_devices(data) });
    if (name === 'audio-device') store.update({ audio_device: typeof data === 'string' ? data : null });
    if (name === 'aid') store.update({ audio: number(data) });
    if (name === 'sid') store.update({ subtitle: number(data) });
    if (name === 'eof-reached') store.update({ ended: data === true });
    if (name === 'demuxer-cache-state') store.update({ buffered: seekable(data) });
    if (name === 'paused-for-cache') flags.cache = data === true;
    if (name === 'seeking') flags.seeking = data === true;
    if (name === 'paused-for-cache' || name === 'seeking') store.update({ waiting: waiting() });
  }

  function add_subtitles() {
    const files = pending;
    pending = [];
    for (const file of files) mpv_send(['mpv-command', ['sub-add', file.url, 'auto', file.title ?? '', file.language ?? '']]);
  }

  const unlisten = mpv_listen(([kind, payload]) => {
    if (kind === 'mpv-prop-change') change(payload.name, payload.data);
    if (kind === 'mpv-event-ended') store.update(payload.reason === 'error' ? { error: 'mpv could not play this file.', waiting: false } : { ended: payload.reason === 'eof' });
  });
  for (const name of OBSERVED) mpv_send(['mpv-observe-prop', name]);
  set('volume', saved_volume());

  return {
    kind: 'mpv',
    max_volume: MAX_MPV_VOLUME,
    load(media) {
      store.reset('volume', 'muted', 'paused', 'speed', 'subtitle_offset', 'audio_devices', 'audio_device');
      set('start', media.start > 0 ? String(media.start) : 'none');
      set('pause', false);
      pending = media.subtitles;
      mpv_send(['mpv-command', ['loadfile', new URL(media.url, window.location.href).href]]);
    },
    play: () => set('pause', false),
    pause: () => set('pause', true),
    seek: seconds => set('time-pos', Math.max(0, seconds)),
    set_volume: volume => {
      const clamped = Math.min(Math.max(volume, 0), MAX_MPV_VOLUME);
      set('volume', clamped);
      set('mute', clamped <= 0);
      remember_volume(clamped);
    },
    set_muted: muted => set('mute', muted),
    select_audio: id => set('aid', id),
    select_audio_device: name => {
      set('audio-device', name);
      store.update({ audio_device: name });
    },
    select_subtitle: id => set('sid', id === null ? 'no' : id),
    load_external_subtitle: sub => {
      mpv_send(['mpv-command', ['sub-add', new URL(sub.url, window.location.href).href, 'select', sub.label, sub.lang]]);
    },
    set_speed: speed => {
      set('speed', speed);
      store.update({ speed });
    },
    set_subtitle_offset: seconds => {
      const clamped = clamp_subtitle_offset(seconds);
      set('sub-delay', clamped);
      store.update({ subtitle_offset: clamped });
    },
    set_resize_mode: mode => {
      set('video-aspect-override', '-1');
      if (mode === 'zoom') {
        set('keepaspect', 'yes');
        set('panscan', 1);
      } else if (mode === 'fill') {
        set('keepaspect', 'no');
        set('panscan', 0);
      } else {
        set('keepaspect', 'yes');
        set('panscan', 0);
      }
    },
    set_subtitle_style: style => {
      const props = mpv_subtitle_props(style);
      set('sub-scale', props.scale);
      set('sub-back-color', props.back_color);
      set('sub-pos', props.pos);
    },
    destroy: () => {
      mpv_send(['mpv-command', ['stop']]);
      unlisten();
    },
    subscribe: store.subscribe,
    state: store.state,
  };
}
