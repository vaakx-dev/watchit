import { useCallback, useEffect, useRef, useState, type MutableRefObject, type PointerEvent as ReactPointerEvent, type RefObject } from 'react';
import type { EditorTarget } from './custom_overlay';
import {
  merge_groups,
  move_control_to_group,
  set_group_free_position,
  set_group_zone,
  set_timeline_placement,
  split_control_into_group,
} from './operations';
import { CONTROL_LABELS } from './presets';
import type { ControlId, DockZone, PlayerLayout, TimelinePlacement } from './types';

type DragPayload =
  | { kind: 'item'; group_id: string; item_id: ControlId }
  | { kind: 'group'; group_id: string }
  | { kind: 'timeline' };

interface DragMeta {
  dragging_id: string | null;
  hover_zone: DockZone | TimelinePlacement | null;
  hover_group_id: string | null;
}

interface DragState {
  payload: DragPayload;
  label: string;
  pointer_id: number;
  capture_el: HTMLElement | null;
  start_x: number;
  start_y: number;
  x: number;
  y: number;
  moved: boolean;
}

interface UseLayoutDragOptions {
  layout_ref: RefObject<PlayerLayout>;
  stage_ref: RefObject<HTMLDivElement | null>;
  snap: boolean;
  drag_trigger_ref: MutableRefObject<((event: ReactPointerEvent, payload: DragPayload) => void) | null>;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  on_select: (target: EditorTarget) => void;
  on_drag_meta: (meta: DragMeta) => void;
  on_drag_start?: () => void;
}

const EMPTY_DRAG_META: DragMeta = { dragging_id: null, hover_zone: null, hover_group_id: null };

function release_pointer_capture(element: HTMLElement | null, pointer_id: number) {
  if (!element) return;
  try {
    if (element.hasPointerCapture(pointer_id)) element.releasePointerCapture(pointer_id);
  } catch {
    return;
  }
}

function payload_id(payload: DragPayload): string {
  if (payload.kind === 'timeline') return 'timeline';
  if (payload.kind === 'group') return `group:${payload.group_id}`;
  return `item:${payload.item_id}`;
}

function payload_label(layout: PlayerLayout, payload: DragPayload): string {
  if (payload.kind === 'timeline') return 'Timeline';
  if (payload.kind === 'item') return CONTROL_LABELS[payload.item_id];
  return layout.groups.find(group => group.id === payload.group_id)?.label ?? 'Group';
}

function detect_timeline_drop(x: number, y: number, rect: { left: number; top: number; width: number; height: number }, snap: boolean): TimelinePlacement {
  const rx = (x - rect.left) / Math.max(rect.width, 1);
  const ry = (y - rect.top) / Math.max(rect.height, 1);
  if (!snap) return 'free';
  if (ry < 0.18) return 'top-full';
  if (rx < 0.14) return 'left-vertical';
  if (rx > 0.86) return 'right-vertical';
  if (ry > 0.78 && rx > 0.28 && rx < 0.72) return 'bottom-inline';
  if (ry > 0.68) return 'bottom-full';
  return 'free';
}

function detect_drop_target(x: number, y: number, drag_payload: DragPayload): { zone: DockZone | null; group_id: string | null } {
  const elements = document.elementsFromPoint(x, y);
  let group_id: string | null = null;
  let zone: DockZone | null = null;

  for (const el of elements) {
    if (!(el instanceof HTMLElement)) continue;
    if (el.closest('.le-drag-ghost, .le-toolbar, .le-inspector, .le-popover')) continue;
    if (!group_id && drag_payload.kind !== 'timeline') {
      const group_el = el.closest<HTMLElement>('[data-group-id]');
      const candidate = group_el?.dataset.groupId ?? null;
      if (candidate && (drag_payload.kind !== 'group' || candidate !== drag_payload.group_id)) {
        group_id = candidate;
      }
    }
    if (!zone) {
      const zone_el = el.closest<HTMLElement>('[data-drop-zone]');
      if (zone_el?.dataset.dropZone) {
        zone = zone_el.dataset.dropZone as DockZone;
      }
    }
  }
  return { zone, group_id };
}

