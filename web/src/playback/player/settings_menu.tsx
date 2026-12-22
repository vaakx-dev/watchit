import { useEffect, useRef, type KeyboardEvent, type ReactNode } from 'react';
import {
  Activity,
  AudioLines,
  Check,
  ChevronLeft,
  ChevronRight,
  Expand,
  FastForward,
  Gauge,
  Globe,
  Keyboard,
  Layers,
  Moon,
  PictureInPicture2,
  Pin,
  Repeat,
  RotateCw,
  SlidersHorizontal,
  Speaker,
  Type,
  Undo2,
  Wrench,
  type LucideIcon,
} from 'lucide-react';
import type { ResizeMode } from '../../platform/android_player';
import { set_binge_preferences, use_binge_preferences } from '../binge/preferences';
import { format_speed, format_subtitle_offset, PLAYBACK_SPEEDS } from '../engine/subtitle_offset';
import type { AudioDevice } from '../engine/types';
import type { ExternalSubtitle } from '../subtitles/external';
import { SLEEP_OPTIONS, sleep_mode_label, type SleepMode } from './sleep_timer';
import { SUBTITLE_OPACITIES, SUBTITLE_POSITIONS, SUBTITLE_SIZES, type SubtitleStyle } from './subtitle_style';
import type { PipState } from './use_pip';
import type { TrackMenu } from './use_tracks';
import './settings_menu.css';

export type SettingsMenuPage = 'main' | 'advanced' | 'troubleshoot' | 'auto_skip' | 'resize' | 'audio' | 'audio_device' | 'subtitles' | 'sub_style' | 'speed' | 'sleep';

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
  playback_mode?: string;
  touch?: boolean;
  on_speed: (speed: number) => void;
  on_audio_device?: (name: string) => void;
  on_subtitle_style: (patch: Partial<SubtitleStyle>) => void;
  on_resize: (mode: ResizeMode) => void;
  orientation_locked: boolean;
  on_toggle_orientation?: () => void;
  loop: boolean;
  on_toggle_loop: () => void;
  pip: PipState;
  always_on_top: boolean;
  on_toggle_pin?: () => void;
  on_retry?: () => void;
  on_undo_skip?: () => void;
  on_sleep_mode: (mode: SleepMode) => void;
  on_toggle_stats: () => void;
  on_open_shortcuts: () => void;
  on_customize_layout?: () => void;
  on_page: (page: SettingsMenuPage | null) => void;
  on_sources: () => void;
};

const TITLES: Record<SettingsMenuPage, string> = {
  main: 'Settings',
  advanced: 'Advanced tools',
  troubleshoot: 'Troubleshoot',
  auto_skip: 'Auto-skip',
  resize: 'Aspect / Zoom',
  audio: 'Audio track',
  audio_device: 'Audio output',
  subtitles: 'Subtitles',
  sub_style: 'Subtitle style',
  speed: 'Playback speed',
  sleep: 'Sleep timer',
};

const RESIZE_MODES: readonly ResizeMode[] = ['fit', 'zoom', 'fill'];
const SIZE_LABELS = { small: 'S', normal: 'M', large: 'L', xl: 'XL' };

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

function selected_label(menu: TrackMenu, fallback: string) {
  return menu.options.find(option => option.id === menu.selected)?.label ?? fallback;
}

interface MenuItemProps {
  icon: LucideIcon;
  label: string;
  value?: string;
  shortcut?: string;
  checked?: boolean;
  submenu?: boolean;
  on_click: () => void;
}

function MenuItem({ icon: Glyph, label, value, shortcut, checked, submenu, on_click }: MenuItemProps) {
  return <button type="button" role={checked === undefined ? 'menuitem' : 'menuitemcheckbox'} aria-checked={checked}
    className="settings-item" aria-haspopup={submenu} onClick={on_click}>
    <span className="settings-icon"><Glyph /></span>
    <span className="settings-label">{label}</span>
    {shortcut && <kbd>{shortcut}</kbd>}
    {!shortcut && <span className="settings-value"><span>{value}</span>{submenu && <ChevronRight />}</span>}
  </button>;
}

function PageHeader({ title, on_back }: { title: string; on_back: () => void }) {
  return <div className="settings-header">
    <button type="button" className="settings-back" aria-label="Back" onClick={on_back}><ChevronLeft /></button>
    <h2>{title}</h2>
  </div>;
}

function AutoSkipRow({ label, checked, on_toggle }: { label: string; checked: boolean; on_toggle: () => void }) {
  return <button type="button" role="menuitemcheckbox" aria-checked={checked} className="settings-switch-row" onClick={on_toggle}>
    <span>{label}</span>
    <span className="settings-switch" data-on={checked || undefined} aria-hidden="true" />
  </button>;
}

