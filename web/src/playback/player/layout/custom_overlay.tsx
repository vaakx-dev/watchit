import { useState, type CSSProperties, type PointerEvent, type ReactNode } from 'react';
import {
  Captions,
  ChevronLeft,
  GripHorizontal,
  GripVertical,
  Layers,
  ListVideo,
  Lock,
  Maximize,
  Minimize,
  Moon,
  Pause,
  PictureInPicture2,
  Pin,
  Play,
  RotateCcw,
  RotateCw,
  Settings,
  SkipForward,
  SlidersHorizontal,
  Square,
  Users,
} from 'lucide-react';
import { episode_code } from '../../../catalog/episodes';
import type { Title } from '../../../catalog/types';
import { IS_ANDROID_TAURI } from '../../../platform/platform';
import { use_long_press } from '../../../ui/use_long_press';
import { format_speed } from '../../engine/subtitle_offset';
import type { EngineState } from '../../engine/types';
import type { Panel } from '../../panels/panel';
import type { PlaybackSegment } from '../../segments/segments';
import { PlayerButton } from '../player_button';
import { SeekBar } from '../seek_bar';
import type { SettingsMenuPage } from '../settings_menu';
import { TimeDisplay } from '../time_display';
import { back_href } from '../top_bar';
import type { PipState } from '../use_pip';
import { Volume } from '../volume';
import { appearance_css_vars, has_override, resolve_group_appearance, resolve_item_appearance, resolve_timeline_appearance } from './appearance';
import './custom_overlay.css';
import { is_control_visible } from './operations';
import type { ControlGroup, ControlId, ControlItem, DockZone, PlayerLayout, TimelinePlacement } from './types';

type EditorTarget =
  | { kind: 'global' }
  | { kind: 'group'; group_id: string }
  | { kind: 'item'; group_id: string; item_id: ControlId }
  | { kind: 'timeline' };

interface CustomOverlayProps {
  layout: PlayerLayout;
  title: Title;
  state: EngineState;
  max_volume: number;
  duration: number | null;
  segments: PlaybackSegment[];
  subtitles_active: boolean;
  sleep_badge: string | null;
  speed: number;
  has_episodes: boolean;
  has_next: boolean;
  menu: SettingsMenuPage | null;
  panel: Panel | null;
  party_active: boolean;
  fullscreen: { active: boolean; toggle: () => void };
  pip: PipState;
  always_on_top?: boolean;
  captioned: boolean;
  editing: boolean;
  previewing: boolean;
  selected?: EditorTarget;
  dragging_id?: string | null;
  hover_zone?: DockZone | TimelinePlacement | null;
  hover_group_id?: string | null;
  top_bar_hover: Record<string, unknown>;
  bottom_bar_hover: Record<string, unknown>;
  on_menu: (menu: SettingsMenuPage | null) => void;
  on_panel: (panel: Panel | null) => void;
  on_toggle_play: () => void;
  on_seek: (seconds: number) => void;
  on_seek_by: (seconds: number) => void;
  on_stop: () => void;
  on_next: () => void;
  on_drag: (dragging: boolean) => void;
  on_volume: (volume: number) => void;
  on_mute: (muted: boolean) => void;
  on_lock_screen: () => void;
  on_toggle_always_on_top?: () => void;
  on_open_editor: () => void;
  on_select_target?: (target: EditorTarget) => void;
  on_drag_start?: (event: PointerEvent, payload: { kind: 'item'; group_id: string; item_id: ControlId } | { kind: 'group'; group_id: string } | { kind: 'timeline' }) => void;
  children?: ReactNode;
}

function item_available_in_playback(id: ControlId, props: CustomOverlayProps): boolean {
  if (id === 'episodes' && !props.has_episodes) return false;
  if (id === 'next' && !props.has_next) return false;
  if (id === 'pip' && !props.pip.supported) return false;
  if (id === 'pin' && !props.on_toggle_always_on_top) return false;
  if (id === 'fullscreen' && IS_ANDROID_TAURI) return false;
  if (id === 'sleep' && !props.sleep_badge) return false;
  return true;
}

