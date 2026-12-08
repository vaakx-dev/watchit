import { useEffect, useRef } from 'react';
import {
  Activity,
  AudioLines,
  Captions,
  Check,
  ChevronLeft,
  ChevronRight,
  Expand,
  Gauge,
  Globe,
  Keyboard,
  Layers,
  Moon,
  Speaker,
  Type,
  type LucideIcon,
} from 'lucide-react';
import type { ResizeMode } from '../../platform/android_player';
import { use_drag_dismiss } from '../../ui/sheet/use_drag_dismiss';
import { set_binge_preferences, use_binge_preferences } from '../binge/preferences';
import { format_speed, format_subtitle_offset, PLAYBACK_SPEEDS } from '../engine/subtitle_offset';
import type { AudioDevice } from '../engine/types';
import type { ExternalSubtitle } from '../subtitles/external';
import { SLEEP_OPTIONS, sleep_mode_label, type SleepMode } from './sleep_timer';
import { SUBTITLE_OPACITIES, SUBTITLE_POSITIONS, SUBTITLE_SIZES, type SubtitleStyle } from './subtitle_style';
import type { TrackMenu } from './use_tracks';

export type SettingsMenuPage = 'main' | 'audio' | 'audio_device' | 'subtitles' | 'sub_style' | 'speed' | 'sleep';

export interface SubtitleTimingControls {
  offset: number;
  earlier: () => void;
  later: () => void;
  reset: () => void;
}

export interface ExternalSubtitleMenu {
  items: readonly ExternalSubtitle[];
  loading: boolean;
  selected_id: string | null;
  select: (sub: ExternalSubtitle) => void;
}

type Props = {
  page: SettingsMenuPage;
  audio: TrackMenu;
  audio_devices: readonly AudioDevice[];
  audio_device: string | null;
  subtitles: TrackMenu;
  external_subtitles: ExternalSubtitleMenu;
  speed: number;
  subtitle_timing: SubtitleTimingControls;
  subtitle_style: SubtitleStyle;
  resize_mode: ResizeMode;
  sleep_mode: SleepMode;
  stats_open: boolean;
  source_label: string;
  touch?: boolean;
  on_speed: (speed: number) => void;
  on_audio_device?: (name: string) => void;
  on_subtitle_style: (patch: Partial<SubtitleStyle>) => void;
  on_cycle_resize: () => void;
  on_sleep_mode: (mode: SleepMode) => void;
  on_toggle_stats: () => void;
  on_open_shortcuts: () => void;
  on_page: (page: SettingsMenuPage | null) => void;
  on_sources: () => void;
};

const TITLES: Record<SettingsMenuPage, string> = {
  main: 'Settings',
  audio: 'Audio track',
  audio_device: 'Audio output',
  subtitles: 'Subtitles',
  sub_style: 'Subtitle style',
  speed: 'Playback speed',
  sleep: 'Sleep timer',
};

const RESIZE_LABELS: Record<ResizeMode, string> = {
  fit: 'Fit',
  zoom: 'Zoom',
  fill: 'Fill',
};

function selected_label(menu: TrackMenu, fallback: string) {
  return menu.options.find(option => option.id === menu.selected)?.label ?? fallback;
}

function MainItem({ icon: Glyph, label, value, on_click }: { icon: LucideIcon; label: string; value: string; on_click: () => void }) {
  return <button type="button" role="menuitem" className="settings-item" aria-haspopup="true" onClick={on_click}>
    <span className="settings-icon"><Glyph /></span>
    <span className="settings-label">{label}</span>
    <span className="settings-value">{value}<ChevronRight /></span>
  </button>;
}

function AutoSkipRow({ label, checked, on_toggle }: { label: string; checked: boolean; on_toggle: () => void }) {
  return <button type="button" role="menuitemcheckbox" aria-checked={checked} className="settings-switch-row" onClick={on_toggle}>
    <span>{label}</span>
    <span className="settings-switch" data-on={checked || undefined} aria-hidden="true" />
  </button>;
}

