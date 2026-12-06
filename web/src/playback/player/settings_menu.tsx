import { useEffect, useRef } from 'react';
import { AudioLines, Captions, Check, ChevronLeft, ChevronRight, Gauge, Globe, Layers, type LucideIcon } from 'lucide-react';
import { format_speed, format_subtitle_offset, PLAYBACK_SPEEDS } from '../engine/subtitle_offset';
import type { ExternalSubtitle } from '../subtitles/external';
import type { TrackMenu } from './use_tracks';

export type SettingsMenuPage = 'main' | 'audio' | 'subtitles' | 'speed';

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
  subtitles: TrackMenu;
  external_subtitles: ExternalSubtitleMenu;
  speed: number;
  subtitle_timing: SubtitleTimingControls;
  source_label: string;
  on_speed: (speed: number) => void;
  on_page: (page: SettingsMenuPage | null) => void;
  on_sources: () => void;
};

const TITLES: Record<SettingsMenuPage, string> = {
  main: 'Settings',
  audio: 'Audio track',
  subtitles: 'Subtitles',
  speed: 'Playback speed',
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

function MainPage({ audio, subtitles, external_subtitles, speed, subtitle_timing, source_label, on_page, on_sources }: Omit<Props, 'page' | 'on_speed'>) {
  const active_external = external_subtitles.items.find(item => item.id === external_subtitles.selected_id);
  const sub_label = active_external?.label ?? selected_label(subtitles, 'Off');
  const sub_active = active_external !== undefined || subtitles.selected !== null;
  const sub_value = sub_active && subtitle_timing.offset !== 0
    ? `${sub_label} · ${format_subtitle_offset(subtitle_timing.offset)}`
    : sub_label;

  return <div className="settings-list">
    <MainItem icon={Gauge} label="Playback speed" value={format_speed(speed)} on_click={() => on_page('speed')} />
    <MainItem icon={Captions} label="Subtitles" value={sub_value} on_click={() => on_page('subtitles')} />
    {audio.options.length > 1 && <MainItem icon={AudioLines} label="Audio track" value={selected_label(audio, '')} on_click={() => on_page('audio')} />}
    <MainItem icon={Layers} label="Source" value={source_label} on_click={on_sources} />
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
  return <div ref={panel} className="settings-menu" role="menu" aria-label={TITLES[page]} onPointerDown={event => event.stopPropagation()} onWheel={event => event.stopPropagation()}>
    {page === 'main' && <MainPage {...props} />}
    {page === 'speed' && <SpeedPage speed={speed} on_speed={on_speed} on_back={back} on_close={close} />}
    {page === 'subtitles' && <TrackPage title={TITLES.subtitles} menu={subtitles} allow_off external={external_subtitles} timing={subtitle_timing} on_back={back} on_close={close} />}
    {page === 'audio' && <TrackPage title={TITLES.audio} menu={audio} allow_off={false} on_back={back} on_close={close} />}
  </div>;
}
