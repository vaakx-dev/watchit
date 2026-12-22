import { useState } from 'react';
import {
  ArrowLeft,
  ArrowRight,
  Eye,
  EyeOff,
  Layers,
  Palette,
  SplitSquareHorizontal,
  X,
} from 'lucide-react';
import {
  APPEARANCE_LIMITS,
  appearances_equal,
  apply_surface_preset,
  DEFAULT_APPEARANCE,
  has_override,
  resolve_group_appearance,
  resolve_item_appearance,
  resolve_timeline_appearance,
} from './appearance';
import type { EditorTarget } from './custom_overlay';
import type { RangeGestureProps } from './editor_history';
import {
  clear_group_free_position,
  DEFAULT_FLOATING_DOCK_WIDTH,
  find_control,
  MAX_FLOATING_DOCK_WIDTH,
  MAX_SCALE,
  merge_groups,
  MIN_FLOATING_DOCK_WIDTH,
  MIN_SCALE,
  move_control_to_group,
  reorder_control,
  reset_group_appearance,
  reset_item_appearance,
  reset_timeline_appearance,
  set_control_expanded,
  set_control_scale,
  set_control_visible,
  set_floating_dock_width,
  set_global_appearance,
  set_group_appearance,
  set_group_free_position,
  set_group_pill,
  set_group_scale,
  set_group_zone,
  set_item_appearance,
  set_timeline_appearance,
  set_timeline_free_orientation,
  set_timeline_placement,
  set_timeline_scale,
  set_timeline_time_format,
  set_timeline_visible,
  split_control_into_group,
} from './operations';
import { build_preset_layout, CONTROL_LABELS } from './presets';
import type {
  AppearanceOverride,
  AppearanceStyle,
  ControlGroup,
  ControlItem,
  DeviceKind,
  DockZone,
  PlayerLayout,
  SurfaceKind,
  TimeFormat,
  TimelinePlacement,
} from './types';

type InspectorTab = 'layout' | 'appearance';
type AppearanceScope = 'global' | 'timeline' | 'group' | 'item';

interface SelectedItemInfo {
  group: ControlGroup;
  item: ControlItem;
  index: number;
}

interface LayoutInspectorProps {
  device: DeviceKind;
  layout: PlayerLayout;
  selected: EditorTarget;
  on_select: (target: EditorTarget) => void;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  apply_continuous_edit: (key: string, transform: (current: PlayerLayout) => PlayerLayout) => void;
  end_continuous_edit: () => void;
  range_gesture_props: (key: string) => RangeGestureProps;
  on_close: () => void;
}

const DOCK_ZONES: readonly { value: DockZone; label: string }[] = [
  { value: 'top-left', label: 'Top left' },
  { value: 'top-center', label: 'Top center' },
  { value: 'top-right', label: 'Top right' },
  { value: 'left-rail', label: 'Left rail' },
  { value: 'right-rail', label: 'Right rail' },
  { value: 'bottom-left', label: 'Bottom left' },
  { value: 'bottom-center', label: 'Bottom center' },
  { value: 'bottom-right', label: 'Bottom right' },
  { value: 'floating-dock', label: 'Floating dock' },
];

const TIMELINE_PLACEMENTS: readonly { value: TimelinePlacement; label: string }[] = [
  { value: 'bottom-full', label: 'Bottom' },
  { value: 'bottom-inline', label: 'Inline' },
  { value: 'top-full', label: 'Top' },
  { value: 'left-vertical', label: 'Left rail' },
  { value: 'right-vertical', label: 'Right rail' },
  { value: 'free', label: 'Free' },
];

const TIME_FORMAT_OPTIONS: readonly { value: TimeFormat; label: string }[] = [
  { value: 'elapsed_total', label: 'Standard' },
  { value: 'remaining', label: 'Remaining' },
  { value: 'split', label: 'Split' },
];

const SURFACES: readonly { value: SurfaceKind; label: string }[] = [
  { value: 'clear', label: 'Clear' },
  { value: 'translucent', label: 'Translucent' },
  { value: 'frosted', label: 'Frosted' },
  { value: 'opaque', label: 'Opaque' },
];

