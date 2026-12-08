import { useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import type { TimeRange } from '../engine/types';
import type { PlaybackSegment } from '../segments/segments';
import { clock } from './clock';

type Props = {
  time: number;
  duration: number | null;
  buffered: TimeRange[];
  segments?: PlaybackSegment[];
  on_seek: (seconds: number) => void;
  on_drag: (dragging: boolean) => void;
  on_drag_time?: (seconds: number | null) => void;
};

const SMALL_STEP_SECS = 5;
const LARGE_STEP_SECS = 30;
const share = (value: number, duration: number) => `${Math.min(Math.max(value / duration, 0), 1) * 100}%`;
const clamped_tooltip_left = (value: number, duration: number) => `clamp(32px, ${share(value, duration)}, calc(100% - 32px))`;

export function SeekBar({ time, duration, buffered, segments = [], on_seek, on_drag, on_drag_time }: Props) {
  const bar = useRef<HTMLDivElement>(null);
  const [hover, set_hover] = useState<number | null>(null);
  const [drag, set_drag] = useState<number | null>(null);
  const length = duration && duration > 0 ? duration : null;

  function at(event: PointerEvent) {
    const box = bar.current!.getBoundingClientRect();
    return Math.min(Math.max((event.clientX - box.left) / box.width, 0), 1) * (length ?? 0);
  }

  function down(event: PointerEvent<HTMLDivElement>) {
    if (!length || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const next = at(event);
    set_drag(next);
    on_drag_time?.(next);
    on_drag(true);
  }

  function up(event: PointerEvent<HTMLDivElement>) {
    if (drag === null) return;
    on_seek(at(event));
    set_drag(null);
    on_drag_time?.(null);
    on_drag(false);
  }

  function key_down(event: KeyboardEvent<HTMLDivElement>) {
    if (!length) return;
    let target: number | null = null;
    if (event.key === 'ArrowLeft') target = Math.max(0, time - SMALL_STEP_SECS);
    else if (event.key === 'ArrowRight') target = Math.min(length, time + SMALL_STEP_SECS);
    else if (event.key === 'PageDown') target = Math.max(0, time - LARGE_STEP_SECS);
    else if (event.key === 'PageUp') target = Math.min(length, time + LARGE_STEP_SECS);
    else if (event.key === 'Home') target = 0;
    else if (event.key === 'End') target = length;
    if (target === null) return;
    event.preventDefault();
    event.stopPropagation();
    on_seek(target);
  }

  const shown = drag ?? time;
  const preview = drag ?? hover;
  return <div ref={bar} className="seek-bar" role="slider" tabIndex={0} aria-label="Seek" aria-valuemin={0} aria-valuemax={Math.round(length ?? 0)}
    aria-valuenow={Math.round(shown)} aria-valuetext={`${clock(shown)} of ${clock(length ?? 0)}`} aria-disabled={!length}
    onKeyDown={key_down}
    onPointerDown={down} onPointerUp={up} onPointerCancel={() => { set_drag(null); on_drag_time?.(null); on_drag(false); }}
    onPointerMove={event => { if (length) set_hover(at(event)); if (drag !== null) { const next = at(event); set_drag(next); on_drag_time?.(next); } }}
    onPointerLeave={() => set_hover(null)} data-dragging={drag !== null || undefined}>
    <div className="seek-track">
      {length && buffered.map(range => <span key={range.start} className="seek-buffered" style={{ left: share(range.start, length), width: share(range.end - range.start, length) }} />)}
      {length && segments.map(segment => <span key={`${segment.kind}:${segment.start_secs}`} className="seek-segment" data-kind={segment.kind}
        style={{ left: share(segment.start_secs, length), width: share(Math.max(0, segment.end_secs - segment.start_secs), length) }} />)}
      {length && hover !== null && hover > shown && <span className="seek-hover" style={{ left: share(shown, length), width: share(hover - shown, length) }} />}
      {length && <span className="seek-played" style={{ width: share(shown, length) }} />}
    </div>
    {length && <span className="seek-thumb" style={{ left: share(shown, length) }} />}
    {length && preview !== null && <span className="seek-tooltip" style={{ left: clamped_tooltip_left(preview, length) }}>{clock(preview)}</span>}
  </div>;
}
