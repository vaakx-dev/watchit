import { clamp_number, has_override } from './appearance';
import { CONTROL_LABELS } from './presets';
import type {
  AppearanceOverride,
  AppearanceStyle,
  ControlGroup,
  ControlId,
  ControlItem,
  DockZone,
  FreePosition,
  PlayerLayout,
  TimeFormat,
  TimelinePlacement,
} from './types';

const MIN_SCALE = 0.75;
const MAX_SCALE = 1.5;
const DEFAULT_FLOATING_DOCK_WIDTH = 688;
const MIN_FLOATING_DOCK_WIDTH = 360;
const MAX_FLOATING_DOCK_WIDTH = 1100;

function clamp_scale(scale: number): number {
  return Math.round(clamp_number(scale, MIN_SCALE, MAX_SCALE) * 100) / 100;
}

function clamp_floating_dock_width(width: number): number {
  return Math.round(clamp_number(width, MIN_FLOATING_DOCK_WIDTH, MAX_FLOATING_DOCK_WIDTH));
}

function clamp_free_position(position: FreePosition): FreePosition {
  return {
    x: Math.round(clamp_number(position.x, 0.03, 0.97) * 1000) / 1000,
    y: Math.round(clamp_number(position.y, 0.05, 0.95) * 1000) / 1000,
  };
}

function find_control(layout: PlayerLayout, id: ControlId): { group: ControlGroup; item: ControlItem; index: number } | null {
  for (const group of layout.groups) {
    const index = group.items.findIndex(item => item.id === id);
    const matched = index !== -1 ? group.items[index] : undefined;
    if (matched) return { group, item: matched, index };
  }
  return null;
}

function hidden_controls(layout: PlayerLayout): ControlId[] {
  const hidden: ControlId[] = [];
  for (const group of layout.groups) {
    for (const item of group.items) {
      if (!item.visible) hidden.push(item.id);
    }
  }
  return hidden;
}

function is_control_visible(layout: PlayerLayout, id: ControlId): boolean {
  return find_control(layout, id)?.item.visible ?? false;
}

function prune_empty_groups(groups: ControlGroup[]): ControlGroup[] {
  return groups.filter(group => group.items.length > 0);
}

function prune_group_overrides(
  groups: ControlGroup[],
  overrides: Record<string, AppearanceOverride>,
): Record<string, AppearanceOverride> {
  const active_ids = new Set(groups.map(group => group.id));
  const next: Record<string, AppearanceOverride> = {};
  for (const [id, override] of Object.entries(overrides)) {
    if (active_ids.has(id)) next[id] = override;
  }
  return next;
}

function update_item(layout: PlayerLayout, id: ControlId, transform: (item: ControlItem) => ControlItem): PlayerLayout {
  return {
    ...layout,
    groups: layout.groups.map(group => ({
      ...group,
      items: group.items.map(item => item.id === id ? transform(item) : item),
    })),
  };
}

function set_control_visible(layout: PlayerLayout, id: ControlId, visible: boolean): PlayerLayout {
  return update_item(layout, id, item => ({ ...item, visible }));
}

function restore_all_controls(layout: PlayerLayout): PlayerLayout {
  return {
    ...layout,
    timeline: { ...layout.timeline, visible: true },
    groups: layout.groups.map(group => ({
      ...group,
      items: group.items.map(item => ({ ...item, visible: true })),
    })),
  };
}

function set_control_scale(layout: PlayerLayout, id: ControlId, scale: number): PlayerLayout {
  return update_item(layout, id, item => ({ ...item, scale: clamp_scale(scale) }));
}

function set_control_expanded(layout: PlayerLayout, id: ControlId, expanded: boolean): PlayerLayout {
  return update_item(layout, id, item => ({ ...item, expanded }));
}

function set_group_scale(layout: PlayerLayout, group_id: string, scale: number): PlayerLayout {
  return {
    ...layout,
    groups: layout.groups.map(group => group.id === group_id ? { ...group, scale: clamp_scale(scale) } : group),
  };
}

function set_group_zone(layout: PlayerLayout, group_id: string, zone: DockZone): PlayerLayout {
  return {
    ...layout,
    groups: layout.groups.map(group => {
      if (group.id !== group_id) return group;
      const { free: _removed, ...rest } = group;
      return { ...rest, zone };
    }),
  };
}

function set_group_free_position(layout: PlayerLayout, group_id: string, position: FreePosition): PlayerLayout {
  const clamped = clamp_free_position(position);
  return {
    ...layout,
    groups: layout.groups.map(group => group.id === group_id ? { ...group, free: clamped } : group),
  };
}

