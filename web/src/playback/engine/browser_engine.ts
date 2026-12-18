import type Hls from 'hls.js';
import { create_state_store } from './state_store';
import { apply_cue_offset, clamp_subtitle_offset, type CueBaseline } from './subtitle_offset';
import type { Engine, EngineTrack, Media, SubtitleFile, TimeRange } from './types';
import { remember_volume, saved_volume } from './volume_memory';

function ranges(video: HTMLVideoElement): TimeRange[] {
  return Array.from({ length: video.buffered.length }, (_, index) => ({ start: video.buffered.start(index), end: video.buffered.end(index) }));
}

function subtitle_track(file: SubtitleFile): EngineTrack {
  return { id: file.id, language: file.language, title: file.title, codec: null, channels: null };
}

const MAX_BROWSER_VOLUME = 200;

let hls_loader: Promise<typeof import('hls.js')> | null = null;

function load_hls() {
  hls_loader ??= import('hls.js').catch(error => {
    hls_loader = null;
    throw error;
  });
  return hls_loader;
}

export function create_browser_engine(video: HTMLVideoElement): Engine {
  const store = create_state_store();
  const baselines = new WeakMap<object, CueBaseline>();
  let hls: Hls | null = null;
  let load_abort: AbortController | null = null;
  let audio_ctx: AudioContext | null = null;
  let gain_node: GainNode | null = null;
  let loading = 0;
  let pending_seek: number | null = null;
  let current_speed = 1;
  let current_offset = 0;
  let current_volume = saved_volume();
  video.volume = Math.min(current_volume, 100) / 100;

  function apply_gain(volume: number) {
    if (volume <= 100) {
      if (gain_node) gain_node.gain.value = 1;
      return;
    }
    try {
      if (!audio_ctx) {
        const AudioCtor = window.AudioContext ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
        if (!AudioCtor) return;
        audio_ctx = new AudioCtor();
        const source = audio_ctx.createMediaElementSource(video);
        gain_node = audio_ctx.createGain();
        source.connect(gain_node);
        gain_node.connect(audio_ctx.destination);
      }
      if (audio_ctx.state === 'suspended') void audio_ctx.resume().catch(() => undefined);
      if (gain_node) gain_node.gain.value = volume / 100;
    } catch {
      undefined;
    }
  }

  const sync = () => store.update({
    paused: video.paused,
    time: video.currentTime,
    duration: Number.isFinite(video.duration) ? video.duration : null,
    buffered: ranges(video),
    volume: current_volume > 100 ? current_volume : Math.round(video.volume * 100),
    muted: video.muted,
    ended: video.ended,
  });
  const events = ['play', 'pause', 'timeupdate', 'durationchange', 'progress', 'volumechange', 'ended', 'seeked', 'loadedmetadata'];
  for (const name of events) video.addEventListener(name, sync);
  video.addEventListener('waiting', () => store.update({ waiting: true }));
  function resume_native_stream() {
    if (pending_seek === null || !video.readyState) return;
    const ranges = video.seekable;
    for (let index = 0; index < ranges.length; index++) {
      if (pending_seek < ranges.start(index) || pending_seek > ranges.end(index)) continue;
      video.currentTime = pending_seek;
      pending_seek = null;
      sync();
      return;
    }
  }
  function ready() {
    resume_native_stream();
    if (pending_seek === null && !video.seeking) {
      sync();
      store.update({ waiting: false });
    }
  }
  for (const name of ['loadedmetadata', 'durationchange', 'progress', 'timeupdate']) video.addEventListener(name, resume_native_stream);
  video.addEventListener('playing', ready);
  video.addEventListener('canplay', ready);
  video.addEventListener('seeking', () => store.update({ waiting: true, time: video.currentTime }));
  video.addEventListener('error', () => store.update({ error: video.error?.message || 'This video could not be played.', waiting: false }));

  function sync_subtitle_cues() {
    for (const track of Array.from(video.textTracks)) {
      if (track.cues) apply_cue_offset(Array.from(track.cues), current_offset, baselines);
    }
  }

  function show_subtitle(id: number | null) {
    for (const track of Array.from(video.textTracks)) track.mode = track.id === String(id) ? 'showing' : 'disabled';
    sync_subtitle_cues();
    store.update({ subtitle: id });
  }

  function attach_subtitles(files: SubtitleFile[], selected: number | null) {
    for (const element of Array.from(video.querySelectorAll('track'))) element.remove();
    for (const file of files) {
      const element = document.createElement('track');
      element.kind = 'subtitles';
      element.id = String(file.id);
      element.src = file.url;
      element.label = file.title ?? file.language ?? `Track ${file.id}`;
      if (file.language) element.srclang = file.language;
      element.addEventListener('load', sync_subtitle_cues);
      video.append(element);
    }
    store.update({ subtitle_tracks: files.map(subtitle_track) });
    show_subtitle(selected);
  }

  function release() {
    pending_seek = null;
    load_abort?.abort();
    load_abort = null;
    hls?.destroy();
    hls = null;
    video.removeAttribute('src');
    video.load();
  }

  async function attach(media: Media, attempt: number) {
    if (media.protocol === 'file' || video.canPlayType('application/vnd.apple.mpegurl')) {
      if (media.protocol === 'hls' && media.start > 0) pending_seek = media.start;
      video.src = media.url;
      return;
    }
    const { default: Player } = await load_hls();
    if (attempt !== loading) return;
    hls = new Player({ startPosition: media.start });
    hls.on(Player.Events.ERROR, (_, data) => { if (data.fatal) store.update({ error: data.details, waiting: false }); });
    hls.loadSource(media.url);
    hls.attachMedia(video);
  }

  return {
    kind: 'browser',
    max_volume: MAX_BROWSER_VOLUME,
    load(media) {
      const attempt = ++loading;
      release();
      load_abort = new AbortController();
      store.reset('volume', 'muted', 'speed', 'subtitle_offset');
      store.update({ volume: current_volume, muted: video.muted, speed: current_speed, subtitle_offset: current_offset });
      if (current_volume > 100) apply_gain(current_volume);
      video.addEventListener('loadedmetadata', () => {
        if (attempt !== loading) return;
        video.playbackRate = current_speed;
        if (media.start > 0 && media.protocol === 'file') video.currentTime = media.start;
        attach_subtitles(media.subtitles, media.subtitle);
      }, { once: true, signal: load_abort.signal });
      void attach(media, attempt).then(() => {
        if (attempt === loading) void video.play().catch(() => sync());
      });
    },
    play: () => { void video.play().catch(() => sync()); },
    pause: () => video.pause(),
    seek: seconds => {
      pending_seek = null;
      video.currentTime = Math.max(0, seconds);
    },
    set_volume: volume => {
      const clamped = Math.min(Math.max(Math.round(volume), 0), MAX_BROWSER_VOLUME);
      current_volume = clamped;
      video.volume = Math.min(clamped, 100) / 100;
      video.muted = clamped <= 0;
      apply_gain(clamped);
      remember_volume(clamped);
      store.update({ volume: clamped, muted: clamped <= 0 });
    },
    set_muted: muted => { video.muted = muted; },
    select_audio: () => undefined,
    select_subtitle: show_subtitle,
    load_external_subtitle: sub => {
      for (const existing of Array.from(video.querySelectorAll('track[data-external="true"]'))) existing.remove();
      const element = document.createElement('track');
      element.kind = 'subtitles';
      element.id = 'external-subtitle';
      element.dataset.external = 'true';
      element.src = sub.url;
      element.label = sub.label;
      if (sub.lang) element.srclang = sub.lang;
      element.addEventListener('load', sync_subtitle_cues);
      video.append(element);
      for (const track of Array.from(video.textTracks)) track.mode = track.id === 'external-subtitle' ? 'showing' : 'disabled';
      sync_subtitle_cues();
      store.update({ subtitle: null });
    },
    set_speed: speed => {
      current_speed = speed;
      video.playbackRate = speed;
      store.update({ speed });
    },
    set_subtitle_offset: seconds => {
      current_offset = clamp_subtitle_offset(seconds);
      sync_subtitle_cues();
      store.update({ subtitle_offset: current_offset });
    },
    destroy: () => {
      loading++;
      release();
      if (audio_ctx) {
        void audio_ctx.close().catch(() => undefined);
        audio_ctx = null;
        gain_node = null;
      }
    },
    subscribe: store.subscribe,
    state: store.state,
  };
}