function compute_insert_index(
  layout: PlayerLayout,
  target_group_id: string,
  dragged_item_id: ControlId,
  x: number,
  y: number,
): number {
  const target_group = layout.groups.find(group => group.id === target_group_id);
  if (!target_group) return 0;
  const remaining = target_group.items.filter(item => item.id !== dragged_item_id);
  const group_el = Array.from(document.querySelectorAll<HTMLElement>('[data-group-id]'))
    .find(el => el.dataset.groupId === target_group_id);
  if (!group_el) return remaining.length;

  const group_rect = group_el.getBoundingClientRect();
  const is_vertical = target_group.zone === 'left-rail'
    || target_group.zone === 'right-rail'
    || (remaining.length > 0 && group_rect.height > group_rect.width * 1.35);

  const item_els = Array.from(group_el.querySelectorAll<HTMLElement>('.pl-item[data-control-id]'))
    .filter(el => el.dataset.controlId !== dragged_item_id);

  for (const el of item_els) {
    const control_id = el.dataset.controlId as ControlId | undefined;
    if (!control_id) continue;
    const rect = el.getBoundingClientRect();
    const before = is_vertical
      ? y < rect.top + rect.height / 2
      : x < rect.left + rect.width / 2;
    if (before) {
      const idx = remaining.findIndex(item => item.id === control_id);
      if (idx !== -1) return idx;
    }
  }
  return remaining.length;
}

function apply_item_drop(
  layout: PlayerLayout,
  payload: Extract<DragPayload, { kind: 'item' }>,
  event: PointerEvent,
  rel: { x: number; y: number },
  snap: boolean,
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void,
  on_select: (target: EditorTarget) => void,
) {
  const { item_id, group_id } = payload;
  const source_group = layout.groups.find(group => group.id === group_id);
  const is_sole_item = source_group ? source_group.items.length === 1 : false;
  const place_free = () => apply_edit(prev => is_sole_item
    ? set_group_free_position(prev, group_id, rel)
    : split_control_into_group(prev, item_id, 'bottom-left', rel));

  if (!snap) {
    place_free();
    return;
  }

  const hit = detect_drop_target(event.clientX, event.clientY, payload);
  if (hit.group_id) {
    const target_group_id = hit.group_id;
    const target_index = compute_insert_index(layout, target_group_id, item_id, event.clientX, event.clientY);
    const current_index = source_group?.items.findIndex(item => item.id === item_id) ?? -1;
    if (target_group_id !== group_id || (current_index !== -1 && target_index !== current_index)) {
      apply_edit(prev => move_control_to_group(prev, item_id, target_group_id, target_index));
      on_select({ kind: 'item', group_id: target_group_id, item_id });
    }
    return;
  }

  if (hit.zone) {
    const target_zone = hit.zone;
    apply_edit(prev => is_sole_item
      ? set_group_zone(prev, group_id, target_zone)
      : split_control_into_group(prev, item_id, target_zone));
    return;
  }

  place_free();
}

function apply_group_drop(
  payload: Extract<DragPayload, { kind: 'group' }>,
  event: PointerEvent,
  rel: { x: number; y: number },
  snap: boolean,
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void,
  on_select: (target: EditorTarget) => void,
) {
  const { group_id } = payload;
  if (!snap) {
    apply_edit(prev => set_group_free_position(prev, group_id, rel));
    return;
  }
  const hit = detect_drop_target(event.clientX, event.clientY, payload);
  if (hit.group_id && hit.group_id !== group_id) {
    const target_group_id = hit.group_id;
    apply_edit(prev => merge_groups(prev, group_id, target_group_id));
    on_select({ kind: 'group', group_id: target_group_id });
    return;
  }
  if (hit.zone) {
    const target_zone = hit.zone;
    apply_edit(prev => set_group_zone(prev, group_id, target_zone));
    return;
  }
  apply_edit(prev => set_group_free_position(prev, group_id, rel));
}

