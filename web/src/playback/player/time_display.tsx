import { useEffect, useState } from 'react';
import { clock } from './clock';
import type { TimeFormat } from './layout/types';
import { set_remaining_time, use_remaining_time } from './remaining_time';

interface TimeDisplayProps {
  time: number;
  duration: number | null;
  time_format?: TimeFormat;
  interactive?: boolean;
}

export function TimeDisplay({
  time,
  duration,
  time_format = 'elapsed_total',
  interactive = true,
}: TimeDisplayProps) {
  const remaining_pref = use_remaining_time();
  const [remaining_toggled, set_remaining_toggled] = useState(false);

  useEffect(() => {
    set_remaining_toggled(false);
  }, [time_format]);

  const has_duration = Boolean(duration && duration > 0);
  const safe_remaining = has_duration ? Math.max(0, duration! - time) : 0;
  const show_remaining = time_format === 'remaining'
    ? !remaining_toggled
    : remaining_pref;

  function handle_click() {
    if (!interactive || !has_duration) return;
    if (time_format === 'remaining') {
      set_remaining_toggled(prev => !prev);
      return;
    }
    set_remaining_time(!remaining_pref);
  }

  const primary_text = has_duration && show_remaining
    ? `-${clock(safe_remaining)}`
    : clock(time);

  return <button
    type="button"
    className="time-display"
    data-time-format={time_format}
    onClick={handle_click}
    disabled={!has_duration}
    tabIndex={interactive ? undefined : -1}
    aria-label={show_remaining ? 'Showing time left. Show elapsed time' : 'Showing elapsed time. Show time left'}
  >
    <span className="time-current">{primary_text}</span>
    {time_format !== 'remaining' && <>
      <span className="time-separator">{time_format === 'split' ? ' · ' : ' / '}</span>
      <span>{has_duration ? clock(duration!) : '--:--'}</span>
    </>}
  </button>;
}