function AutoSkipPage({ on_back, on_undo }: { on_back: () => void; on_undo?: () => void }) {
  const binge = use_binge_preferences();
  return <>
    <PageHeader title={TITLES.auto_skip} on_back={on_back} />
    <div className="settings-list">
      <AutoSkipRow label="Auto-skip intros" checked={binge.auto_skip_intros}
        on_toggle={() => set_binge_preferences({ auto_skip_intros: !binge.auto_skip_intros })} />
      <AutoSkipRow label="Auto-skip recaps" checked={binge.auto_skip_recaps}
        on_toggle={() => set_binge_preferences({ auto_skip_recaps: !binge.auto_skip_recaps })} />
      <AutoSkipRow label="Auto-play next episode" checked={binge.auto_play_next}
        on_toggle={() => set_binge_preferences({ auto_play_next: !binge.auto_play_next })} />
      {on_undo && <MenuItem icon={Undo2} label="Undo last skip" on_click={on_undo} />}
    </div>
  </>;
}

function MainPage(props: Props) {
  const { audio, audio_devices, speed, subtitle_timing, subtitle_style, resize_mode, sleep_mode, on_page } = props;
  const binge = use_binge_preferences();
  const active = [binge.auto_skip_intros && 'Intro', binge.auto_skip_recaps && 'Recap'].filter(Boolean);
  const style = SIZE_LABELS[subtitle_style.size] + ' · ' + format_subtitle_offset(subtitle_timing.offset);
  return <div className="settings-list">
    <MenuItem submenu icon={Gauge} label={TITLES.speed} value={speed === 1 ? 'Normal' : format_speed(speed)} on_click={() => on_page('speed')} />
    {(audio.options.length > 0 || audio_devices.length > 0) && <MenuItem submenu icon={AudioLines} label={TITLES.audio} value={selected_label(audio, 'Default')} on_click={() => on_page('audio')} />}
    <MenuItem submenu icon={Type} label={TITLES.sub_style} value={style} on_click={() => on_page('sub_style')} />
    <MenuItem submenu icon={Expand} label={TITLES.resize} value={capitalize(resize_mode)} on_click={() => on_page('resize')} />
    <MenuItem submenu icon={Moon} label={TITLES.sleep} value={sleep_mode_label(sleep_mode)} on_click={() => on_page('sleep')} />
    <MenuItem submenu icon={FastForward} label={TITLES.auto_skip} value={active.join(' · ') || 'Off'} on_click={() => on_page('auto_skip')} />
    {props.on_customize_layout && <MenuItem icon={SlidersHorizontal} label="Customize player" shortcut={props.touch ? undefined : 'Shift+E'} on_click={props.on_customize_layout} />}
  </div>;
}

function AdvancedPage(props: Props) {
  const { loop, pip, always_on_top, stats_open, touch, on_page, on_toggle_pin } = props;
  return <div className="settings-list">
    <div className="settings-tools-heading"><strong>{TITLES.advanced}</strong><span>{touch ? 'Hold gear' : 'Right-click · Shift+F10'}</span></div>
    <MenuItem icon={Repeat} label="Loop video" checked={loop} value={loop ? 'On' : 'Off'} on_click={props.on_toggle_loop} />
    {pip.supported && <MenuItem icon={PictureInPicture2} label={pip.active ? 'Exit mini player' : 'Mini player'} shortcut={touch ? undefined : 'P'}
      on_click={() => { pip.toggle(); on_page(null); }} />}
    {on_toggle_pin && <MenuItem icon={Pin} label="Pin on top" checked={always_on_top} value={always_on_top ? 'On' : 'Off'} on_click={on_toggle_pin} />}
    <MenuItem icon={Activity} label="Stats for nerds" checked={stats_open} shortcut={touch ? undefined : 'I'} on_click={() => { props.on_toggle_stats(); on_page(null); }} />
    <MenuItem submenu icon={Wrench} label={TITLES.troubleshoot} value={capitalize(props.playback_mode ?? props.source_label)} on_click={() => on_page('troubleshoot')} />
    {props.on_customize_layout && <MenuItem icon={SlidersHorizontal} label="Customize player" shortcut={touch ? undefined : 'Shift+E'} on_click={props.on_customize_layout} />}
    {!touch && <MenuItem icon={Keyboard} label="Shortcuts" shortcut="?" on_click={props.on_open_shortcuts} />}
  </div>;
}