const ACCENT_SWATCHES = ['#f2f2f2', '#1faaff', '#ff0033', '#e50914', '#ff8800', '#22c55e', '#a855f7'];

function DockWidthSection({
  width,
  range_gesture_props,
  apply_continuous_edit,
}: {
  width: number;
  range_gesture_props: (key: string) => RangeGestureProps;
  apply_continuous_edit: (key: string, transform: (current: PlayerLayout) => PlayerLayout) => void;
}) {
  return <div className="le-section">
    <div className="le-row-between">
      <span className="le-label">Dock width</span>
      <span className="le-val">{width}px</span>
    </div>
    <input
      type="range"
      className="le-range"
      min={MIN_FLOATING_DOCK_WIDTH}
      max={MAX_FLOATING_DOCK_WIDTH}
      step={16}
      value={width}
      {...range_gesture_props('dock:width')}
      onChange={event => apply_continuous_edit(
        'dock:width',
        prev => set_floating_dock_width(prev, Number(event.target.value)),
      )}
    />
  </div>;
}

function ScopeChips({
  layout,
  active_scope,
  selected_group,
  selected_item_info,
  show_override_dots,
  on_select,
}: {
  layout: PlayerLayout;
  active_scope: AppearanceScope;
  selected_group: ControlGroup | null;
  selected_item_info: SelectedItemInfo | null;
  show_override_dots: boolean;
  on_select: (target: EditorTarget) => void;
}) {
  return <div className="le-chip-row">
    <button type="button" className="le-chip" data-active={active_scope === 'global' || undefined}
      onClick={() => on_select({ kind: 'global' })}>Global</button>
    <button type="button" className="le-chip" data-active={active_scope === 'timeline' || undefined}
      onClick={() => on_select({ kind: 'timeline' })}>
      Timeline
      {show_override_dots && has_override(layout.appearance.timeline) && <span className="le-override-dot" />}
    </button>
    {selected_group && (
      <button type="button" className="le-chip" data-active={active_scope === 'group' || undefined}
        onClick={() => on_select({ kind: 'group', group_id: selected_group.id })}>
        {selected_group.label}
        {show_override_dots && has_override(layout.appearance.groups[selected_group.id]) && <span className="le-override-dot" />}
      </button>
    )}
    {selected_item_info && (
      <button type="button" className="le-chip" data-active={active_scope === 'item' || undefined}
        onClick={() => on_select({ kind: 'item', group_id: selected_item_info.group.id, item_id: selected_item_info.item.id })}>
        {CONTROL_LABELS[selected_item_info.item.id]}
        {show_override_dots && has_override(layout.appearance.items[selected_item_info.item.id]) && <span className="le-override-dot" />}
      </button>
    )}
  </div>;
}