function AutoSkipSection() {
  const binge = use_binge_preferences();
  const active = [
    binge.auto_skip_intros && 'Intro',
    binge.auto_skip_recaps && 'Recap',
    binge.auto_play_next && 'Next',
  ].filter(Boolean);

  return <div className="settings-autoskip">
    <div className="settings-autoskip-head">
      <span>Auto-Skip</span>
      <span className="settings-autoskip-summary">{active.length ? active.join(' · ') : 'Off'}</span>
    </div>
    <AutoSkipRow label="Auto-skip intros" checked={binge.auto_skip_intros}
      on_toggle={() => set_binge_preferences({ auto_skip_intros: !binge.auto_skip_intros })} />
    <AutoSkipRow label="Auto-skip recaps" checked={binge.auto_skip_recaps}
      on_toggle={() => set_binge_preferences({ auto_skip_recaps: !binge.auto_skip_recaps })} />
    <AutoSkipRow label="Auto-play next episode" checked={binge.auto_play_next}
      on_toggle={() => set_binge_preferences({ auto_play_next: !binge.auto_play_next })} />
  </div>;
}

function MainPage(props: Omit<Props, 'page' | 'on_speed'>) {
  const {
    audio, audio_devices, audio_device, subtitles, external_subtitles, speed, subtitle_timing,
    subtitle_style, resize_mode, sleep_mode, stats_open, source_label, on_page, on_sources,
    on_cycle_resize, on_toggle_stats, on_open_shortcuts,
  } = props;
  const active_external = external_subtitles.items.find(item => item.id === external_subtitles.selected_id);
  const sub_label = active_external?.label ?? selected_label(subtitles, 'Off');
  const sub_active = active_external !== undefined || subtitles.selected !== null;
  const sub_value = sub_active && subtitle_timing.offset !== 0
    ? `${sub_label} · ${format_subtitle_offset(subtitle_timing.offset)}`
    : sub_label;
  const device_label = audio_devices.find(device => device.name === audio_device)?.description ?? 'Default';

  return <div className="settings-list">
    <AutoSkipSection />
    <MainItem icon={Gauge} label="Playback speed" value={format_speed(speed)} on_click={() => on_page('speed')} />
    <MainItem icon={Captions} label="Subtitles" value={sub_value} on_click={() => on_page('subtitles')} />
    <MainItem icon={Type} label="Subtitle style" value={subtitle_style.size.toUpperCase()} on_click={() => on_page('sub_style')} />
    {audio.options.length > 1 && <MainItem icon={AudioLines} label="Audio track" value={selected_label(audio, '')} on_click={() => on_page('audio')} />}
    {audio_devices.length > 0 && <MainItem icon={Speaker} label="Audio output" value={device_label} on_click={() => on_page('audio_device')} />}
    <MainItem icon={Expand} label="Aspect / Zoom" value={RESIZE_LABELS[resize_mode]} on_click={on_cycle_resize} />
    <MainItem icon={Moon} label="Sleep timer" value={sleep_mode_label(sleep_mode)} on_click={() => on_page('sleep')} />
    <MainItem icon={Layers} label="Source" value={source_label} on_click={on_sources} />
    <MainItem icon={Activity} label="Stats for Nerds" value={stats_open ? 'On' : 'Off'} on_click={() => { on_toggle_stats(); on_page(null); }} />
    {!props.touch && <MainItem icon={Keyboard} label="Shortcuts" value="?" on_click={() => { on_page(null); on_open_shortcuts(); }} />}
  </div>;
}

function SpeedPage({ speed, on_speed, on_back, on_close }: { speed: number; on_speed: (speed: number) => void; on_back: () => void; on_close: () => void }) {
  return <>
    <div className="settings-header">
      <button type="button" className="settings-back" aria-label="Back to settings" onClick={on_back}><ChevronLeft /></button>
      <h2>{TITLES.speed}</h2>
    </div>
    <div className="settings-list">
      {PLAYBACK_SPEEDS.map(rate => <button type="button" role="menuitemradio" className="settings-option" key={rate} aria-checked={rate === speed}
        onClick={() => { on_speed(rate); on_close(); }}>
        {rate === speed && <Check />}
        <span className="settings-label">{format_speed(rate)}{rate === 1 && <small>Normal</small>}</span>
      </button>)}
    </div>
  </>;
}