function clear_group_free_position(layout: PlayerLayout, group_id: string, zone?: DockZone): PlayerLayout {
  return {
    ...layout,
    groups: layout.groups.map(group => {
      if (group.id !== group_id) return group;
      const { free: _removed, ...rest } = group;
      return zone ? { ...rest, zone } : rest;
    }),
  };
}

function move_control_to_group(
  layout: PlayerLayout,
  item_id: ControlId,
  target_group_id: string,
  target_index?: number,
): PlayerLayout {
  const found = find_control(layout, item_id);
  if (!found) return layout;
  const target_exists = layout.groups.some(group => group.id === target_group_id);
  if (!target_exists) return layout;

  const moved_item = { ...found.item, visible: true };
  const stripped = layout.groups.map(group => ({
    ...group,
    items: group.items.filter(item => item.id !== item_id),
  }));

  const inserted = stripped.map(group => {
    if (group.id !== target_group_id) return group;
    const next_items = [...group.items];
    const index = target_index === undefined
      ? next_items.length
      : Math.min(Math.max(0, target_index), next_items.length);
    next_items.splice(index, 0, moved_item);
    return { ...group, items: next_items };
  });

  const next_groups = prune_empty_groups(inserted);
  return {
    ...layout,
    groups: next_groups,
    appearance: {
      ...layout.appearance,
      groups: prune_group_overrides(next_groups, layout.appearance.groups),
    },
  };
}

function reorder_control(layout: PlayerLayout, item_id: ControlId, delta: -1 | 1): PlayerLayout {
  const found = find_control(layout, item_id);
  if (!found) return layout;
  const visible_indices = found.group.items
    .map((item, idx) => item.visible ? idx : -1)
    .filter(idx => idx !== -1);
  const pos = visible_indices.indexOf(found.index);
  if (pos === -1) return layout;
  const swap_pos = pos + delta;
  if (swap_pos < 0 || swap_pos >= visible_indices.length) return layout;
  const target_idx = visible_indices[swap_pos];
  if (target_idx === undefined) return layout;

  return {
    ...layout,
    groups: layout.groups.map(group => {
      if (group.id !== found.group.id) return group;
      const next_items = [...group.items];
      const current = next_items[found.index];
      const target = next_items[target_idx];
      if (!current || !target) return group;
      next_items[found.index] = target;
      next_items[target_idx] = current;
      return { ...group, items: next_items };
    }),
  };
}

function unique_group_id(layout: PlayerLayout, base: string): string {
  const existing = new Set(layout.groups.map(group => group.id));
  if (!existing.has(base)) return base;
  let counter = 2;
  while (existing.has(`${base}_${counter}`)) counter += 1;
  return `${base}_${counter}`;
}

function split_control_into_group(
  layout: PlayerLayout,
  item_id: ControlId,
  zone?: DockZone,
  free?: FreePosition,
): PlayerLayout {
  const found = find_control(layout, item_id);
  if (!found) return layout;
  if (found.group.items.length === 1 && !zone && !free) return layout;

  const target_zone = zone ?? found.group.zone;
  const new_id = unique_group_id(layout, `group_${item_id}`);
  const moved_item = { ...found.item, visible: true };
  const stripped = prune_empty_groups(layout.groups.map(group => ({
    ...group,
    items: group.items.filter(item => item.id !== item_id),
  })));

  const created: ControlGroup = {
    id: new_id,
    label: CONTROL_LABELS[item_id],
    zone: target_zone,
    pill: item_id !== 'title' && item_id !== 'back',
    scale: found.group.scale,
    items: [moved_item],
    ...(free ? { free: clamp_free_position(free) } : {}),
  };

  const next_groups = [...stripped, created];
  const source_override = layout.appearance.groups[found.group.id];
  const next_group_overrides = prune_group_overrides(next_groups, layout.appearance.groups);
  if (source_override && Object.keys(source_override).length > 0) {
    next_group_overrides[new_id] = { ...source_override };
  }

  return {
    ...layout,
    groups: next_groups,
    appearance: {
      ...layout.appearance,
      groups: next_group_overrides,
    },
  };
}