function ItemLayoutSection({
  layout,
  selected_item_info,
  apply_edit,
  apply_continuous_edit,
  range_gesture_props,
  on_select,
}: {
  layout: PlayerLayout;
  selected_item_info: SelectedItemInfo;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  apply_continuous_edit: (key: string, transform: (current: PlayerLayout) => PlayerLayout) => void;
  range_gesture_props: (key: string) => RangeGestureProps;
  on_select: (target: EditorTarget) => void;
}) {
  const { item, group } = selected_item_info;
  return <>
    <div className="le-section">
      <span className="le-label">Order & Grouping</span>
      <div className="le-chip-row">
        <button type="button" className="le-chip" aria-label="Move control earlier"
          onClick={() => apply_edit(prev => reorder_control(prev, item.id, -1))}><ArrowLeft /> Earlier</button>
        <button type="button" className="le-chip" aria-label="Move control later"
          onClick={() => apply_edit(prev => reorder_control(prev, item.id, 1))}>Later <ArrowRight /></button>
        {group.items.length > 1 && (
          <button type="button" className="le-chip" onClick={() => apply_edit(prev => split_control_into_group(prev, item.id))}>
            <SplitSquareHorizontal /> Split
          </button>
        )}
      </div>
    </div>

    <div className="le-section">
      <span className="le-label">Move to group</span>
      <select className="le-select" value={group.id}
        onChange={event => {
          const target_id = event.target.value;
          apply_edit(prev => move_control_to_group(prev, item.id, target_id));
          on_select({ kind: 'item', group_id: target_id, item_id: item.id });
        }}>
        {layout.groups.map(entry => <option key={entry.id} value={entry.id}>{entry.label}</option>)}
      </select>
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Item scale</span>
        <span className="le-val">{item.scale.toFixed(2)}x</span>
      </div>
      <input type="range" className="le-range" min={MIN_SCALE} max={MAX_SCALE} step={0.05} value={item.scale}
        {...range_gesture_props(`item:scale:${item.id}`)}
        onChange={event => apply_continuous_edit(
          `item:scale:${item.id}`,
          prev => set_control_scale(prev, item.id, Number(event.target.value)),
        )} />
    </div>

    {item.id === 'volume' && (
      <div className="le-section">
        <button type="button" className="le-chip" data-active={item.expanded || undefined}
          onClick={() => apply_edit(prev => set_control_expanded(prev, 'volume', !item.expanded))}>
          {item.expanded ? 'Slider always expanded' : 'Expand slider on hover'}
        </button>
      </div>
    )}

    <div className="le-section">
      <button type="button" className="le-btn danger" onClick={() => {
        const has_other_visible = group.items.some(entry => entry.id !== item.id && entry.visible);
        apply_edit(prev => set_control_visible(prev, item.id, false));
        on_select(has_other_visible ? { kind: 'group', group_id: group.id } : { kind: 'global' });
      }}>
        <EyeOff />
        <span>Hide {CONTROL_LABELS[item.id]}</span>
      </button>
    </div>
  </>;
}

function GroupLayoutSection({
  layout,
  selected_group,
  has_floating_dock,
  dock_width,
  apply_edit,
  apply_continuous_edit,
  range_gesture_props,
  on_select,
}: {
  layout: PlayerLayout;
  selected_group: ControlGroup;
  has_floating_dock: boolean;
  dock_width: number;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  apply_continuous_edit: (key: string, transform: (current: PlayerLayout) => PlayerLayout) => void;
  range_gesture_props: (key: string) => RangeGestureProps;
  on_select: (target: EditorTarget) => void;
}) {
  return <>
    <div className="le-section">
      <span className="le-label">Dock zone</span>
      <div className="le-chip-grid">
        {DOCK_ZONES.map(zone => (
          <button key={zone.value} type="button" className="le-chip"
            data-active={!selected_group.free && selected_group.zone === zone.value || undefined}
            onClick={() => apply_edit(prev => set_group_zone(prev, selected_group.id, zone.value))}>
            {zone.label}
          </button>
        ))}
        <button type="button" className="le-chip" data-active={Boolean(selected_group.free) || undefined}
          onClick={() => apply_edit(prev => selected_group.free
            ? clear_group_free_position(prev, selected_group.id)
            : set_group_free_position(prev, selected_group.id, { x: 0.5, y: 0.78 }))}>
          Free place
        </button>
      </div>
    </div>

    <div className="le-section">
      <span className="le-label">Container</span>
      <div className="le-chip-row">
        <button type="button" className="le-chip" data-active={selected_group.pill || undefined}
          onClick={() => apply_edit(prev => set_group_pill(prev, selected_group.id, !selected_group.pill))}>
          {selected_group.pill ? 'Pill container' : 'Plain container'}
        </button>
      </div>
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Group scale</span>
        <span className="le-val">{selected_group.scale.toFixed(2)}x</span>
      </div>
      <input type="range" className="le-range" min={MIN_SCALE} max={MAX_SCALE} step={0.05} value={selected_group.scale}
        {...range_gesture_props(`group:scale:${selected_group.id}`)}
        onChange={event => apply_continuous_edit(
          `group:scale:${selected_group.id}`,
          prev => set_group_scale(prev, selected_group.id, Number(event.target.value)),
        )} />
    </div>

    {has_floating_dock && selected_group.zone === 'floating-dock' && (
      <DockWidthSection width={dock_width} range_gesture_props={range_gesture_props} apply_continuous_edit={apply_continuous_edit} />
    )}

    {layout.groups.length > 1 && (
      <div className="le-section">
        <span className="le-label">Merge into group</span>
        <select className="le-select" value="" onChange={event => {
          const target_id = event.target.value;
          if (!target_id) return;
          apply_edit(prev => merge_groups(prev, selected_group.id, target_id));
          on_select({ kind: 'group', group_id: target_id });
        }}>
          <option value="">Choose group…</option>
          {layout.groups.filter(group => group.id !== selected_group.id).map(group => (
            <option key={group.id} value={group.id}>{group.label}</option>
          ))}
        </select>
      </div>
    )}
  </>;
}

