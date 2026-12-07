import {
  Captions,
  ListVideo,
  Lock,
  Maximize,
  Minimize,
  Moon,
  Pause,
  PictureInPicture2,
  Pin,
  Play,
  RotateCw,
  Settings,
  SkipForward,
  Users,
} from 'lucide-react';
import type { ResizeMode } from '../../platform/android_player';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import type { EngineState } from '../engine/types';
import type { Panel } from '../panels/panel';
import type { PlaybackSegment } from '../segments/segments';
import { PlayerButton } from './player_button';
import { SeekBar } from './seek_bar';
import { SettingsMenu, type ExternalSubtitleMenu, type SettingsMenuPage, type SubtitleTimingControls } from './settings_menu';
import type { SleepMode } from './sleep_timer';
import type { SubtitleStyle } from './subtitle_style';
import { TimeDisplay } from './time_display';
import type { PipState } from './use_pip';
import type { TrackMenu } from './use_tracks';
import { Volume } from './volume';

type Props = {
  state: EngineState;
  max_volume: number;
  duration: number | null;
  segments: PlaybackSegment[];
  audio: TrackMenu;
  subtitles: TrackMenu;
  external_subtitles: ExternalSubtitleMenu;
  speed: number;
  subtitle_timing: SubtitleTimingControls;
  subtitle_style: SubtitleStyle;
  resize_mode: ResizeMode;
  sleep_mode: SleepMode;
  sleep_badge: string | null;
  stats_open: boolean;
  orientation_locked: boolean;
  always_on_top: boolean;
  source_label: string;
  menu: SettingsMenuPage | null;
  panel: Panel | null;
  party_active: boolean;
  has_episodes: boolean;
  next_label: string | null;
  next_ready: boolean;
  pip: PipState;
  fullscreen: { active: boolean; toggle: () => void };
  on_menu: (menu: SettingsMenuPage | null) => void;
  on_panel: (panel: Panel | null) => void;
  on_speed: (speed: number) => void;
  on_audio_device?: (name: string) => void;
  on_subtitle_style: (patch: Partial<SubtitleStyle>) => void;
  on_cycle_resize: () => void;
  on_sleep_mode: (mode: SleepMode) => void;
  on_toggle_stats: () => void;
  on_open_shortcuts: () => void;
  on_lock_screen: () => void;
  on_toggle_orientation_lock: () => void;
  on_toggle_always_on_top: () => void;
  on_toggle_play: () => void;
  on_toggle_subtitles: () => void;
  on_next: () => void;
  on_seek: (seconds: number) => void;
  on_drag: (dragging: boolean) => void;
  on_volume: (volume: number) => void;
  on_mute: (muted: boolean) => void;
};

export function ControlBar(props: Props) {
  const { state, menu, panel, subtitles, fullscreen } = props;
  const open_sources = () => { props.on_menu(null); props.on_panel(panel === 'sources' ? null : 'sources'); };

  return <div className="control-bar" data-menu={menu ?? undefined}>
    <SeekBar time={state.time} duration={props.duration} buffered={state.buffered} segments={props.segments} on_seek={props.on_seek} on_drag={props.on_drag} />
    <div className="control-row">
      <div className="control-group">
        <div className="player-pill play-pill">
          <PlayerButton label={state.paused ? 'Play' : state.waiting ? 'Loading' : 'Pause'} shortcut="k" on_click={props.on_toggle_play}>
            {state.paused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
          </PlayerButton>
          {props.next_label && <PlayerButton label={props.next_label} shortcut="SHIFT+n" on_click={props.on_next}>
            <SkipForward fill="currentColor" />
            {props.next_ready && <span className="next-ready-dot" aria-hidden="true" />}
          </PlayerButton>}
        </div>
        <Volume volume={state.volume} max={props.max_volume} muted={state.muted} on_volume={props.on_volume} on_mute={props.on_mute} />
        <TimeDisplay time={state.time} duration={props.duration} />
        {props.sleep_badge && <button type="button" className="sleep-badge" onClick={() => props.on_menu('sleep')} title="Sleep timer">
          <Moon aria-hidden="true" />
          <span>{props.sleep_badge}</span>
        </button>}
      </div>
      <div className="player-pill control-group">
        {props.has_episodes && <PlayerButton label="Episodes" pressed={panel === 'episodes'} on_click={() => props.on_panel(panel === 'episodes' ? null : 'episodes')}><ListVideo /></PlayerButton>}
        <PlayerButton label="Watch Party" pressed={panel === 'party' || props.party_active} on_click={() => props.on_panel(panel === 'party' ? null : 'party')}><Users /></PlayerButton>
        {subtitles.options.length > 0 && <PlayerButton label="Subtitles" shortcut="c" pressed={subtitles.selected !== null} on_click={props.on_toggle_subtitles}><Captions /></PlayerButton>}
        <PlayerButton label="Lock screen" on_click={props.on_lock_screen}><Lock /></PlayerButton>
        {IS_ANDROID_TAURI && <PlayerButton label={props.orientation_locked ? 'Unlock orientation' : 'Lock orientation'} pressed={props.orientation_locked} on_click={props.on_toggle_orientation_lock}><RotateCw /></PlayerButton>}
        {IS_DESKTOP && <PlayerButton label={props.always_on_top ? 'Unpin mini-player' : 'Pin always on top'} pressed={props.always_on_top} on_click={props.on_toggle_always_on_top}><Pin /></PlayerButton>}
        <PlayerButton label="Settings" expanded={menu !== null} on_click={() => props.on_menu(menu ? null : 'main')}><Settings /></PlayerButton>
        {props.pip.supported && <PlayerButton label={props.pip.active ? 'Exit Picture in Picture' : 'Picture in Picture'} shortcut="p" pressed={props.pip.active} on_click={props.pip.toggle}><PictureInPicture2 /></PlayerButton>}
        <PlayerButton label={fullscreen.active ? 'Exit full screen' : 'Full screen'} shortcut="f" on_click={fullscreen.toggle}>
          {fullscreen.active ? <Minimize /> : <Maximize />}
        </PlayerButton>
      </div>
    </div>
    {menu && <SettingsMenu
      page={menu}
      audio={props.audio}
      audio_devices={state.audio_devices}
      audio_device={state.audio_device}
      subtitles={subtitles}
      external_subtitles={props.external_subtitles}
      speed={props.speed}
      subtitle_timing={props.subtitle_timing}
      subtitle_style={props.subtitle_style}
      resize_mode={props.resize_mode}
      sleep_mode={props.sleep_mode}
      stats_open={props.stats_open}
      source_label={props.source_label}
      on_speed={props.on_speed}
      on_audio_device={props.on_audio_device}
      on_subtitle_style={props.on_subtitle_style}
      on_cycle_resize={props.on_cycle_resize}
      on_sleep_mode={props.on_sleep_mode}
      on_toggle_stats={props.on_toggle_stats}
      on_open_shortcuts={props.on_open_shortcuts}
      on_page={props.on_menu}
      on_sources={open_sources}
    />}
  </div>;
}
