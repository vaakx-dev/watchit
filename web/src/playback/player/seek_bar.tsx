import { useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import type { TimeRange } from '../engine/types';
import type { PlaybackSegment } from '../segments/segments';
import { clock } from './clock';
import type { TimeFormat } from './layout/types';

type Props = {
  time: number;
  duration: number | null;
  buffered: TimeRange[];
  segments?: PlaybackSegment[];
  orientation?: 'horizontal' | 'vertical';
  rail_side?: 'left' | 'right';
  time_format?: TimeFormat;
  interactive?: boolean;
  on_seek: (seconds: number) => void;
  on_drag: (dragging: boolean) => void;
  on_drag_time?: (seconds: number | null) => void;
};

const SMALL_STEP_SECS = 5;
const LARGE_STEP_SECS = 30;
const share = (value: number, duration: number) => `${Math.min(Math.max(value / duration, 0), 1) * 100}%`;
const clamped_tooltip_pos = (value: number, duration: number) => `clamp(28px, ${share(value, duration)}, calc(100% - 28px))`;

export function SeekBar({
  time,
  duration,
  buffered,
  segments = [],
  orientation = 'horizontal',
  rail_side,
  time_format = 'elapsed_total',
  interactive = true,
  on_seek,
  on_drag,
  on_drag_time,
}: Props) {
  const bar = useRef<HTMLDivElement>(null);
  const [hover, set_hover] = useState<number | null>(null);
  const [drag, set_drag] = useState<number | null>(null);
  const length = duration && duration > 0 ? duration : null;
  const vertical = orientation === 'vertical';

  function at(event: PointerEvent) {
    const box = bar.current!.getBoundingClientRect();
    const ratio = vertical
      ? (box.bottom - event.clientY) / Math.max(box.height, 1)
      : (event.clientX - box.left) / Math.max(box.width, 1);
    return Math.min(Math.max(ratio, 0), 1) * (length ?? 0);
  }

  function down(event: PointerEvent<HTMLDivElement>) {
    if (!interactive || !length || event.button !== 0) return;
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
    if (!interactive || !length) return;
    let target: number | null = null;
    if (event.key === 'ArrowLeft' || (vertical && event.key === 'ArrowDown')) target = Math.max(0, time - SMALL_STEP_SECS);
    else if (event.key === 'ArrowRight' || (vertical && event.key === 'ArrowUp')) target = Math.min(length, time + SMALL_STEP_SECS);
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
  const show_split = !vertical && time_format === 'split';
  const show_remaining = !vertical && time_format === 'remaining';

  const slider = <div ref={bar} className="seek-bar" role="slider" tabIndex={interactive ? 0 : -1} aria-label="Seek"
    aria-orientation={orientation} aria-valuemin={0} aria-valuemax={Math.round(length ?? 0)}
    aria-valuenow={Math.round(shown)} aria-valuetext={`${clock(shown)} of ${clock(length ?? 0)}`} aria-disabled={!length || !interactive}
    data-orientation={orientation} data-rail={rail_side}
    onKeyDown={key_down}
    onPointerDown={down} onPointerUp={up} onPointerCancel={() => { set_drag(null); on_drag_time?.(null); on_drag(false); }}
    onPointerMove={event => {
      if (!interactive) return;
      if (length) set_hover(at(event));
      if (drag !== null) {
        const next = at(event);
        set_drag(next);
        on_drag_time?.(next);
      }
    }}
    onPointerLeave={() => set_hover(null)} data-dragging={drag !== null || undefined}>
    <div className="seek-track">
      {length && buffered.map(range => (
        <span key={range.start} className="seek-buffered" style={vertical
          ? { bottom: share(range.start, length), height: share(range.end - range.start, length) }
          : { left: share(range.start, length), width: share(range.end - range.start, length) }} />
      ))}
      {length && segments.map(segment => (
        <span key={`${segment.kind}:${segment.start_secs}`} className="seek-segment" style={vertical
          ? { bottom: share(segment.start_secs, length), height: share(Math.max(0, segment.end_secs - segment.start_secs), length) }
          : { left: share(segment.start_secs, length), width: share(Math.max(0, segment.end_secs - segment.start_secs), length) }} />
      ))}
      {length && hover !== null && hover > shown && (
        <span className="seek-hover" style={vertical
          ? { bottom: share(shown, length), height: share(hover - shown, length) }
          : { left: share(shown, length), width: share(hover - shown, length) }} />
      )}
      {length && (
        <span className="seek-played" style={vertical
          ? { height: share(shown, length) }
          : { width: share(shown, length) }} />
      )}
    </div>
    {length && <span className="seek-thumb" style={vertical ? { bottom: share(shown, length) } : { left: share(shown, length) }} />}
    {length && preview !== null && (
      <span className="seek-tooltip" style={vertical
        ? { bottom: clamped_tooltip_pos(preview, length) }
        : { left: clamped_tooltip_pos(preview, length) }}>{clock(preview)}</span>
    )}
  </div>;

  if (!show_split && !show_remaining) return slider;

  return <div className="seek-row" data-time-format={time_format}>
    {show_split && <span className="seek-edge-time">{clock(shown)}</span>}
    {slider}
    {show_split && <span className="seek-edge-time">{length ? clock(length) : '--:--'}</span>}
    {show_remaining && <span className="seek-edge-time">{length ? clock(Math.max(0, length - shown)) : '--:--'}</span>}
  </div>;
}
