import { useEffect, useRef } from 'react';
import { typing } from '../../ui/typing';
import { PLAYBACK_SPEEDS } from '../engine/subtitle_offset';
import type { SettingsMenuPage } from './settings_menu';

const SEEK_SECONDS = 10;
const SHORT_SEEK_SECONDS = 3;
const VOLUME_STEP = 5;
const SUBTITLE_OFFSET_STEP = 0.25;

export type ShortcutActions = {
  toggle_play: () => void;
  seek_by: (seconds: number) => void;
  seek_to: (fraction: number) => void;
  volume_by: (step: number) => void;
  toggle_mute: () => void;
  toggle_fullscreen: () => void;
  toggle_pip?: () => void;
  step_speed?: (direction: -1 | 1) => void;
  nudge_subtitle?: (delta: number) => void;
  toggle_stats: () => void;
  toggle_shortcuts?: () => void;
  toggle_editor?: () => void;
  open_menu: (menu: Exclude<SettingsMenuPage, 'main'>) => void;
  toggle_subtitles: () => void;
  next: (() => void) | null;
  escape: () => void;
  activity: () => void;
};

function next_speed_step(current: number, direction: -1 | 1): number {
  const index = PLAYBACK_SPEEDS.findIndex(rate => Math.abs(rate - current) < 0.01);
  if (index === -1) return direction > 0 ? 1.25 : 0.75;
  const target = Math.min(Math.max(index + direction, 0), PLAYBACK_SPEEDS.length - 1);
  return PLAYBACK_SPEEDS[target] ?? current;
}

function pressing(target: EventTarget | null, key: string) {
  return (key === ' ' || key === 'Enter') && target instanceof HTMLElement && target.closest('button, a, [role="menuitemradio"]') !== null;
}

function dispatch_shortcut(event: Pick<KeyboardEvent, 'key' | 'shiftKey'>, actions: ShortcutActions) {
  const key = event.key;
  if (key === 'F10' && event.shiftKey) return actions.open_menu('advanced');
  if (key === 'i' || key === 'I') return actions.toggle_stats();
  if (key === 'Escape') return actions.escape();
  if (key === '?') return actions.toggle_shortcuts ? actions.toggle_shortcuts() : 'unhandled';
  if (key === ' ' || key === 'k' || key === 'K') return actions.toggle_play();
  if (key === 'j' || key === 'J') return actions.seek_by(-SEEK_SECONDS);
  if (key === 'l' || key === 'L') return actions.seek_by(SEEK_SECONDS);
  if (key === 'ArrowLeft' || key === 'ArrowRight') return actions.seek_by((key === 'ArrowLeft' ? -1 : 1) * (event.shiftKey ? SHORT_SEEK_SECONDS : SEEK_SECONDS));
  if (key === 'ArrowUp' || key === 'ArrowDown') return actions.volume_by(key === 'ArrowUp' ? VOLUME_STEP : -VOLUME_STEP);
  if (key === 'm' || key === 'M') return actions.toggle_mute();
  if (key === 'f' || key === 'F' || key === 'F11') return actions.toggle_fullscreen();
  if ((key === 'p' || key === 'P') && actions.toggle_pip) return actions.toggle_pip();
  if (key === '<' && actions.step_speed) return actions.step_speed(-1);
  if (key === '>' && actions.step_speed) return actions.step_speed(1);
  if (key === '[' && actions.nudge_subtitle) return actions.nudge_subtitle(-SUBTITLE_OFFSET_STEP);
  if (key === ']' && actions.nudge_subtitle) return actions.nudge_subtitle(SUBTITLE_OFFSET_STEP);
  if ((key === 'e' || key === 'E') && event.shiftKey && actions.toggle_editor) return actions.toggle_editor();
  if ((key === 'n' || key === 'N') && event.shiftKey && actions.next) return actions.next();
  if (key === 's' || key === 'S') return actions.open_menu('subtitles');
  if (key === 'a' || key === 'A') return actions.open_menu('audio');
  if (key === 'c' || key === 'C') return actions.toggle_subtitles();
  if (/^[0-9]$/.test(key)) return actions.seek_to(Number(key) / 10);
  return 'unhandled';
}

interface ShortcutOptions {
  disabled?: boolean;
}

function use_shortcuts(actions: ShortcutActions, options?: ShortcutOptions) {
  const current = useRef(actions);
  current.current = actions;
  const disabled = useRef(Boolean(options?.disabled));
  disabled.current = Boolean(options?.disabled);

  useEffect(() => {
    function down(event: KeyboardEvent) {
      if (disabled.current) return;
      if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey || typing(event.target) || pressing(event.target, event.key)) return;
      current.current.activity();
      if (dispatch_shortcut(event, current.current) === 'unhandled') return;
      event.preventDefault();
    }
    document.addEventListener('keydown', down);
    return () => document.removeEventListener('keydown', down);
  }, []);
}

export { next_speed_step, use_shortcuts, type ShortcutOptions };
