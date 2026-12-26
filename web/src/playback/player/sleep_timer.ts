import { useCallback, useEffect, useRef, useState } from 'react';

type SleepMode = 'off' | 'episode' | 15 | 30 | 60;

const SLEEP_OPTIONS: readonly { mode: SleepMode; label: string }[] = [
  { mode: 'off', label: 'Off' },
  { mode: 'episode', label: 'End of episode' },
  { mode: 15, label: '15 minutes' },
  { mode: 30, label: '30 minutes' },
  { mode: 60, label: '60 minutes' },
];

function sleep_mode_label(mode: SleepMode): string {
  return SLEEP_OPTIONS.find(item => item.mode === mode)?.label ?? 'Off';
}

function format_sleep_remaining(seconds: number): string {
  const clamped = Math.max(0, Math.ceil(seconds));
  const mins = Math.floor(clamped / 60);
  const secs = clamped % 60;
  return `${mins}:${secs.toString().padStart(2, '0')}`;
}

function sleep_badge_text(mode: SleepMode, remaining_secs: number | null): string | null {
  if (mode === 'off') return null;
  if (mode === 'episode') return 'End of ep';
  return remaining_secs !== null ? format_sleep_remaining(remaining_secs) : `${mode}m`;
}

function use_sleep_timer(ended: boolean, on_expire: () => void) {
  const [mode, set_mode_state] = useState<SleepMode>('off');
  const [remaining_secs, set_remaining_secs] = useState<number | null>(null);
  const [reset_count, set_reset_count] = useState(0);
  const expire_ref = useRef(on_expire);
  expire_ref.current = on_expire;

  const set_mode = useCallback((next: SleepMode) => {
    set_mode_state(next);
    set_remaining_secs(typeof next === 'number' ? next * 60 : null);
    set_reset_count(count => count + 1);
  }, []);

  useEffect(() => {
    if (typeof mode !== 'number') return;
    const deadline = Date.now() + mode * 60 * 1000;
    const interval = window.setInterval(() => {
      const left = Math.max(0, Math.ceil((deadline - Date.now()) / 1000));
      set_remaining_secs(left);
      if (left <= 0) {
        window.clearInterval(interval);
        set_mode_state('off');
        set_remaining_secs(null);
        expire_ref.current();
      }
    }, 1000);
    return () => window.clearInterval(interval);
  }, [mode, reset_count]);

  useEffect(() => {
    if (mode !== 'episode' || !ended) return;
    set_mode_state('off');
    set_remaining_secs(null);
    expire_ref.current();
  }, [ended, mode]);

  return {
    mode,
    remaining_secs,
    badge: sleep_badge_text(mode, remaining_secs),
    set_mode,
  };
}

export {
  format_sleep_remaining,
  SLEEP_OPTIONS,
  sleep_badge_text,
  sleep_mode_label,
  use_sleep_timer,
  type SleepMode,
};