function TimelineLayoutSection({
  layout,
  has_floating_dock,
  dock_width,
  apply_edit,
  apply_continuous_edit,
  range_gesture_props,
}: {
  layout: PlayerLayout;
  has_floating_dock: boolean;
  dock_width: number;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  apply_continuous_edit: (key: string, transform: (current: PlayerLayout) => PlayerLayout) => void;
  range_gesture_props: (key: string) => RangeGestureProps;
}) {
  return <>
    <div className="le-section">
      <span className="le-label">Timeline placement</span>
      <div className="le-chip-grid">
        {TIMELINE_PLACEMENTS.map(item => (
          <button key={item.value} type="button" className="le-chip"
            data-active={layout.timeline.placement === item.value || undefined}
            onClick={() => apply_edit(prev => set_timeline_placement(prev, item.value))}>
            {item.label}
          </button>
        ))}
      </div>
    </div>

    {layout.timeline.placement === 'free' && (
      <div className="le-section">
        <span className="le-label">Free orientation</span>
        <div className="le-chip-row">
          <button type="button" className="le-chip"
            data-active={(layout.timeline.free_orientation ?? 'horizontal') === 'horizontal' || undefined}
            onClick={() => apply_edit(prev => set_timeline_free_orientation(prev, 'horizontal'))}>Horizontal</button>
          <button type="button" className="le-chip"
            data-active={layout.timeline.free_orientation === 'vertical' || undefined}
            onClick={() => apply_edit(prev => set_timeline_free_orientation(prev, 'vertical'))}>Vertical</button>
        </div>
      </div>
    )}

    <div className="le-section">
      <span className="le-label">Time labels</span>
      <div className="le-chip-row">
        {TIME_FORMAT_OPTIONS.map(opt => (
          <button key={opt.value} type="button" className="le-chip"
            data-active={layout.timeline.time_format === opt.value || undefined}
            onClick={() => apply_edit(prev => set_timeline_time_format(prev, opt.value))}>{opt.label}</button>
        ))}
      </div>
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Timeline scale</span>
        <span className="le-val">{layout.timeline.scale.toFixed(2)}x</span>
      </div>
      <input type="range" className="le-range" min={MIN_SCALE} max={MAX_SCALE} step={0.05} value={layout.timeline.scale}
        {...range_gesture_props('timeline:scale')}
        onChange={event => apply_continuous_edit(
          'timeline:scale',
          prev => set_timeline_scale(prev, Number(event.target.value)),
        )} />
    </div>

    {has_floating_dock && (
      <DockWidthSection width={dock_width} range_gesture_props={range_gesture_props} apply_continuous_edit={apply_continuous_edit} />
    )}

    <div className="le-section">
      <button type="button" className="le-btn" onClick={() => apply_edit(prev => set_timeline_visible(prev, !prev.timeline.visible))}>
        {layout.timeline.visible ? <EyeOff /> : <Eye />}
        <span>{layout.timeline.visible ? 'Hide timeline' : 'Show timeline'}</span>
      </button>
    </div>
  </>;
}