function SleepPage({ mode, on_select, on_back, on_close }: { mode: SleepMode; on_select: (mode: SleepMode) => void; on_back: () => void; on_close: () => void }) {
  return <>
    <div className="settings-header">
      <button type="button" className="settings-back" aria-label="Back to settings" onClick={on_back}><ChevronLeft /></button>
      <h2>{TITLES.sleep}</h2>
    </div>
    <div className="settings-list">
      {SLEEP_OPTIONS.map(option => <button type="button" role="menuitemradio" className="settings-option" key={String(option.mode)} aria-checked={option.mode === mode}
        onClick={() => { on_select(option.mode); on_close(); }}>
        {option.mode === mode && <Check />}
        <span className="settings-label">{option.label}</span>
      </button>)}
    </div>
  </>;
}

function AudioDevicePage({ devices, selected, on_select, on_back, on_close }: {
  devices: readonly AudioDevice[];
  selected: string | null;
  on_select?: (name: string) => void;
  on_back: () => void;
  on_close: () => void;
}) {
  return <>
    <div className="settings-header">
      <button type="button" className="settings-back" aria-label="Back to settings" onClick={on_back}><ChevronLeft /></button>
      <h2>{TITLES.audio_device}</h2>
    </div>
    <div className="settings-list">
      {devices.map(device => {
        const checked = device.name === selected;
        return <button type="button" role="menuitemradio" className="settings-option" key={device.name} aria-checked={checked}
          onClick={() => { on_select?.(device.name); on_close(); }}>
          {checked && <Check />}
          <span className="settings-label">{device.description}</span>
        </button>;
      })}
    </div>
  </>;
}

function SubtitleStylePage({ style, on_update, on_back }: {
  style: SubtitleStyle;
  on_update: (patch: Partial<SubtitleStyle>) => void;
  on_back: () => void;
}) {
  return <>
    <div className="settings-header">
      <button type="button" className="settings-back" aria-label="Back to settings" onClick={on_back}><ChevronLeft /></button>
      <h2>{TITLES.sub_style}</h2>
    </div>
    <div className="settings-style-body">
      <div className="settings-style-group">
        <span className="settings-timing-label">Size</span>
        <div className="settings-chip-row">
          {SUBTITLE_SIZES.map(item => (
            <button type="button" key={item.value} className="settings-nudge" data-active={style.size === item.value || undefined}
              onClick={() => on_update({ size: item.value })}>{item.label}</button>
          ))}
        </div>
      </div>
      <div className="settings-style-group">
        <span className="settings-timing-label">Background</span>
        <div className="settings-chip-row">
          {SUBTITLE_OPACITIES.map(item => (
            <button type="button" key={item.value} className="settings-nudge" data-active={style.opacity === item.value || undefined}
              onClick={() => on_update({ opacity: item.value })}>{item.label}</button>
          ))}
        </div>
      </div>
      <div className="settings-style-group">
        <span className="settings-timing-label">Position</span>
        <div className="settings-chip-row">
          {SUBTITLE_POSITIONS.map(item => (
            <button type="button" key={item.value} className="settings-nudge" data-active={style.position === item.value || undefined}
              onClick={() => on_update({ position: item.value })}>{item.label}</button>
          ))}
        </div>
      </div>
    </div>
  </>;
}

function SubtitleTimingBar({ timing }: { timing: SubtitleTimingControls }) {
  return <div className="settings-timing" aria-label="Subtitle timing">
    <span className="settings-timing-label">Sync</span>
    <div className="settings-timing-controls">
      <button type="button" className="settings-nudge" onClick={timing.earlier}>-0.5s</button>
      <button type="button" className="settings-nudge settings-nudge-reset" disabled={timing.offset === 0} onClick={timing.reset} title="Reset subtitle timing">
        {format_subtitle_offset(timing.offset)}
      </button>
      <button type="button" className="settings-nudge" onClick={timing.later}>+0.5s</button>
    </div>
  </div>;
}

