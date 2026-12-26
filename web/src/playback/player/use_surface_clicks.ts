import { useEffect, useRef, type PointerEvent } from 'react';
import type { ResizeMode } from '../../platform/android_player';

const CLICK_DELAY_MS = 220;
const DOUBLE_TAP_MS = 280;
const DOUBLE_TAP_CHAIN_MS = 600;
const HOLD_SPEED_MS = 350;
const SEEK_STEP_SECONDS = 10;
const DRAG_THRESHOLD_PX = 18;
const PINCH_THRESHOLD_PX = 36;
const HORIZONTAL_SCRUB_SPAN_SECONDS = 90;

type SurfaceZone = 'left' | 'center' | 'right';
type VerticalGestureSide = 'left' | 'right';

interface SurfaceActions {
  locked?: boolean;
  vertical_gestures?: boolean;
  horizontal_scrub?: boolean;
  on_locked_tap?: () => void;
  on_click: () => void;
  on_double_click: () => void;
  on_tap_toggle_controls: () => void;
  on_double_tap_seek: (delta_seconds: number, zone: 'left' | 'right', total_seconds: number) => void;
  on_hold_speed_start?: () => void;
  on_hold_speed_end?: () => void;
  on_vertical_drag_start?: (side: VerticalGestureSide) => void;
  on_vertical_drag_delta?: (side: VerticalGestureSide, delta_fraction: number) => void;
  on_vertical_drag_end?: () => void;
  on_horizontal_drag_start?: () => void;
  on_horizontal_drag_delta?: (delta_seconds: number) => void;
  on_horizontal_drag_end?: (commit: boolean) => void;
  on_pinch_resize?: (mode: ResizeMode) => void;
}

function classify_surface_zone(client_x: number, rect: { left: number; width: number }): SurfaceZone {
  if (rect.width <= 0) return 'center';
  const ratio = (client_x - rect.left) / rect.width;
  if (ratio < 1 / 3) return 'left';
  if (ratio > 2 / 3) return 'right';
  return 'center';
}

function compute_scrub_delta(delta_x: number, width: number): number {
  const span = Math.max(240, width);
  return Math.round((delta_x / span) * HORIZONTAL_SCRUB_SPAN_SECONDS);
}

function pinch_resize_mode(start_distance: number, current_distance: number): ResizeMode | null {
  const delta = current_distance - start_distance;
  if (delta >= PINCH_THRESHOLD_PX) return 'zoom';
  if (delta <= -PINCH_THRESHOLD_PX) return 'fit';
  return null;
}