function AppearanceSection({
  device,
  layout,
  appearance_scope,
  selected_group,
  selected_item_info,
  apply_edit,
  apply_continuous_edit,
  end_continuous_edit,
  range_gesture_props,
  on_select,
}: {
  device: DeviceKind;
  layout: PlayerLayout;
  appearance_scope: AppearanceScope;
  selected_group: ControlGroup | null;
  selected_item_info: SelectedItemInfo | null;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  apply_continuous_edit: (key: string, transform: (current: PlayerLayout) => PlayerLayout) => void;
  end_continuous_edit: () => void;
  range_gesture_props: (key: string) => RangeGestureProps;
  on_select: (target: EditorTarget) => void;
}) {
  const preset_global_appearance = build_preset_layout(layout.preset, device).appearance.global;

  const effective_appearance: AppearanceStyle =
    appearance_scope === 'item' && selected_item_info
      ? resolve_item_appearance(layout, selected_item_info.group.id, selected_item_info.item.id)
      : appearance_scope === 'group' && selected_group
        ? resolve_group_appearance(layout, selected_group.id)
        : appearance_scope === 'timeline'
          ? resolve_timeline_appearance(layout)
          : layout.appearance.global;

  const scope_has_override =
    appearance_scope === 'item' && selected_item_info
      ? has_override(layout.appearance.items[selected_item_info.item.id])
      : appearance_scope === 'group' && selected_group
        ? has_override(layout.appearance.groups[selected_group.id])
        : appearance_scope === 'timeline'
          ? has_override(layout.appearance.timeline)
          : !appearances_equal(layout.appearance.global, preset_global_appearance);

  function patch_appearance(patch: AppearanceOverride, continuous_key?: string) {
    const transform = (prev: PlayerLayout): PlayerLayout => {
      if (appearance_scope === 'item' && selected_item_info) {
        return set_item_appearance(prev, selected_item_info.item.id, patch);
      }
      if (appearance_scope === 'group' && selected_group) {
        return set_group_appearance(prev, selected_group.id, patch);
      }
      if (appearance_scope === 'timeline') {
        return set_timeline_appearance(prev, patch);
      }
      return set_global_appearance(prev, patch);
    };
    if (continuous_key) {
      apply_continuous_edit(`appearance:${appearance_scope}:${continuous_key}`, transform);
    } else {
      apply_edit(transform);
    }
  }

  function reset_scope_appearance() {
    if (appearance_scope === 'item' && selected_item_info) {
      apply_edit(prev => reset_item_appearance(prev, selected_item_info.item.id));
    } else if (appearance_scope === 'group' && selected_group) {
      apply_edit(prev => reset_group_appearance(prev, selected_group.id));
    } else if (appearance_scope === 'timeline') {
      apply_edit(reset_timeline_appearance);
    } else {
      apply_edit(prev => set_global_appearance(prev, preset_global_appearance));
    }
  }

  return <>
    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Target scope</span>
        {scope_has_override && (
          <button type="button" className="le-link-btn" onClick={reset_scope_appearance}>
            {appearance_scope === 'global' ? 'Reset to preset' : 'Reset to inherited'}
          </button>
        )}
      </div>
      <ScopeChips
        layout={layout}
        active_scope={appearance_scope}
        selected_group={selected_group}
        selected_item_info={selected_item_info}
        show_override_dots={true}
        on_select={on_select}
      />
    </div>

    <div className="le-section">
      <span className="le-label">Surface</span>
      <div className="le-chip-grid">
        {SURFACES.map(surface => (
          <button key={surface.value} type="button" className="le-chip"
            data-active={effective_appearance.surface === surface.value || undefined}
            onClick={() => patch_appearance(apply_surface_preset(surface.value))}>{surface.label}</button>
        ))}
      </div>
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Corners</span>
        <div className="le-chip-row">
          <span className="le-val">{effective_appearance.radius >= APPEARANCE_LIMITS.radius.pill ? 'Pill' : `${effective_appearance.radius}px`}</span>
          <button type="button" className="le-chip small" data-active={effective_appearance.radius >= APPEARANCE_LIMITS.radius.pill || undefined}
            onClick={() => patch_appearance({
              radius: effective_appearance.radius >= APPEARANCE_LIMITS.radius.pill
                ? DEFAULT_APPEARANCE.radius
                : APPEARANCE_LIMITS.radius.pill,
            })}>Pill</button>
        </div>
      </div>
      <input type="range" className="le-range" min={APPEARANCE_LIMITS.radius.min} max={APPEARANCE_LIMITS.radius.max} step={1}
        value={effective_appearance.radius >= APPEARANCE_LIMITS.radius.pill ? APPEARANCE_LIMITS.radius.max : effective_appearance.radius}
        {...range_gesture_props(`appearance:${appearance_scope}:radius`)}
        onChange={event => patch_appearance({ radius: Number(event.target.value) }, 'radius')} />
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Background opacity</span>
        <span className="le-val">{effective_appearance.bg_opacity}%</span>
      </div>
      <input type="range" className="le-range" min={APPEARANCE_LIMITS.bg_opacity.min} max={APPEARANCE_LIMITS.bg_opacity.max} step={1} value={effective_appearance.bg_opacity}
        {...range_gesture_props(`appearance:${appearance_scope}:bg_opacity`)}
        onChange={event => patch_appearance({ bg_opacity: Number(event.target.value) }, 'bg_opacity')} />
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Blur</span>
        <span className="le-val">{effective_appearance.blur}px</span>
      </div>
      <input type="range" className="le-range" min={APPEARANCE_LIMITS.blur.min} max={APPEARANCE_LIMITS.blur.max} step={1} value={effective_appearance.blur}
        {...range_gesture_props(`appearance:${appearance_scope}:blur`)}
        onChange={event => patch_appearance({ blur: Number(event.target.value) }, 'blur')} />
    </div>

    <div className="le-section">
      <span className="le-label">Colors</span>
      <div className="le-color-row">
        <label className="le-color-field">
          <span>Bg</span>
          <input type="color" value={effective_appearance.bg_color}
            onBlur={end_continuous_edit}
            onChange={event => patch_appearance({ bg_color: event.target.value }, 'bg_color')} />
        </label>
        <label className="le-color-field">
          <span>Icons</span>
          <input type="color" value={effective_appearance.icon_color}
            onBlur={end_continuous_edit}
            onChange={event => patch_appearance({ icon_color: event.target.value }, 'icon_color')} />
        </label>
        <label className="le-color-field">
          <span>Accent</span>
          <input type="color" value={effective_appearance.accent_color}
            onBlur={end_continuous_edit}
            onChange={event => patch_appearance({ accent_color: event.target.value }, 'accent_color')} />
        </label>
      </div>
      <div className="le-swatch-row">
        {ACCENT_SWATCHES.map(color => (
          <button key={color} type="button" className="le-swatch" style={{ background: color }}
            aria-label={`Accent ${color}`} data-active={effective_appearance.accent_color.toLowerCase() === color || undefined}
            onClick={() => patch_appearance({ accent_color: color })} />
        ))}
      </div>
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Border</span>
        <span className="le-val">{effective_appearance.border_width}px · {effective_appearance.border_opacity}%</span>
      </div>
      <div className="le-border-row">
        <input type="range" className="le-range" min={APPEARANCE_LIMITS.border_width.min} max={APPEARANCE_LIMITS.border_width.max} step={1} value={effective_appearance.border_width}
          aria-label="Border width"
          {...range_gesture_props(`appearance:${appearance_scope}:border_width`)}
          onChange={event => patch_appearance({ border_width: Number(event.target.value) }, 'border_width')} />
        <input type="color" value={effective_appearance.border_color} aria-label="Border color"
          onBlur={end_continuous_edit}
          onChange={event => patch_appearance({ border_color: event.target.value }, 'border_color')} />
        <input type="range" className="le-range" min={APPEARANCE_LIMITS.border_opacity.min} max={APPEARANCE_LIMITS.border_opacity.max} step={5} value={effective_appearance.border_opacity}
          aria-label="Border opacity"
          {...range_gesture_props(`appearance:${appearance_scope}:border_opacity`)}
          onChange={event => patch_appearance({ border_opacity: Number(event.target.value) }, 'border_opacity')} />
      </div>
    </div>

    <div className="le-section">
      <div className="le-row-between">
        <span className="le-label">Spacing</span>
        <span className="le-val">{effective_appearance.spacing}px</span>
      </div>
      <input type="range" className="le-range" min={APPEARANCE_LIMITS.spacing.min} max={APPEARANCE_LIMITS.spacing.max} step={1} value={effective_appearance.spacing}
        {...range_gesture_props(`appearance:${appearance_scope}:spacing`)}
        onChange={event => patch_appearance({ spacing: Number(event.target.value) }, 'spacing')} />
    </div>
  </>;
}

