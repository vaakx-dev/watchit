import { useEffect, useMemo, useRef, useState } from 'react';
import type { Title } from '../catalog/types';
import type { EngineState } from '../playback/engine/types';
import { CustomOverlay } from '../playback/player/layout/custom_overlay';
import '../playback/player/layout/layout_editor.css';
import { build_preset_layout } from '../playback/player/layout/presets';
import type { DeviceKind, PlayerLayout, PresetId } from '../playback/player/layout/types';
import '../playback/player/player.css';
import './player_step.css';

interface PlayerPreviewMedia {
  backdrop?: string | null;
  title?: string | null;
  series_title?: string | null;
  season?: number | null;
  episode?: number | null;
}

interface PlayerPresetPreviewProps {
  preset: PresetId;
  device: DeviceKind;
  layout?: PlayerLayout;
  preview_media?: PlayerPreviewMedia | null;
}

const NOOP = () => {};
const EMPTY_HOVER = {};

const PREVIEW_ENGINE_STATE: EngineState = {
  paused: false,
  time: 1458,
  duration: 3250,
  buffered: [{ start: 0, end: 2240 }],
  volume: 85,
  muted: false,
  waiting: false,
  ended: false,
  error: null,
  audio_tracks: [],
  subtitle_tracks: [],
  audio_devices: [],
  audio_device: null,
  audio: null,
  subtitle: 1,
  speed: 1,
  subtitle_offset: 0,
};

const FULLSCREEN_STUB = { active: false, toggle: NOOP };
const PIP_STUB = { supported: true, active: false, toggle: NOOP };

function build_preview_title(media?: PlayerPreviewMedia | null): Title {
  const clean_title = media?.title?.trim() || 'Now Playing';
  const clean_series = media?.series_title?.trim() || null;
  const backdrop = media?.backdrop?.trim() || '';

  return {
    id: 'preview-title',
    title: clean_title,
    year: null,
    artwork: backdrop,
    backdrop,
    minutes: 54,
    synopsis: '',
    director: '',
    cast: '',
    imdb_id: null,
    tmdb_id: null,
    season: clean_series ? (media?.season ?? null) : null,
    episode: clean_series ? (media?.episode ?? null) : null,
    series: clean_series
      ? { id: 'preview-series', title: clean_series, imdb_id: null, tmdb_id: null }
      : null,
    related: [],
    images: [],
    source_url: '',
    popularity: null,
    trailers: [],
    genres: [],
    kind: clean_series ? 'episode' : 'movie',
    anime: false,
    imdb_rating: null,
  };
}

function PlayerPresetPreview({ preset, device, layout: custom_layout, preview_media }: PlayerPresetPreviewProps) {
  const frame_ref = useRef<HTMLDivElement>(null);
  const stage_width = device === 'mobile' ? 844 : 1280;
  const stage_height = device === 'mobile' ? 475 : 720;
  const [fit, set_fit] = useState({ scale: 0.36, left: 0, top: 0 });
  const [failed_backdrop, set_failed_backdrop] = useState<string | null>(null);

  const layout = useMemo(() => custom_layout ?? build_preset_layout(preset, device), [custom_layout, preset, device]);
  const title = useMemo(() => build_preview_title(preview_media), [preview_media]);
  const backdrop_url = preview_media?.backdrop?.trim() || null;
  const show_backdrop = Boolean(backdrop_url && failed_backdrop !== backdrop_url);

  useEffect(() => {
    const element = frame_ref.current;
    if (!element) return;
    function update() {
      if (!element) return;
      const width = element.clientWidth;
      const height = element.clientHeight;
      if (width > 0 && height > 0) {
        const scale = Math.min(width / stage_width, height / stage_height);
        const left = (width - stage_width * scale) / 2;
        const top = (height - stage_height * scale) / 2;
        set_fit({ scale, left, top });
      }
    }
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, [stage_width, stage_height]);

  return (
    <div
      ref={frame_ref}
      className="player-preview-frame"
      data-preset={preset}
      data-device={device}
      aria-hidden="true"
      inert={true}
    >
      <div
        className="player-preview-scaler"
        style={{
          width: `${stage_width}px`,
          height: `${stage_height}px`,
          left: `${fit.left}px`,
          top: `${fit.top}px`,
          transform: `scale(${fit.scale})`,
        }}
      >
        <div
          className="stage player-preview-stage"
          data-desktop={device !== 'mobile' || undefined}
        >
          {show_backdrop ? (
            <img
              className="player-preview-still"
              src={backdrop_url!}
              alt=""
              onError={() => set_failed_backdrop(backdrop_url)}
            />
          ) : (
            <div className="player-preview-backdrop" />
          )}
          <div className="player-preview-scrim" aria-hidden="true" />
          <div className="player-overlay" data-shown="">
            <CustomOverlay
              layout={layout}
              title={title}
              state={PREVIEW_ENGINE_STATE}
              max_volume={100}
              duration={3250}
              segments={[]}
              subtitles_active={true}
              sleep_badge={null}
              speed={1}
              has_episodes={true}
              has_next={true}
              menu={null}
              panel={null}
              party_active={false}
              fullscreen={FULLSCREEN_STUB}
              pip={PIP_STUB}
              captioned={false}
              editing={false}
              previewing={false}
              top_bar_hover={EMPTY_HOVER}
              bottom_bar_hover={EMPTY_HOVER}
              on_menu={NOOP}
              on_panel={NOOP}
              on_toggle_play={NOOP}
              on_seek={NOOP}
              on_seek_by={NOOP}
              on_stop={NOOP}
              on_next={NOOP}
              on_drag={NOOP}
              on_volume={NOOP}
              on_mute={NOOP}
              on_lock_screen={NOOP}
              on_toggle_always_on_top={device === 'desktop' ? NOOP : undefined}
              on_open_editor={NOOP}
            />
          </div>
        </div>
      </div>
    </div>
  );
}

export {
  build_preview_title,
  FULLSCREEN_STUB,
  PIP_STUB,
  PlayerPresetPreview,
  PREVIEW_ENGINE_STATE,
  type PlayerPresetPreviewProps,
  type PlayerPreviewMedia,
};
