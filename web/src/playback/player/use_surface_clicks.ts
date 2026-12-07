import { useEffect, useRef, type PointerEvent } from 'react';
import type { ResizeMode } from '../../platform/android_player';

const CLICK_DELAY_MS = 220;
const DOUBLE_TAP_MS = 280;
const HOLD_SPEED_MS = 350;
const SEEK_STEP_SECONDS = 10;
const DRAG_THRESHOLD_PX = 18;
const PINCH_THRESHOLD_PX = 36;

type SurfaceZone = 'left' | 'center' | 'right';
type VerticalGestureSide = 'left' | 'right';

interface SurfaceActions {
  locked?: boolean;
  vertical_gestures?: boolean;
  on_locked_tap?: () => void;
  on_click: () => void;
  on_double_click: () => void;
  on_tap_toggle_controls: () => void;
  on_double_tap_seek: (delta_seconds: number, zone: 'left' | 'right') => void;
  on_hold_speed_start?: () => void;
  on_hold_speed_end?: () => void;
  on_vertical_drag_start?: (side: VerticalGestureSide) => void;
  on_vertical_drag_delta?: (side: VerticalGestureSide, delta_fraction: number) => void;
  on_vertical_drag_end?: () => void;
  on_pinch_resize?: (mode: ResizeMode) => void;
}

function classify_surface_zone(client_x: number, rect: { left: number; width: number }): SurfaceZone {
  if (rect.width <= 0) return 'center';
  const ratio = (client_x - rect.left) / rect.width;
  if (ratio < 1 / 3) return 'left';
  if (ratio > 2 / 3) return 'right';
  return 'center';
}

function compute_drag_level(start_level: number, delta_y: number, height: number): number {
  const span = Math.max(120, height * 0.65);
  return Math.min(Math.max(start_level - delta_y / span, 0), 1);
}

function pinch_resize_mode(start_distance: number, current_distance: number): ResizeMode | null {
  const delta = current_distance - start_distance;
  if (delta >= PINCH_THRESHOLD_PX) return 'zoom';
  if (delta <= -PINCH_THRESHOLD_PX) return 'fit';
  return null;
}