function merge_groups(layout: PlayerLayout, source_group_id: string, target_group_id: string): PlayerLayout {
  if (source_group_id === target_group_id) return layout;
  const source = layout.groups.find(group => group.id === source_group_id);
  const target = layout.groups.find(group => group.id === target_group_id);
  if (!source || !target) return layout;

  const groups = layout.groups
    .filter(group => group.id !== source_group_id)
    .map(group => group.id === target_group_id
      ? { ...group, items: [...group.items, ...source.items] }
      : group);

  return {
    ...layout,
    groups,
    appearance: {
      ...layout.appearance,
      groups: prune_group_overrides(groups, layout.appearance.groups),
    },
  };
}

function set_timeline_placement(
  layout: PlayerLayout,
  placement: TimelinePlacement,
  free?: FreePosition,
): PlayerLayout {
  const next_free = placement === 'free'
    ? clamp_free_position(free ?? layout.timeline.free ?? { x: 0.5, y: 0.84 })
    : undefined;
  return {
    ...layout,
    timeline: {
      ...layout.timeline,
      placement,
      free: next_free,
      free_orientation: placement === 'free' ? (layout.timeline.free_orientation ?? 'horizontal') : undefined,
    },
  };
}

function set_timeline_visible(layout: PlayerLayout, visible: boolean): PlayerLayout {
  return {
    ...layout,
    timeline: { ...layout.timeline, visible },
  };
}

function set_timeline_scale(layout: PlayerLayout, scale: number): PlayerLayout {
  return {
    ...layout,
    timeline: { ...layout.timeline, scale: clamp_scale(scale) },
  };
}

function set_timeline_time_format(layout: PlayerLayout, time_format: TimeFormat): PlayerLayout {
  return {
    ...layout,
    timeline: { ...layout.timeline, time_format },
  };
}

function set_timeline_free_orientation(layout: PlayerLayout, free_orientation: 'horizontal' | 'vertical'): PlayerLayout {
  return {
    ...layout,
    timeline: { ...layout.timeline, free_orientation },
  };
}

function set_global_appearance(layout: PlayerLayout, patch: Partial<AppearanceStyle>): PlayerLayout {
  return {
    ...layout,
    appearance: {
      ...layout.appearance,
      global: { ...layout.appearance.global, ...patch },
    },
  };
}

function set_group_appearance(layout: PlayerLayout, group_id: string, patch: AppearanceOverride): PlayerLayout {
  return {
    ...layout,
    appearance: {
      ...layout.appearance,
      groups: {
        ...layout.appearance.groups,
        [group_id]: {
          ...layout.appearance.groups[group_id],
          ...patch,
        },
      },
    },
  };
}

function reset_group_appearance(layout: PlayerLayout, group_id: string): PlayerLayout {
  const groups = { ...layout.appearance.groups };
  delete groups[group_id];
  return {
    ...layout,
    appearance: {
      ...layout.appearance,
      groups,
    },
  };
}

function set_item_appearance(layout: PlayerLayout, item_id: ControlId, patch: AppearanceOverride): PlayerLayout {
  return {
    ...layout,
    appearance: {
      ...layout.appearance,
      items: {
        ...layout.appearance.items,
        [item_id]: {
          ...layout.appearance.items[item_id],
          ...patch,
        },
      },
    },
  };
}

function reset_item_appearance(layout: PlayerLayout, item_id: ControlId): PlayerLayout {
  const items = { ...layout.appearance.items };
  delete items[item_id];
  return {
    ...layout,
    appearance: {
      ...layout.appearance,
      items,
    },
  };
}

function set_timeline_appearance(layout: PlayerLayout, patch: AppearanceOverride): PlayerLayout {
  const next_override = { ...layout.appearance.timeline, ...patch };
  const { timeline: _removed, ...rest } = layout.appearance;
  return {
    ...layout,
    appearance: has_override(next_override) ? { ...rest, timeline: next_override } : rest,
  };
}

function reset_timeline_appearance(layout: PlayerLayout): PlayerLayout {
  const { timeline: _removed, ...rest } = layout.appearance;
  return {
    ...layout,
    appearance: rest,
  };
}

function set_group_pill(layout: PlayerLayout, group_id: string, pill: boolean): PlayerLayout {
  return {
    ...layout,
    groups: layout.groups.map(group => group.id === group_id ? { ...group, pill } : group),
  };
}

function set_floating_dock_width(layout: PlayerLayout, width: number): PlayerLayout {
  return {
    ...layout,
    floating_dock_width: clamp_floating_dock_width(width),
  };
}

export {
  clamp_floating_dock_width,
  clamp_free_position,
  clamp_scale,
  clear_group_free_position,
  DEFAULT_FLOATING_DOCK_WIDTH,
  find_control,
  hidden_controls,
  is_control_visible,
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
  restore_all_controls,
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
};