function CustomOverlay(props: CustomOverlayProps) {
  const { layout, title, state, menu, panel, subtitles_active, fullscreen, editing, previewing } = props;
  const active_edit = editing && !previewing;
  const gear = use_long_press(() => props.on_menu('advanced'));
  const [drag_time, set_drag_time] = useState<number | null>(null);

  const global_vars = appearance_css_vars(layout.appearance.global);
  const series = title.series;
  const settings_hidden = !is_control_visible(layout, 'settings');

  function render_control(group: ControlGroup, item: ControlItem): ReactNode {
    if (!item.visible) return null;
    if (!active_edit && !item_available_in_playback(item.id, props)) return null;

    const item_has_override = has_override(layout.appearance.items[item.id]);
    const item_style = item_has_override ? appearance_css_vars(resolve_item_appearance(layout, group.id, item.id)) : {};
    const combined_style: CSSProperties = {
      ...item_style,
      ...(item.scale !== 1 ? { '--pl-item-scale': String(item.scale) } as CSSProperties : {}),
    };
    const is_selected = active_edit && props.selected?.kind === 'item' && props.selected.item_id === item.id;

    let node: ReactNode = null;
    switch (item.id) {
      case 'back':
        node = <a className="player-back" href={active_edit ? undefined : back_href(title)}
          onClick={event => { if (active_edit) event.preventDefault(); }}
          aria-label={`Back to ${series?.title ?? title.title}`} title="Back (Esc)">
          <ChevronLeft />
        </a>;
        break;
      case 'title':
        node = <div className="player-heading" data-bottom={group.zone.startsWith('bottom') || undefined}>
          {series && <span className="player-series">{series.title}</span>}
          <h1 id="watch-title">{series ? `${episode_code(title)} · ${title.title}` : title.title}</h1>
        </div>;
        break;
      case 'sources':
        node = <PlayerButton label="Sources" pressed={panel === 'sources'} on_click={() => { if (!active_edit) props.on_panel(panel === 'sources' ? null : 'sources'); }}><Layers /></PlayerButton>;
        break;
      case 'party':
        node = <PlayerButton label="Watch Party" pressed={panel === 'party' || props.party_active} on_click={() => { if (!active_edit) props.on_panel(panel === 'party' ? null : 'party'); }}><Users /></PlayerButton>;
        break;
      case 'pin':
        node = <PlayerButton label={props.always_on_top ? 'Unpin from top' : 'Pin on top'} pressed={Boolean(props.always_on_top)} on_click={() => { if (!active_edit) props.on_toggle_always_on_top?.(); }}><Pin /></PlayerButton>;
        break;
      case 'lock':
        node = <PlayerButton label="Lock screen" on_click={() => { if (!active_edit) props.on_lock_screen(); }}><Lock /></PlayerButton>;
        break;
      case 'play':
        node = <PlayerButton label={state.paused ? 'Play' : 'Pause'} shortcut="k" on_click={() => { if (!active_edit) props.on_toggle_play(); }}>
          {state.paused ? <Play fill="currentColor" /> : <Pause fill="currentColor" />}
        </PlayerButton>;
        break;
      case 'skip_back':
        node = <PlayerButton label="Back 10s" shortcut="j" on_click={() => { if (!active_edit) props.on_seek_by(-10); }}><RotateCcw /></PlayerButton>;
        break;
      case 'skip_forward':
        node = <PlayerButton label="Forward 10s" shortcut="l" on_click={() => { if (!active_edit) props.on_seek_by(10); }}><RotateCw /></PlayerButton>;
        break;
      case 'next':
        node = <PlayerButton label="Next episode" shortcut="Shift+N" disabled={!active_edit && !props.has_next} on_click={() => { if (!active_edit) props.on_next(); }}><SkipForward /></PlayerButton>;
        break;
      case 'stop':
        node = <PlayerButton label="Stop" on_click={() => { if (!active_edit) props.on_stop(); }}><Square fill="currentColor" /></PlayerButton>;
        break;
      case 'volume':
        node = <Volume volume={state.volume} max={props.max_volume} muted={state.muted} expanded={item.expanded}
          on_volume={vol => { if (!active_edit) props.on_volume(vol); }}
          on_mute={muted => { if (!active_edit) props.on_mute(muted); }} />;
        break;
      case 'time':
        node = <TimeDisplay time={drag_time ?? state.time} duration={props.duration} time_format={item.time_format} interactive={!active_edit} />;
        break;
      case 'sleep':
        node = <button type="button" className="sleep-badge" onClick={() => { if (!active_edit) props.on_menu('sleep'); }} title="Sleep timer">
          <Moon aria-hidden="true" />
          <span>{props.sleep_badge ?? 'Sleep'}</span>
        </button>;
        break;
      case 'subtitles':
        node = <PlayerButton label="Subtitles" shortcut="s" pressed={subtitles_active} expanded={menu === 'subtitles'} on_click={() => { if (!active_edit) props.on_menu('subtitles'); }}><Captions /></PlayerButton>;
        break;
      case 'episodes':
        node = <PlayerButton label="Episodes" pressed={panel === 'episodes'} on_click={() => { if (!active_edit) props.on_panel(panel === 'episodes' ? null : 'episodes'); }}><ListVideo /></PlayerButton>;
        break;
      case 'speed':
        node = <PlayerButton label="Playback speed" expanded={menu === 'speed'} on_click={() => { if (!active_edit) props.on_menu('speed'); }}>
          <span className="player-speed-text">{format_speed(props.speed)}</span>
        </PlayerButton>;
        break;
      case 'pip':
        node = <PlayerButton label={props.pip.active ? 'Exit mini player' : 'Mini player'} shortcut="p" pressed={props.pip.active} on_click={() => { if (!active_edit) props.pip.toggle(); }}><PictureInPicture2 /></PlayerButton>;
        break;
      case 'settings':
        node = <PlayerButton label="Settings" aria-haspopup="menu" aria-keyshortcuts="Shift+F10" {...(active_edit ? {} : gear)} expanded={menu !== null && menu !== 'subtitles'}
          on_click={() => { if (!active_edit) props.on_menu(menu ? null : 'main'); }}><Settings /></PlayerButton>;
        break;
      case 'fullscreen':
        node = <PlayerButton label={fullscreen.active ? 'Exit full screen' : 'Full screen'} shortcut="f" on_click={() => { if (!active_edit) fullscreen.toggle(); }}>
          {fullscreen.active ? <Minimize /> : <Maximize />}
        </PlayerButton>;
        break;
    }

    if (!node) return null;

    if (!active_edit && !item_has_override && item.scale === 1) {
      return <span key={item.id} className="pl-item" data-control-id={item.id}>{node}</span>;
    }

    return <span
      key={item.id}
      className="pl-item"
      style={combined_style}
      data-control-id={item.id}
      data-item-override={item_has_override || undefined}
      data-selected={is_selected || undefined}
      data-dragging={props.dragging_id === `item:${item.id}` || undefined}
      onClick={active_edit ? event => {
        event.stopPropagation();
        props.on_select_target?.({ kind: 'item', group_id: group.id, item_id: item.id });
      } : undefined}
      onPointerDown={active_edit ? event => {
        event.stopPropagation();
        props.on_select_target?.({ kind: 'item', group_id: group.id, item_id: item.id });
        props.on_drag_start?.(event, { kind: 'item', group_id: group.id, item_id: item.id });
      } : undefined}
    >{node}</span>;
  }

  function render_group(group: ControlGroup): ReactNode {
    const rendered_items = group.items.map(item => render_control(group, item)).filter(Boolean);
    if (rendered_items.length === 0) return null;

    const group_has_override = has_override(layout.appearance.groups[group.id]);
    const group_style = appearance_css_vars(resolve_group_appearance(layout, group.id));
    const is_selected = active_edit && props.selected?.kind === 'group' && props.selected.group_id === group.id;
    const is_hover_merge = active_edit && props.hover_group_id === group.id;
    const is_top_utils = group.zone === 'top-right' && group.pill;
    const is_play_only = group.items.filter(item => item.visible).length === 1 && group.items.some(item => item.visible && item.id === 'play');
    const is_rail_group = !group.free && (group.zone === 'left-rail' || group.zone === 'right-rail');
    const style: CSSProperties = {
      ...group_style,
      ...(group.scale !== 1 ? { '--pl-group-scale': String(group.scale) } as CSSProperties : {}),
      ...(group.free ? { left: `${group.free.x * 100}%`, top: `${group.free.y * 100}%` } : {}),
    };

    const class_names = [
      'pl-group',
      group.pill ? 'player-pill' : 'pl-plain-group',
      'control-group',
      is_top_utils ? 'top-utility-pill' : '',
      is_play_only && group.pill ? 'play-pill' : '',
      group.free ? 'pl-free-node' : '',
    ].filter(Boolean).join(' ');

    return <div
      key={group.id}
      className={class_names}
      style={style}
      data-group-id={group.id}
      data-group-override={group_has_override || undefined}
      data-zone={group.zone}
      data-free={group.free ? 'true' : undefined}
      data-selected={is_selected || undefined}
      data-merge-target={is_hover_merge || undefined}
      data-dragging={props.dragging_id === `group:${group.id}` || undefined}
      onClick={active_edit ? event => {
        event.stopPropagation();
        props.on_select_target?.({ kind: 'group', group_id: group.id });
      } : undefined}
      onPointerDown={active_edit ? event => {
        if ((event.target as HTMLElement).closest('.pl-item, .pl-group-handle')) return;
        event.stopPropagation();
        props.on_select_target?.({ kind: 'group', group_id: group.id });
        props.on_drag_start?.(event, { kind: 'group', group_id: group.id });
      } : undefined}
    >
      {active_edit && (
        <span
          className="pl-group-handle"
          role="button"
          tabIndex={-1}
          aria-label={`Drag ${group.label} group`}
          title={`Drag ${group.label} group`}
          onClick={event => {
            event.stopPropagation();
            props.on_select_target?.({ kind: 'group', group_id: group.id });
          }}
          onPointerDown={event => {
            event.stopPropagation();
            props.on_select_target?.({ kind: 'group', group_id: group.id });
            props.on_drag_start?.(event, { kind: 'group', group_id: group.id });
          }}
        >
          {is_rail_group ? <GripHorizontal aria-hidden="true" /> : <GripVertical aria-hidden="true" />}
        </span>
      )}
      {rendered_items}
    </div>;
  }

  function groups_in(zone: DockZone): ControlGroup[] {
    return layout.groups.filter(group => !group.free && group.zone === zone);
  }

  const free_groups = layout.groups.filter(group => Boolean(group.free));
  const floating_dock_groups = groups_in('floating-dock');
  const has_floating_dock = floating_dock_groups.length > 0;

  function render_timeline(orientation: 'horizontal' | 'vertical', rail_side?: 'left' | 'right') {
    if (!layout.timeline.visible) return null;
    const is_selected = active_edit && props.selected?.kind === 'timeline';
    const is_free = layout.timeline.placement === 'free';
    const timeline_has_override = has_override(layout.appearance.timeline);
    const timeline_vars = timeline_has_override
      ? appearance_css_vars(resolve_timeline_appearance(layout))
      : {};
    const style: CSSProperties = {
      ...timeline_vars,
      ...(layout.timeline.scale !== 1 ? { '--pl-timeline-scale': String(layout.timeline.scale) } as CSSProperties : {}),
      ...(is_free && layout.timeline.free ? { left: `${layout.timeline.free.x * 100}%`, top: `${layout.timeline.free.y * 100}%` } : {}),
    };

    return <div
      className={`pl-timeline${is_free ? ' pl-free-node pl-free-timeline' : ''}`}
      style={style}
      data-placement={layout.timeline.placement}
      data-orientation={orientation}
      data-timeline-override={timeline_has_override || undefined}
      data-selected={is_selected || undefined}
      data-dragging={props.dragging_id === 'timeline' || undefined}
      onClick={active_edit ? event => {
        event.stopPropagation();
        props.on_select_target?.({ kind: 'timeline' });
      } : undefined}
      onPointerDown={active_edit ? event => {
        event.stopPropagation();
        props.on_select_target?.({ kind: 'timeline' });
        props.on_drag_start?.(event, { kind: 'timeline' });
      } : undefined}
    >
      <SeekBar
        time={state.time}
        duration={props.duration}
        buffered={state.buffered}
        segments={props.segments}
        orientation={orientation}
        rail_side={rail_side}
        time_format={layout.timeline.time_format}
        interactive={!active_edit}
        on_seek={props.on_seek}
        on_drag={props.on_drag}
        on_drag_time={set_drag_time}
      />
    </div>;
  }

  const top_left = groups_in('top-left');
  const top_center = groups_in('top-center');
  const top_right = groups_in('top-right');
  const left_rail = groups_in('left-rail');
  const right_rail = groups_in('right-rail');
  const bottom_left = groups_in('bottom-left');
  const bottom_center = groups_in('bottom-center');
  const bottom_right = groups_in('bottom-right');

  const has_bottom_groups = bottom_left.length > 0 || bottom_center.length > 0 || bottom_right.length > 0;
  const dock_hosts_timeline = has_floating_dock
    && !has_bottom_groups
    && (layout.timeline.placement === 'bottom-full' || layout.timeline.placement === 'bottom-inline');
  const show_floating_dock = has_floating_dock || active_edit;
  const show_bottom_bar = has_bottom_groups
    || active_edit
    || (!dock_hosts_timeline && (layout.timeline.placement === 'bottom-full' || layout.timeline.placement === 'bottom-inline'));
  const dock_coexists_with_bottom = show_floating_dock && show_bottom_bar;
  const free_orientation = layout.timeline.free_orientation ?? 'horizontal';
  const free_rail_side = free_orientation === 'vertical'
    ? ((layout.timeline.free?.x ?? 0.5) > 0.5 ? 'right' : 'left')
    : undefined;

  return <div
    className="pl-root"
    style={global_vars as CSSProperties}
    data-preset={layout.preset}
    data-surface={layout.appearance.global.surface}
    data-editing={active_edit || undefined}
    data-timeline={layout.timeline.placement}
  >
    <div className="player-gradient top" />
    <div className="player-gradient bottom" />

    {layout.timeline.placement === 'top-full' && (
      <div className="pl-top-timeline" {...props.top_bar_hover}>
        {render_timeline('horizontal')}
      </div>
    )}

    <div className="player-top-bar" data-tauri-drag-region={props.captioned && !active_edit ? 'deep' : undefined} {...props.top_bar_hover}>
      <div className="player-top pl-top-grid">
        <div className="pl-zone pl-zone-top-left" data-drop-zone="top-left" data-drop-active={props.hover_zone === 'top-left' || undefined}>
          {top_left.map(render_group)}
        </div>
        {(top_center.length > 0 || active_edit) && (
          <div className="pl-zone pl-zone-top-center" data-drop-zone="top-center" data-drop-active={props.hover_zone === 'top-center' || undefined}>
            {top_center.map(render_group)}
          </div>
        )}
        <div className="player-top-actions pl-zone pl-zone-top-right" data-drop-zone="top-right" data-drop-active={props.hover_zone === 'top-right' || undefined}>
          {top_right.map(render_group)}
          {!editing && settings_hidden && (
            <button
              type="button"
              className="layout-recovery-trigger"
              aria-label="Open player settings or layout editor"
              title="Settings hidden — click to customize player"
              onClick={props.on_open_editor}
            >
              <SlidersHorizontal />
            </button>
          )}
        </div>
      </div>
    </div>

    {(left_rail.length > 0 || layout.timeline.placement === 'left-vertical' || active_edit) && (
      <div className="pl-rail pl-rail-left" data-drop-zone="left-rail" data-drop-active={props.hover_zone === 'left-rail' || props.hover_zone === 'left-vertical' || undefined} {...props.bottom_bar_hover}>
        {layout.timeline.placement === 'left-vertical' && render_timeline('vertical', 'left')}
        {left_rail.map(render_group)}
      </div>
    )}

    {(right_rail.length > 0 || layout.timeline.placement === 'right-vertical' || active_edit) && (
      <div className="pl-rail pl-rail-right" data-drop-zone="right-rail" data-drop-active={props.hover_zone === 'right-rail' || props.hover_zone === 'right-vertical' || undefined} {...props.bottom_bar_hover}>
        {layout.timeline.placement === 'right-vertical' && render_timeline('vertical', 'right')}
        {right_rail.map(render_group)}
      </div>
    )}

    {show_floating_dock && (
      <div
        className="pl-floating-dock"
        style={has_floating_dock && layout.floating_dock_width ? { width: `min(${layout.floating_dock_width}px, calc(100% - 32px))` } : undefined}
        data-drop-zone="floating-dock"
        data-drop-active={props.hover_zone === 'floating-dock' || undefined}
        data-coexist={dock_coexists_with_bottom || undefined}
        data-empty={!has_floating_dock || undefined}
        {...props.bottom_bar_hover}
      >
        {dock_hosts_timeline && layout.timeline.placement === 'bottom-full' && render_timeline('horizontal')}
        {has_floating_dock ? (
          <div className="pl-floating-dock-row">
            {floating_dock_groups.map(render_group)}
            {dock_hosts_timeline && layout.timeline.placement === 'bottom-inline' && (
              <div className="pl-floating-dock-inline-timeline">
                {render_timeline('horizontal')}
              </div>
            )}
          </div>
        ) : (
          <div className="pl-floating-dock-empty">Floating dock</div>
        )}
      </div>
    )}

    {show_bottom_bar && (
      <div className="player-bottom" {...props.bottom_bar_hover}>
        <div className="control-bar" data-menu={menu ?? undefined}>
          {!dock_hosts_timeline && layout.timeline.placement === 'bottom-full' && render_timeline('horizontal')}
          <div className="control-row pl-bottom-row" data-inline-timeline={(!dock_hosts_timeline && layout.timeline.placement === 'bottom-inline') || undefined}>
            <div className="pl-zone pl-zone-bottom-left" data-drop-zone="bottom-left" data-drop-active={props.hover_zone === 'bottom-left' || undefined}>
              {bottom_left.map(render_group)}
            </div>
            {(bottom_center.length > 0 || (!dock_hosts_timeline && layout.timeline.placement === 'bottom-inline') || active_edit) && (
              <div className="pl-zone pl-zone-bottom-center" data-drop-zone="bottom-center" data-drop-active={props.hover_zone === 'bottom-center' || props.hover_zone === 'bottom-inline' || undefined}>
                {!dock_hosts_timeline && layout.timeline.placement === 'bottom-inline' && render_timeline('horizontal')}
                {bottom_center.map(render_group)}
              </div>
            )}
            <div className="pl-zone pl-zone-bottom-right" data-drop-zone="bottom-right" data-drop-active={props.hover_zone === 'bottom-right' || undefined}>
              {bottom_right.map(render_group)}
            </div>
          </div>
        </div>
      </div>
    )}

    {layout.timeline.placement === 'free' && render_timeline(free_orientation, free_rail_side)}
    {free_groups.map(render_group)}
    {props.children}
  </div>;
}

export { CustomOverlay, type CustomOverlayProps, type EditorTarget };