function use_surface_clicks(actions: SurfaceActions) {
  const timer = useRef(0);
  const hold_timer = useRef(0);
  const holding_speed = useRef(false);
  const suppress_click = useRef(false);
  const last_tap = useRef<{ at: number; zone: SurfaceZone } | null>(null);
  const touch_handled = useRef(0);
  const pointer_start = useRef<{ id: number; x: number; y: number; height: number; side: SurfaceZone; type: string } | null>(null);
  const dragging_side = useRef<VerticalGestureSide | null>(null);
  const touches = useRef(new Map<number, { x: number; y: number }>());
  const pinch_start = useRef<number | null>(null);
  const pinch_applied = useRef(false);

  function cancel_hold() {
    window.clearTimeout(hold_timer.current);
    if (holding_speed.current) {
      holding_speed.current = false;
      actions.on_hold_speed_end?.();
    }
  }

  useEffect(() => () => {
    window.clearTimeout(timer.current);
    window.clearTimeout(hold_timer.current);
  }, []);

  function on_pointer_down(event: PointerEvent<HTMLDivElement>) {
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    if (actions.locked) return;

    if (event.pointerType === 'touch') {
      touches.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
      if (touches.current.size === 2) {
        cancel_hold();
        const [a, b] = Array.from(touches.current.values());
        if (a && b) {
          pinch_start.current = Math.hypot(a.x - b.x, a.y - b.y);
          pinch_applied.current = false;
        }
        return;
      }
    }

    const rect = event.currentTarget.getBoundingClientRect();
    const zone = classify_surface_zone(event.clientX, rect);
    pointer_start.current = {
      id: event.pointerId,
      x: event.clientX,
      y: event.clientY,
      height: rect.height,
      side: zone,
      type: event.pointerType,
    };
    dragging_side.current = null;
    suppress_click.current = false;

    window.clearTimeout(hold_timer.current);
    hold_timer.current = window.setTimeout(() => {
      if (dragging_side.current || pinch_start.current !== null) return;
      holding_speed.current = true;
      suppress_click.current = true;
      actions.on_hold_speed_start?.();
    }, HOLD_SPEED_MS);
  }

  function on_pointer_move(event: PointerEvent<HTMLDivElement>) {
    if (actions.locked) return;
    if (event.pointerType === 'touch' && touches.current.has(event.pointerId)) {
      touches.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
      if (touches.current.size === 2 && pinch_start.current !== null && !pinch_applied.current) {
        const [a, b] = Array.from(touches.current.values());
        if (a && b) {
          const mode = pinch_resize_mode(pinch_start.current, Math.hypot(a.x - b.x, a.y - b.y));
          if (mode) {
            pinch_applied.current = true;
            suppress_click.current = true;
            actions.on_pinch_resize?.(mode);
          }
        }
        return;
      }
    }

    const start = pointer_start.current;
    if (!start || start.id !== event.pointerId) return;
    const dx = event.clientX - start.x;
    const dy = event.clientY - start.y;
    if (Math.hypot(dx, dy) > 10 && !holding_speed.current) {
      window.clearTimeout(hold_timer.current);
    }

    if (start.type === 'touch' && actions.vertical_gestures && !holding_speed.current && start.side !== 'center') {
      if (!dragging_side.current && Math.abs(dy) >= DRAG_THRESHOLD_PX && Math.abs(dy) > Math.abs(dx) * 1.4) {
        dragging_side.current = start.side;
        suppress_click.current = true;
        actions.on_vertical_drag_start?.(start.side);
      }
      if (dragging_side.current) {
        const span = Math.max(120, start.height * 0.65);
        actions.on_vertical_drag_delta?.(dragging_side.current, -dy / span);
      }
    }
  }

  function finish_pointer(event: PointerEvent<HTMLDivElement>, cancelled: boolean) {
    if (event.pointerType === 'touch') {
      touches.current.delete(event.pointerId);
      if (touches.current.size < 2) pinch_start.current = null;
    }

    const was_holding = holding_speed.current;
    cancel_hold();

    if (dragging_side.current) {
      dragging_side.current = null;
      pointer_start.current = null;
      actions.on_vertical_drag_end?.();
      return;
    }

    pointer_start.current = null;
    if (cancelled || was_holding || pinch_applied.current) {
      if (event.pointerType === 'touch') touch_handled.current = Date.now();
      return;
    }

    if (event.pointerType !== 'touch') return;
    const now = Date.now();
    touch_handled.current = now;
    if (actions.locked) {
      actions.on_locked_tap?.();
      return;
    }

    const zone = classify_surface_zone(event.clientX, event.currentTarget.getBoundingClientRect());
    const previous = last_tap.current;
    if (previous && now - previous.at <= DOUBLE_TAP_MS && previous.zone === zone) {
      window.clearTimeout(timer.current);
      last_tap.current = null;
      if (zone === 'left') actions.on_double_tap_seek(-SEEK_STEP_SECONDS, 'left');
      else if (zone === 'right') actions.on_double_tap_seek(SEEK_STEP_SECONDS, 'right');
      else actions.on_click();
      return;
    }
    last_tap.current = { at: now, zone };
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      last_tap.current = null;
      actions.on_tap_toggle_controls();
    }, DOUBLE_TAP_MS);
  }

  return {
    onPointerDown: on_pointer_down,
    onPointerMove: on_pointer_move,
    onPointerUp: (event: PointerEvent<HTMLDivElement>) => finish_pointer(event, false),
    onPointerCancel: (event: PointerEvent<HTMLDivElement>) => finish_pointer(event, true),
    onClick: () => {
      if (Date.now() - touch_handled.current < 400) return;
      if (suppress_click.current) {
        suppress_click.current = false;
        return;
      }
      if (actions.locked) {
        actions.on_locked_tap?.();
        return;
      }
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(actions.on_click, CLICK_DELAY_MS);
    },
    onDoubleClick: () => {
      if (Date.now() - touch_handled.current < 400 || actions.locked) return;
      window.clearTimeout(timer.current);
      actions.on_double_click();
    },
  };
}

export {
  classify_surface_zone,
  compute_drag_level,
  pinch_resize_mode,
  use_surface_clicks,
  type SurfaceActions,
  type SurfaceZone,
  type VerticalGestureSide,
};
