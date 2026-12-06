import { Captions, ListVideo, Maximize, Minimize, Pause, PictureInPicture2, Play, Settings, SkipForward, Users } from 'lucide-react';
import type { EngineState } from '../engine/types';
import type { Panel } from '../panels/panel';
import { PlayerButton } from './player_button';
import { SeekBar } from './seek_bar';
import { SettingsMenu, type ExternalSubtitleMenu, type SettingsMenuPage, type SubtitleTimingControls } from './settings_menu';
import { TimeDisplay } from './time_display';
import type { PipState } from './use_pip';
import type { TrackMenu } from './use_tracks';
import { Volume } from './volume';

type Props = {
  state: EngineState;
  duration: number | null;
  audio: TrackMenu;
  subtitles: TrackMenu;
  external_subtitles: ExternalSubtitleMenu;
  speed: number;
  subtitle_timing: SubtitleTimingControls;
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
    <SeekBar time={state.time} duration={props.duration} buffered={state.buffered} on_seek={props.on_seek} on_drag={props.on_drag} />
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
        <Volume volume={state.volume} muted={state.muted} on_volume={props.on_volume} on_mute={props.on_mute} />
        <TimeDisplay time={state.time} duration={props.duration} />
      </div>
      <div className="player-pill control-group">
        {props.has_episodes && <PlayerButton label="Episodes" pressed={panel === 'episodes'} on_click={() => props.on_panel(panel === 'episodes' ? null : 'episodes')}><ListVideo /></PlayerButton>}
        <PlayerButton label="Watch Party" pressed={panel === 'party' || props.party_active} on_click={() => props.on_panel(panel === 'party' ? null : 'party')}><Users /></PlayerButton>
        {subtitles.options.length > 0 && <PlayerButton label="Subtitles" shortcut="c" pressed={subtitles.selected !== null} on_click={props.on_toggle_subtitles}><Captions /></PlayerButton>}
        <PlayerButton label="Settings" expanded={menu !== null} on_click={() => props.on_menu(menu ? null : 'main')}><Settings /></PlayerButton>
        {props.pip.supported && <PlayerButton label={props.pip.active ? 'Exit Picture in Picture' : 'Picture in Picture'} pressed={props.pip.active} on_click={props.pip.toggle}><PictureInPicture2 /></PlayerButton>}
        <PlayerButton label={fullscreen.active ? 'Exit full screen' : 'Full screen'} shortcut="f" on_click={fullscreen.toggle}>
          {fullscreen.active ? <Minimize /> : <Maximize />}
        </PlayerButton>
      </div>
    </div>
    {menu && <SettingsMenu page={menu} audio={props.audio} subtitles={subtitles} external_subtitles={props.external_subtitles} speed={props.speed} subtitle_timing={props.subtitle_timing}
      source_label={props.source_label} on_speed={props.on_speed} on_page={props.on_menu} on_sources={open_sources} />}
  </div>;
}
