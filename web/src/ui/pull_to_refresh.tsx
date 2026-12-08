import { useRef, useState, type ReactNode, type TouchEvent } from 'react';
import { RefreshCw } from 'lucide-react';
import { native_haptic } from '../platform/android_player';
import './pull_to_refresh.css';

const PULL_THRESHOLD = 64;
const MAX_PULL = 96;
const AXIS_SLOP_PX = 10;
const MODAL_SELECTOR = 'dialog[open], [popover]:popover-open, .ctx-backdrop';

type PullAxis = 'pending' | 'vertical' | 'locked_out';

function classify_pull_axis(delta_x: number, delta_y: number): PullAxis {
  if (Math.hypot(delta_x, delta_y) < AXIS_SLOP_PX) return 'pending';
  if (Math.abs(delta_x) > Math.abs(delta_y)) return 'locked_out';
  return delta_y > 0 ? 'vertical' : 'locked_out';
}

function inside_open_overlay(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(MODAL_SELECTOR) !== null;
}

function PullToRefresh({ on_refresh, children }: { on_refresh: () => void | Promise<void>; children: ReactNode }) {
  const [pull, set_pull] = useState(0);
  const [refreshing, set_refreshing] = useState(false);
  const start = useRef<{ x: number; y: number } | null>(null);
  const axis = useRef<PullAxis>('pending');

  function can_pull(): boolean {
    const main = document.getElementById('main-content');
    return !main || main.scrollTop <= 0;
  }

  function on_touch_start(event: TouchEvent<HTMLDivElement>) {
    if (refreshing || event.touches.length !== 1 || !can_pull() || inside_open_overlay(event.target)) {
      start.current = null;
      axis.current = 'locked_out';
      return;
    }
    const touch = event.touches[0];
    start.current = touch ? { x: touch.clientX, y: touch.clientY } : null;
    axis.current = 'pending';
  }

  function on_touch_move(event: TouchEvent<HTMLDivElement>) {
    if (start.current === null || event.touches.length !== 1 || axis.current === 'locked_out') return;
    const touch = event.touches[0];
    if (!touch) return;
    const delta_x = touch.clientX - start.current.x;
    const delta_y = touch.clientY - start.current.y;
    if (axis.current === 'pending') {
      axis.current = classify_pull_axis(delta_x, delta_y);
      if (axis.current !== 'vertical') return;
    }
    if (delta_y <= 0) {
      set_pull(0);
      return;
    }
    set_pull(Math.min(MAX_PULL, Math.round(delta_y * 0.5)));
  }

  function on_touch_end() {
    if (start.current === null) return;
    start.current = null;
    axis.current = 'pending';
    if (pull >= PULL_THRESHOLD) {
      set_refreshing(true);
      set_pull(0);
      void native_haptic('light');
      Promise.resolve(on_refresh()).finally(() => {
        window.setTimeout(() => set_refreshing(false), 350);
      });
      return;
    }
    set_pull(0);
  }

  return <div className="ptr-wrap" onTouchStart={on_touch_start} onTouchMove={on_touch_move} onTouchEnd={on_touch_end} onTouchCancel={on_touch_end}>
    {(pull > 10 || refreshing) && <div className="ptr-indicator" data-ready={(pull >= PULL_THRESHOLD || refreshing) || undefined} style={{ height: refreshing ? 40 : pull }}>
      <RefreshCw className={refreshing ? 'ptr-spin' : undefined} aria-hidden="true" />
      <span>{refreshing ? 'Refreshing…' : pull >= PULL_THRESHOLD ? 'Release to refresh' : 'Pull to refresh'}</span>
    </div>}
    {children}
  </div>;
}

export { AXIS_SLOP_PX, classify_pull_axis, inside_open_overlay, PULL_THRESHOLD, PullToRefresh, type PullAxis };