function TrackPage({ title, menu, allow_off, external, timing, on_back, on_close }: {
  title: string;
  menu: TrackMenu;
  allow_off: boolean;
  external?: ExternalSubtitleMenu;
  timing?: SubtitleTimingControls;
  on_back: () => void;
  on_close: () => void;
}) {
  const options = [...(allow_off ? [{ id: null, label: 'Off', detail: null }] : []), ...menu.options];
  const external_active = external?.selected_id ?? null;

  return <>
    <div className="settings-header">
      <button type="button" className="settings-back" aria-label="Back to settings" onClick={on_back}><ChevronLeft /></button>
      <h2>{title}</h2>
    </div>
    <div className="settings-list">
      {options.map(option => {
        const checked = external_active === null && option.id === menu.selected;
        return <button type="button" role="menuitemradio" className="settings-option" key={option.id ?? 'off'} aria-checked={checked}
          onClick={() => { menu.select(option.id); on_close(); }}>
          {checked && <Check />}
          <span className="settings-label">{option.label}{option.detail && <small>{option.detail}</small>}</span>
        </button>;
      })}
      {external && <>
        <div className="settings-subhead"><Globe /><span>Online subtitles</span></div>
        {external.loading && <p className="settings-empty">Searching…</p>}
        {!external.loading && !external.items.length && <p className="settings-empty">No online subtitles found.</p>}
        {external.items.map(sub => {
          const checked = external_active === sub.id;
          return <button type="button" role="menuitemradio" className="settings-option" key={sub.id} aria-checked={checked}
            onClick={() => { external.select(sub); on_close(); }}>
            {checked && <Check />}
            <span className="settings-label">{sub.label}<small>{sub.lang.toUpperCase()}</small></span>
          </button>;
        })}
      </>}
    </div>
    {timing && <SubtitleTimingBar timing={timing} />}
  </>;
}

export function SettingsMenu(props: Props) {
  const { page, audio, subtitles, external_subtitles, speed, subtitle_timing, on_speed, on_page } = props;
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const target = panel.current?.querySelector<HTMLElement>('[aria-checked="true"]') ?? panel.current?.querySelector<HTMLElement>('button');
    target?.focus({ preventScroll: true });
  }, [page]);

  const back = () => on_page('main');
  const close = () => on_page(null);
  const drag_dismiss = use_drag_dismiss(close);
  return <>
    <div className="settings-scrim" data-layout={props.touch ? 'sheet' : 'popover'} aria-hidden="true"
      onPointerDown={event => { event.stopPropagation(); close(); }} />
    <div ref={panel} className="settings-menu" data-layout={props.touch ? 'sheet' : 'popover'} role="menu" aria-label={TITLES[page]}
      onPointerDown={event => event.stopPropagation()} onWheel={event => event.stopPropagation()}>
      {props.touch && <div className="settings-sheet-handle" {...drag_dismiss}><span className="sheet-handle-bar" aria-hidden="true" /></div>}
      {page === 'main' && <MainPage {...props} />}
      {page === 'speed' && <SpeedPage speed={speed} on_speed={on_speed} on_back={back} on_close={close} />}
      {page === 'sleep' && <SleepPage mode={props.sleep_mode} on_select={props.on_sleep_mode} on_back={back} on_close={close} />}
      {page === 'audio_device' && <AudioDevicePage devices={props.audio_devices} selected={props.audio_device} on_select={props.on_audio_device} on_back={back} on_close={close} />}
      {page === 'sub_style' && <SubtitleStylePage style={props.subtitle_style} on_update={props.on_subtitle_style} on_back={back} />}
      {page === 'subtitles' && <TrackPage title={TITLES.subtitles} menu={subtitles} allow_off external={external_subtitles} timing={subtitle_timing} on_back={back} on_close={close} />}
      {page === 'audio' && <TrackPage title={TITLES.audio} menu={audio} allow_off={false} on_back={back} on_close={close} />}
    </div>
  </>;
}
