import { useState } from 'react';
import {
  Captions,
  ListVideo,
  Maximize,
  Minimize,
  Moon,
  Pause,
  Play,
  Settings,
  SkipForward,
} from 'lucide-react';
import type { EngineState } from '../engine/types';
import type { Panel } from '../panels/panel';
import type { PlaybackSegment } from '../segments/segments';
import type { BottomControl } from './layout_controls';
import { PlayerButton } from './player_button';
import { SeekBar } from './seek_bar';
import type { SettingsMenuPage } from './settings_menu';
import { TimeDisplay } from './time_display';
import type { TrackMenu } from './use_tracks';
import { Volume } from './volume';

type Props = {
  state: EngineState;
  max_volume: number;
  duration: number | null;
  segments: PlaybackSegment[];
  subtitles: TrackMenu;
  sleep_badge: string | null;
  menu: SettingsMenuPage | null;
  panel: Panel | null;
  bottom_controls: readonly BottomControl[];
  touch: boolean;
  show_bottom_play: boolean;
  next_label: string | null;
  next_ready: boolean;
  fullscreen: { active: boolean; toggle: () => void };
  on_menu: (menu: SettingsMenuPage | null) => void;
  on_panel: (panel: Panel | null) => void;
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
  const [drag_time, set_drag_time] = useState<number | null>(null);
  const show_play_pill = props.show_bottom_play || props.next_label !== null;

  return <div className="control-bar" data-menu={menu ?? undefined}>
    <SeekBar time={state.time} duration={props.duration} buffered={state.buffered} segments={props.segments}
      on_seek={props.on_seek} on_drag={props.on_drag} on_drag_time={set_drag_time} />
    <div className="control-row">
      <div className="control-group">
        {show_play_pill && <div className="player-pill play-pill">
          {props.show_bottom_play && <PlayerButton label={state.paused ? 'Play' : state.waiting ? 'Loading' : 'Pause'} shortcut="k" on_click={props.on_toggle_play}>
            {state.paused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
          </PlayerButton>}
          {props.next_label && <PlayerButton label={props.next_label} shortcut="SHIFT+n" on_click={props.on_next}>
            <SkipForward fill="currentColor" />
          </PlayerButton>}
        </div>}
        {!props.touch && <Volume volume={state.volume} max={props.max_volume} muted={state.muted} on_volume={props.on_volume} on_mute={props.on_mute} />}
        <TimeDisplay time={drag_time ?? state.time} duration={props.duration} />
        {props.sleep_badge && <button type="button" className="sleep-badge" onClick={() => props.on_menu('sleep')} title="Sleep timer">
          <Moon aria-hidden="true" />
          <span>{props.sleep_badge}</span>
        </button>}
      </div>
      <div className="player-pill control-group">
        {props.bottom_controls.map(control => {
          switch (control) {
            case 'subtitles':
              return <PlayerButton key={control} label="Subtitles" shortcut="c" pressed={subtitles.selected !== null} on_click={props.on_toggle_subtitles}><Captions /></PlayerButton>;
            case 'episodes':
              return <PlayerButton key={control} label="Episodes" pressed={panel === 'episodes'} on_click={() => props.on_panel(panel === 'episodes' ? null : 'episodes')}><ListVideo /></PlayerButton>;
            case 'settings':
              return <PlayerButton key={control} label="Settings" expanded={menu !== null} on_click={() => props.on_menu(menu ? null : 'main')}><Settings /></PlayerButton>;
            case 'fullscreen':
              return <PlayerButton key={control} label={fullscreen.active ? 'Exit full screen' : 'Full screen'} shortcut="f" on_click={fullscreen.toggle}>
                {fullscreen.active ? <Minimize /> : <Maximize />}
              </PlayerButton>;
          }
        })}
      </div>
    </div>
  </div>;
}