function use_layout_drag(options: UseLayoutDragOptions): DragState | null {
  const { layout_ref, stage_ref, snap, drag_trigger_ref, apply_edit, on_select, on_drag_meta, on_drag_start } = options;
  const [drag, set_drag] = useState<DragState | null>(null);
  const drag_ref = useRef<DragState | null>(null);
  const is_dragging = drag !== null;

  const start_drag = useCallback((event: ReactPointerEvent, payload: DragPayload) => {
    if (event.button !== 0 && event.pointerType === 'mouse') return;
    const capture_el = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    try {
      capture_el?.setPointerCapture(event.pointerId);
    } catch {
      undefined;
    }
    on_drag_start?.();
    const next: DragState = {
      payload,
      label: payload_label(layout_ref.current, payload),
      pointer_id: event.pointerId,
      capture_el,
      start_x: event.clientX,
      start_y: event.clientY,
      x: event.clientX,
      y: event.clientY,
      moved: false,
    };
    drag_ref.current = next;
    set_drag(next);
  }, [layout_ref, on_drag_start]);

  useEffect(() => {
    drag_trigger_ref.current = start_drag;
    return () => { drag_trigger_ref.current = null; };
  }, [drag_trigger_ref, start_drag]);

  useEffect(() => {
    if (!is_dragging) {
      on_drag_meta(EMPTY_DRAG_META);
      return;
    }

    function on_move(event: PointerEvent) {
      const current = drag_ref.current;
      if (!current || event.pointerId !== current.pointer_id) return;
      const moved = current.moved || Math.hypot(event.clientX - current.start_x, event.clientY - current.start_y) > 6;
      const next: DragState = { ...current, x: event.clientX, y: event.clientY, moved };
      drag_ref.current = next;
      set_drag(next);

      if (!moved) return;
      const stage_rect = stage_ref.current?.getBoundingClientRect();
      if (!snap) {
        on_drag_meta({ dragging_id: payload_id(current.payload), hover_zone: null, hover_group_id: null });
      } else if (current.payload.kind === 'timeline' && stage_rect) {
        const placement = detect_timeline_drop(event.clientX, event.clientY, stage_rect, snap);
        on_drag_meta({ dragging_id: 'timeline', hover_zone: placement, hover_group_id: null });
      } else {
        const hit = detect_drop_target(event.clientX, event.clientY, current.payload);
        const hover_group_id = current.payload.kind === 'item' && hit.group_id === current.payload.group_id
          ? null
          : hit.group_id;
        on_drag_meta({ dragging_id: payload_id(current.payload), hover_zone: hit.zone, hover_group_id });
      }
    }

    function finish_drag(event: PointerEvent, commit: boolean) {
      const current = drag_ref.current;
      if (!current || event.pointerId !== current.pointer_id) return;
      drag_ref.current = null;
      set_drag(null);
      release_pointer_capture(current.capture_el, current.pointer_id);
      on_drag_meta(EMPTY_DRAG_META);
      if (!commit || !current.moved) return;

      const stage_rect = stage_ref.current?.getBoundingClientRect();
      const rel = {
        x: stage_rect ? (event.clientX - stage_rect.left) / Math.max(stage_rect.width, 1) : 0.5,
        y: stage_rect ? (event.clientY - stage_rect.top) / Math.max(stage_rect.height, 1) : 0.5,
      };

      if (current.payload.kind === 'timeline' && stage_rect) {
        const placement = detect_timeline_drop(event.clientX, event.clientY, stage_rect, snap);
        apply_edit(prev => set_timeline_placement(prev, placement, placement === 'free' ? rel : undefined));
      } else if (current.payload.kind === 'item') {
        apply_item_drop(layout_ref.current, current.payload, event, rel, snap, apply_edit, on_select);
      } else if (current.payload.kind === 'group') {
        apply_group_drop(current.payload, event, rel, snap, apply_edit, on_select);
      }
    }

    const on_up = (event: PointerEvent) => finish_drag(event, true);
    const on_cancel = (event: PointerEvent) => finish_drag(event, false);

    window.addEventListener('pointermove', on_move);
    window.addEventListener('pointerup', on_up);
    window.addEventListener('pointercancel', on_cancel);
    return () => {
      window.removeEventListener('pointermove', on_move);
      window.removeEventListener('pointerup', on_up);
      window.removeEventListener('pointercancel', on_cancel);
    };
  }, [apply_edit, is_dragging, layout_ref, on_drag_meta, on_select, snap, stage_ref]);

  return drag;
}

export {
  detect_timeline_drop,
  EMPTY_DRAG_META,
  payload_id,
  use_layout_drag,
  type DragMeta,
  type DragPayload,
};
