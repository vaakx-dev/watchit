import { useEffect, useRef, type PointerEvent } from 'react';

const CLICK_DELAY_MS = 220;
const DOUBLE_TAP_MS = 280;
const SEEK_STEP_SECONDS = 10;

export type SurfaceZone = 'left' | 'center' | 'right';

export interface SurfaceActions {
  on_click: () => void;
  on_double_click: () => void;
  on_tap_toggle_controls: () => void;
  on_double_tap_seek: (delta_seconds: number, zone: 'left' | 'right') => void;
}

export function classify_surface_zone(client_x: number, rect: { left: number; width: number }): SurfaceZone {
  if (rect.width <= 0) return 'center';
  const ratio = (client_x - rect.left) / rect.width;
  if (ratio < 1 / 3) return 'left';
  if (ratio > 2 / 3) return 'right';
  return 'center';
}

export function use_surface_clicks(actions: SurfaceActions) {
  const timer = useRef(0);
  const last_tap = useRef<{ at: number; zone: SurfaceZone } | null>(null);
  const touch_handled = useRef(0);

  useEffect(() => () => window.clearTimeout(timer.current), []);

  function on_pointer_up(event: PointerEvent<HTMLDivElement>) {
    if (event.pointerType !== 'touch') return;
    const now = Date.now();
    touch_handled.current = now;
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
    onPointerUp: on_pointer_up,
    onClick: () => {
      if (Date.now() - touch_handled.current < 400) return;
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(actions.on_click, CLICK_DELAY_MS);
    },
    onDoubleClick: () => {
      if (Date.now() - touch_handled.current < 400) return;
      window.clearTimeout(timer.current);
      actions.on_double_click();
    },
  };
}