function LayoutInspector(props: LayoutInspectorProps) {
  const { device, layout, selected, on_select, apply_edit, apply_continuous_edit, end_continuous_edit, range_gesture_props, on_close } = props;
  const [inspector_tab, set_inspector_tab] = useState<InspectorTab>('layout');

  const has_floating_dock = layout.groups.some(group => !group.free && group.zone === 'floating-dock');
  const dock_width = layout.floating_dock_width ?? DEFAULT_FLOATING_DOCK_WIDTH;
  const selected_item_info = selected.kind === 'item' ? find_control(layout, selected.item_id) : null;
  const selected_group = selected.kind === 'group'
    ? layout.groups.find(group => group.id === selected.group_id) ?? null
    : selected_item_info?.group ?? null;

  const appearance_scope: AppearanceScope =
    selected.kind === 'item' && selected_item_info
      ? 'item'
      : selected.kind === 'group' && selected_group
        ? 'group'
        : selected.kind === 'timeline'
          ? 'timeline'
          : 'global';

  return <aside className="le-inspector" aria-label="Element and appearance inspector">
    <div className="le-inspector-tabs">
      <button type="button" className="le-tab" data-active={inspector_tab === 'layout' || undefined} onClick={() => set_inspector_tab('layout')}>
        <Layers />
        <span>Layout</span>
      </button>
      <button type="button" className="le-tab" data-active={inspector_tab === 'appearance' || undefined} onClick={() => set_inspector_tab('appearance')}>
        <Palette />
        <span>Appearance</span>
      </button>
      <button type="button" className="le-icon-close" aria-label="Close inspector" onClick={on_close}><X /></button>
    </div>

    <div className="le-inspector-body">
      {inspector_tab === 'layout' && (
        <>
          <div className="le-section">
            <span className="le-label">Selected</span>
            <ScopeChips
              layout={layout}
              active_scope={selected.kind}
              selected_group={selected_group}
              selected_item_info={selected_item_info}
              show_override_dots={false}
              on_select={on_select}
            />
          </div>

          {selected.kind === 'item' && selected_item_info && (
            <ItemLayoutSection
              layout={layout}
              selected_item_info={selected_item_info}
              apply_edit={apply_edit}
              apply_continuous_edit={apply_continuous_edit}
              range_gesture_props={range_gesture_props}
              on_select={on_select}
            />
          )}

          {selected.kind === 'group' && selected_group && (
            <GroupLayoutSection
              layout={layout}
              selected_group={selected_group}
              has_floating_dock={has_floating_dock}
              dock_width={dock_width}
              apply_edit={apply_edit}
              apply_continuous_edit={apply_continuous_edit}
              range_gesture_props={range_gesture_props}
              on_select={on_select}
            />
          )}

          {(selected.kind === 'timeline' || selected.kind === 'global') && (
            <TimelineLayoutSection
              layout={layout}
              has_floating_dock={has_floating_dock}
              dock_width={dock_width}
              apply_edit={apply_edit}
              apply_continuous_edit={apply_continuous_edit}
              range_gesture_props={range_gesture_props}
            />
          )}
        </>
      )}

      {inspector_tab === 'appearance' && (
        <AppearanceSection
          device={device}
          layout={layout}
          appearance_scope={appearance_scope}
          selected_group={selected_group}
          selected_item_info={selected_item_info}
          apply_edit={apply_edit}
          apply_continuous_edit={apply_continuous_edit}
          end_continuous_edit={end_continuous_edit}
          range_gesture_props={range_gesture_props}
          on_select={on_select}
        />
      )}
    </div>
  </aside>;
}

export { LayoutInspector };
