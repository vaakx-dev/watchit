import type { ReactNode } from 'react';
import { ChevronLeft, Layers, Lock, Pin, Users } from 'lucide-react';
import { episode_code } from '../../catalog/episodes';
import type { Title } from '../../catalog/types';
import { framed } from '../../title_bar/frame';
import { WindowControls } from '../../title_bar/window_controls';
import type { TopControl } from './layout_controls';
import { PlayerButton } from './player_button';

interface TopUtilityProps {
  controls: readonly TopControl[];
  sources_open: boolean;
  party_open: boolean;
  party_active: boolean;
  always_on_top?: boolean;
  on_toggle_sources: () => void;
  on_toggle_party: () => void;
  on_toggle_always_on_top?: () => void;
  on_lock_screen: () => void;
}

export function back_href(title: Title) {
  return `#/title/${title.series?.id ?? title.id}`;
}

export function TopUtilityPill(props: TopUtilityProps) {
  if (!props.controls.length) return null;
  return <div className="player-pill top-utility-pill">
    {props.controls.map(control => {
      switch (control) {
        case 'sources':
          return <PlayerButton key={control} label="Sources" pressed={props.sources_open} on_click={props.on_toggle_sources}><Layers /></PlayerButton>;
        case 'party':
          return <PlayerButton key={control} label="Watch Party" pressed={props.party_open || props.party_active} on_click={props.on_toggle_party}><Users /></PlayerButton>;
        case 'pin':
          return props.on_toggle_always_on_top
            ? <PlayerButton key={control} label={props.always_on_top ? 'Unpin from top' : 'Pin on top'} pressed={props.always_on_top} on_click={props.on_toggle_always_on_top}><Pin /></PlayerButton>
            : null;
        case 'lock':
          return <PlayerButton key={control} label="Lock screen" on_click={props.on_lock_screen}><Lock /></PlayerButton>;
      }
    })}
  </div>;
}

export function TopBar({ title, children }: { title: Title; children?: ReactNode }) {
  const series = title.series;
  return <div className="player-top">
    <a className="player-back" href={back_href(title)} aria-label={`Back to ${series?.title ?? title.title}`} title="Back (Esc)">
      <ChevronLeft />
    </a>
    <div className="player-heading">
      {series && <span className="player-series">{series.title}</span>}
      <h1 id="watch-title">{series ? `${episode_code(title)} · ${title.title}` : title.title}</h1>
    </div>
    {children && <div className="player-top-actions">{children}</div>}
  </div>;
}

export function EmbedBar({ title, children }: { title: Title; children?: ReactNode }) {
  return <div className="embed-bar" data-tauri-drag-region={framed ? 'deep' : undefined}>
    <TopBar title={title}>{children}</TopBar>
    {framed && <WindowControls />}
  </div>;
}