function SpeedPage({ speed, on_speed, on_back, on_close }: { speed: number; on_speed: (speed: number) => void; on_back: () => void; on_close: () => void }) {
  return <>
    <PageHeader title={TITLES.speed} on_back={on_back} />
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
    <PageHeader title={TITLES.sleep} on_back={on_back} />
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
    <PageHeader title={TITLES.audio_device} on_back={on_back} />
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
    <PageHeader title={TITLES.sub_style} on_back={on_back} />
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

function TrackPage({ title, menu, allow_off, external, children, on_back, on_close }: {
  title: string;
  menu: TrackMenu;
  allow_off: boolean;
  external?: ExternalSubtitleMenu;
  children?: ReactNode;
  on_back: () => void;
  on_close: () => void;
}) {
  const options = [...(allow_off ? [{ id: null, label: 'Off', detail: null }] : []), ...menu.options];
  const external_active = external?.selected_id ?? null;

  return <>
    <PageHeader title={title} on_back={on_back} />
    <div className="settings-list">
      {children}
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
  </>;
}

function navigate_menu(event: KeyboardEvent<HTMLDivElement>) {
  if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
  event.preventDefault();
  const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
  const current = buttons.findIndex(button => button === document.activeElement);
  const step = event.key === 'ArrowUp' ? -1 : 1;
  buttons[(current + step + buttons.length) % buttons.length]?.focus();
}

export function SettingsMenu(props: Props) {
  const { page, audio, subtitles, external_subtitles, speed, subtitle_timing, on_speed, on_page } = props;
  const panel = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const target = panel.current?.querySelector<HTMLElement>('[role="menuitemradio"][aria-checked="true"]') ?? panel.current?.querySelector<HTMLElement>('button');
    target?.focus({ preventScroll: true });
    target?.scrollIntoView({ block: 'nearest' });
  }, [page]);

  const back = () => on_page('main');
  const close = () => on_page(null);
  const device = props.audio_devices.find(item => item.name === props.audio_device)?.description ?? 'Default';
  return <>
    <div className="settings-scrim" aria-hidden="true" onPointerDown={event => { event.stopPropagation(); close(); }} />
    <div ref={panel} className="settings-menu" data-page={page} onKeyDown={navigate_menu} role="menu" aria-label={TITLES[page]}
      onPointerDown={event => event.stopPropagation()} onWheel={event => event.stopPropagation()}>
      {page === 'main' && <MainPage {...props} />}
      {page === 'advanced' && <AdvancedPage {...props} />}
      {page === 'auto_skip' && <AutoSkipPage on_back={back} on_undo={props.on_undo_skip} />}
      {page === 'troubleshoot' && <>
        <PageHeader title={TITLES.troubleshoot} on_back={() => on_page('advanced')} />
        <div className="settings-list">
          {props.on_retry && <MenuItem icon={RotateCw} label="Retry playback" on_click={() => { close(); props.on_retry?.(); }} />}
          <MenuItem submenu icon={Layers} label="Change source" value={props.source_label} on_click={props.on_sources} />
        </div>
      </>}
      {page === 'resize' && <>
        <PageHeader title={TITLES.resize} on_back={back} />
        <div className="settings-list">
          {RESIZE_MODES.map(mode => <button key={mode} type="button" role="menuitemradio" className="settings-option"
            aria-checked={mode === props.resize_mode} onClick={() => { props.on_resize(mode); close(); }}>
            {mode === props.resize_mode && <Check />}{capitalize(mode)}
          </button>)}
          {props.on_toggle_orientation && <MenuItem icon={RotateCw} label="Lock orientation" checked={props.orientation_locked}
            value={props.orientation_locked ? 'On' : 'Off'} on_click={props.on_toggle_orientation} />}
        </div>
      </>}
      {page === 'speed' && <SpeedPage speed={speed} on_speed={on_speed} on_back={back} on_close={close} />}
      {page === 'sleep' && <SleepPage mode={props.sleep_mode} on_select={props.on_sleep_mode} on_back={back} on_close={close} />}
      {page === 'audio_device' && <AudioDevicePage devices={props.audio_devices} selected={props.audio_device} on_select={props.on_audio_device} on_back={() => on_page('audio')} on_close={close} />}
      {page === 'sub_style' && <><SubtitleStylePage style={props.subtitle_style} on_update={props.on_subtitle_style} on_back={back} /><SubtitleTimingBar timing={subtitle_timing} /></>}
      {page === 'subtitles' && <TrackPage title={TITLES.subtitles} menu={subtitles} allow_off external={external_subtitles} on_back={close} on_close={close} />}
      {page === 'audio' && <TrackPage title={TITLES.audio} menu={audio} allow_off={false} on_back={back} on_close={close}>
        {props.audio_devices.length > 0 && <MenuItem submenu icon={Speaker} label={TITLES.audio_device} value={device} on_click={() => on_page('audio_device')} />}
      </TrackPage>}
    </div>
  </>;
}