function use_surface_clicks(actions: SurfaceActions) {
  const actions_ref = useRef(actions);
  actions_ref.current = actions;
  const timer = useRef(0);
  const hold_timer = useRef(0);
  const holding_speed = useRef(false);
  const suppress_click = useRef(false);
  const last_tap = useRef<{ at: number; zone: SurfaceZone } | null>(null);
  const seek_chain = useRef<{ at: number; zone: 'left' | 'right'; total: number } | null>(null);
  const touch_handled = useRef(0);
  const pointer_start = useRef<{ id: number; x: number; y: number; width: number; height: number; side: SurfaceZone; type: string } | null>(null);
  const active_capture = useRef<{ element: HTMLDivElement; pointer_id: number } | null>(null);
  const hold_cleanup = useRef<(() => void) | null>(null);
  const dragging_side = useRef<VerticalGestureSide | null>(null);
  const scrubbing_horizontal = useRef(false);
  const touches = useRef(new Map<number, { x: number; y: number }>());
  const pinch_start = useRef<number | null>(null);
  const pinch_applied = useRef(false);

  function release_capture() {
    const captured = active_capture.current;
    active_capture.current = null;
    if (!captured) return;
    try {
      if (captured.element.hasPointerCapture?.(captured.pointer_id)) {
        captured.element.releasePointerCapture(captured.pointer_id);
      }
    } catch {
      undefined;
    }
  }

  function detach_hold_listeners() {
    hold_cleanup.current?.();
    hold_cleanup.current = null;
  }

  function cancel_hold() {
    window.clearTimeout(hold_timer.current);
    detach_hold_listeners();
    if (holding_speed.current) {
      holding_speed.current = false;
      actions_ref.current.on_hold_speed_end?.();
    }
  }

  function attach_hold_listeners() {
    detach_hold_listeners();
    const end_hold = () => {
      pointer_start.current = null;
      release_capture();
      cancel_hold();
    };
    window.addEventListener('pointerup', end_hold);
    window.addEventListener('pointercancel', end_hold);
    window.addEventListener('blur', end_hold);
    hold_cleanup.current = () => {
      window.removeEventListener('pointerup', end_hold);
      window.removeEventListener('pointercancel', end_hold);
      window.removeEventListener('blur', end_hold);
    };
  }

  useEffect(() => () => {
    window.clearTimeout(timer.current);
    release_capture();
    cancel_hold();
  }, []);

  function on_pointer_down(event: PointerEvent<HTMLDivElement>) {
    if (event.pointerType === 'mouse' && event.button !== 0) return;
    if (actions.locked) return;

    if (event.pointerType === 'touch') {
      touches.current.set(event.pointerId, { x: event.clientX, y: event.clientY });
      if (touches.current.size === 2) {
        release_capture();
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
      width: rect.width,
      height: rect.height,
      side: zone,
      type: event.pointerType,
    };
    try {
      event.currentTarget.setPointerCapture?.(event.pointerId);
      active_capture.current = { element: event.currentTarget, pointer_id: event.pointerId };
    } catch {
      active_capture.current = null;
    }
    dragging_side.current = null;
    scrubbing_horizontal.current = false;
    suppress_click.current = false;

    window.clearTimeout(hold_timer.current);
    hold_timer.current = window.setTimeout(() => {
      if (dragging_side.current || scrubbing_horizontal.current || pinch_start.current !== null) return;
      holding_speed.current = true;
      suppress_click.current = true;
      attach_hold_listeners();
      actions_ref.current.on_hold_speed_start?.();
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

    if (start.type === 'touch' && actions.horizontal_scrub && !holding_speed.current && !dragging_side.current) {
      if (!scrubbing_horizontal.current && Math.abs(dx) >= DRAG_THRESHOLD_PX && Math.abs(dx) > Math.abs(dy) * 1.4) {
        scrubbing_horizontal.current = true;
        suppress_click.current = true;
        actions.on_horizontal_drag_start?.();
      }
      if (scrubbing_horizontal.current) {
        actions.on_horizontal_drag_delta?.(compute_scrub_delta(dx, start.width));
        return;
      }
    }

    if (start.type === 'touch' && actions.vertical_gestures && !holding_speed.current && !scrubbing_horizontal.current && start.side !== 'center') {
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
    release_capture();
    cancel_hold();

    if (scrubbing_horizontal.current) {
      scrubbing_horizontal.current = false;
      pointer_start.current = null;
      if (event.pointerType === 'touch') touch_handled.current = Date.now();
      actions.on_horizontal_drag_end?.(!cancelled);
      return;
    }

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
    const chain = seek_chain.current;
    if (chain && zone !== 'center' && chain.zone === zone && now - chain.at <= DOUBLE_TAP_CHAIN_MS) {
      window.clearTimeout(timer.current);
      last_tap.current = null;
      const step = zone === 'left' ? -SEEK_STEP_SECONDS : SEEK_STEP_SECONDS;
      const total = chain.total + step;
      seek_chain.current = { at: now, zone, total };
      actions.on_double_tap_seek(step, zone, total);
      return;
    }

    const previous = last_tap.current;
    if (previous && now - previous.at <= DOUBLE_TAP_MS && previous.zone === zone) {
      window.clearTimeout(timer.current);
      last_tap.current = null;
      if (zone === 'left' || zone === 'right') {
        const step = zone === 'left' ? -SEEK_STEP_SECONDS : SEEK_STEP_SECONDS;
        seek_chain.current = { at: now, zone, total: step };
        actions.on_double_tap_seek(step, zone, step);
      } else {
        seek_chain.current = null;
        actions.on_click();
      }
      return;
    }
    seek_chain.current = null;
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
  compute_scrub_delta,
  use_surface_clicks,
};
