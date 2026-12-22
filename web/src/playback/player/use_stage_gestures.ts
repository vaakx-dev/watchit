import { useRef, useState } from 'react';
import {
  native_get_brightness,
  native_get_volume,
  native_haptic,
  native_set_brightness,
  native_set_volume,
  type ResizeMode,
} from '../../platform/android_player';
import { IS_ANDROID_TAURI } from '../../platform/platform';
import type { Engine } from '../engine/types';
import { use_surface_clicks } from './use_surface_clicks';

const HOLD_SPEED = 2;

interface UseStageGesturesOptions {
  locked: boolean;
  tv: boolean;
  paused: boolean;
  time: number;
  duration: number | null;
  preferred_speed: number;
  engine: Engine | null;
  on_locked_tap: () => void;
  on_toggle_play: () => void;
  on_toggle_fullscreen: () => void;
  on_toggle_controls: () => void;
  on_seek: (seconds: number) => void;
  on_resize: (mode: ResizeMode) => void;
}

function use_stage_gestures(options: UseStageGesturesOptions) {
  const {
    locked,
    tv,
    paused,
    time,
    duration,
    preferred_speed,
    engine,
    on_locked_tap,
    on_toggle_play,
    on_toggle_fullscreen,
    on_toggle_controls,
    on_seek,
    on_resize,
  } = options;

  const [bezel, set_bezel] = useState<{ paused: boolean; count: number } | null>(null);
  const [seek_ripple, set_seek_ripple] = useState<{ zone: 'left' | 'right'; delta: number; count: number } | null>(null);
  const [holding_speed, set_holding_speed] = useState(false);
  const [osd, set_osd] = useState<{ kind: 'brightness' | 'volume'; level: number } | null>(null);
  const [scrub, set_scrub] = useState<{ delta: number; target: number } | null>(null);

  const drag_base = useRef(0.5);
  const scrub_base = useRef(0);
  const scrub_target = useRef(0);

  const toggle_play_with_bezel = () => {
    set_bezel(current => ({ paused: !paused, count: (current?.count ?? 0) + 1 }));
    on_toggle_play();
  };

  const clicks = use_surface_clicks({
    locked,
    vertical_gestures: IS_ANDROID_TAURI && !tv,
    horizontal_scrub: true,
    on_locked_tap,
    on_click: toggle_play_with_bezel,
    on_double_click: on_toggle_fullscreen,
    on_tap_toggle_controls: on_toggle_controls,
    on_double_tap_seek: (delta, zone, total) => {
      void native_haptic('light');
      on_seek(time + delta);
      set_seek_ripple(current => ({ zone, delta: total, count: (current?.count ?? 0) + 1 }));
    },
    on_hold_speed_start: () => {
      if (paused) return;
      void native_haptic('medium');
      set_holding_speed(true);
      engine?.set_speed(HOLD_SPEED);
    },
    on_hold_speed_end: () => {
      set_holding_speed(false);
      engine?.set_speed(preferred_speed);
    },
    on_horizontal_drag_start: () => {
      scrub_base.current = time;
      scrub_target.current = time;
      set_scrub({ delta: 0, target: time });
    },
    on_horizontal_drag_delta: delta => {
      const target = Math.min(Math.max(scrub_base.current + delta, 0), duration ?? scrub_base.current + delta);
      scrub_target.current = target;
      set_scrub({ delta: Math.round(target - scrub_base.current), target });
    },
    on_horizontal_drag_end: commit => {
      const target = scrub_target.current;
      set_scrub(null);
      if (commit && Math.abs(target - scrub_base.current) >= 1) {
        void native_haptic('light');
        on_seek(target);
      }
    },
    on_vertical_drag_start: side => {
      const loader = side === 'left' ? native_get_brightness() : native_get_volume();
      void loader.then(level => {
        drag_base.current = level;
        set_osd({ kind: side === 'left' ? 'brightness' : 'volume', level });
      });
    },
    on_vertical_drag_delta: (side, delta) => {
      const level = Math.min(Math.max(drag_base.current + delta, 0), 1);
      if (side === 'left') {
        void native_set_brightness(level);
        set_osd({ kind: 'brightness', level });
      } else {
        void native_set_volume(level);
        set_osd({ kind: 'volume', level });
      }
    },
    on_vertical_drag_end: () => set_osd(null),
    on_pinch_resize: mode => {
      void native_haptic('light');
      on_resize(mode);
    },
  });

  return {
    clicks,
    bezel,
    seek_ripple,
    holding_speed,
    osd,
    scrub,
    toggle_play_with_bezel,
  };
}

export { HOLD_SPEED, use_stage_gestures };
