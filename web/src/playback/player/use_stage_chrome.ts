import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  is_tv,
  native_haptic,
  native_player_set_controls_visible,
  native_set_orientation_lock,
} from '../../platform/android_player';
import { set_always_on_top } from '../../platform/desktop_bridge';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import { is_touch_player } from './layout_controls';

function use_transparent_window(active: boolean) {
  useEffect(() => {
    if (!active) return;
    document.documentElement.classList.add('mpv-layer');
    return () => document.documentElement.classList.remove('mpv-layer');
  }, [active]);
}

function use_stage_chrome() {
  const [tv, set_tv] = useState(false);
  const [locked, set_locked] = useState(false);
  const [unlock_hint, set_unlock_hint] = useState(false);
  const [orientation_locked, set_orientation_locked] = useState(false);
  const [always_on_top, set_always_on_top_state] = useState(false);
  const unlock_timer = useRef(0);

  const touch = useMemo(() => is_touch_player(tv), [tv]);

  useEffect(() => {
    if (!IS_ANDROID_TAURI) return;
    let active = true;
    void is_tv().then(value => { if (active) set_tv(value); });
    return () => { active = false; };
  }, []);

  useEffect(() => () => {
    window.clearTimeout(unlock_timer.current);
    if (IS_ANDROID_TAURI) {
      void native_set_orientation_lock(false);
      void native_player_set_controls_visible(false);
    }
    if (IS_DESKTOP) void set_always_on_top(false);
  }, []);

  const reveal_unlock_hint = useCallback(() => {
    set_unlock_hint(true);
    window.clearTimeout(unlock_timer.current);
    unlock_timer.current = window.setTimeout(() => set_unlock_hint(false), 2600);
  }, []);

  const lock_screen = useCallback(() => {
    void native_haptic('medium');
    set_locked(true);
    reveal_unlock_hint();
  }, [reveal_unlock_hint]);

  const unlock_screen = useCallback(() => {
    void native_haptic('medium');
    set_locked(false);
    set_unlock_hint(false);
  }, []);

  const toggle_orientation_lock = useCallback(() => {
    const next_locked = !orientation_locked;
    set_orientation_locked(next_locked);
    void native_set_orientation_lock(next_locked);
  }, [orientation_locked]);

  const toggle_always_on_top = useCallback(() => {
    const next_value = !always_on_top;
    set_always_on_top_state(next_value);
    void set_always_on_top(next_value);
  }, [always_on_top]);

  return {
    tv,
    touch,
    locked,
    unlock_hint,
    orientation_locked,
    always_on_top,
    reveal_unlock_hint,
    lock_screen,
    unlock_screen,
    toggle_orientation_lock,
    toggle_always_on_top,
  };
}

export { use_stage_chrome, use_transparent_window };
