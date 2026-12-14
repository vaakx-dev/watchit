import { useCallback, useEffect, useRef, useState, type PointerEvent } from 'react';

export const HIDE_AFTER_MS = 3000;
export const LEAVE_GRACE_MS = 120;

export interface PointerRect {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

export function pointer_enters_rect(point: { x: number; y: number }, rect: PointerRect) {
  return point.y > rect.top + 1
    && point.x >= rect.left
    && point.x <= rect.right
    && point.y <= rect.bottom;
}

export function use_idle(locked: boolean) {
  const [awake, set_awake] = useState(true);
  const [hovering, set_hovering] = useState(false);
  const idle_timer = useRef(0);
  const leave_timer = useRef(0);
  const regions = useRef(new Set<string>());
  const pointer = useRef<{ x: number; y: number } | null>(null);

  const clear_timers = useCallback(() => {
    window.clearTimeout(idle_timer.current);
    idle_timer.current = 0;
    window.clearTimeout(leave_timer.current);
    leave_timer.current = 0;
  }, []);

  const schedule_idle = useCallback(() => {
    window.clearTimeout(idle_timer.current);
    idle_timer.current = window.setTimeout(() => {
      idle_timer.current = 0;
      set_awake(false);
    }, HIDE_AFTER_MS);
  }, []);

  const wake = useCallback(() => {
    clear_timers();
    set_awake(true);
    if (regions.current.size === 0) schedule_idle();
  }, [clear_timers, schedule_idle]);

  const sleep = useCallback(() => {
    clear_timers();
    pointer.current = null;
    set_awake(false);
  }, [clear_timers]);

  const leave_stage = useCallback(() => {
    pointer.current = null;
    if (regions.current.size > 0) return;
    clear_timers();
    leave_timer.current = window.setTimeout(() => {
      leave_timer.current = 0;
      if (regions.current.size === 0) set_awake(false);
    }, LEAVE_GRACE_MS);
  }, [clear_timers]);

  const enter_region = useCallback((name: string) => {
    clear_timers();
    regions.current.add(name);
    set_awake(true);
    set_hovering(true);
  }, [clear_timers]);

  const leave_region = useCallback((name: string) => {
    if (!regions.current.delete(name)) return;
    if (regions.current.size > 0) return;
    set_hovering(false);
    if (leave_timer.current === 0) schedule_idle();
  }, [schedule_idle]);

  const clear_regions = useCallback(() => {
    if (regions.current.size === 0) return;
    regions.current.clear();
    set_hovering(false);
    if (leave_timer.current === 0) schedule_idle();
  }, [schedule_idle]);

  const move = useCallback((event: PointerEvent) => {
    if (event.pointerType === 'touch') return;
    const previous = pointer.current;
    if (previous && event.screenX === previous.x && event.screenY === previous.y) return;
    pointer.current = { x: event.screenX, y: event.screenY };
    wake();
  }, [wake]);

  const region = useCallback((name: string) => ({
    onPointerEnter: (event: PointerEvent) => {
      if (event.pointerType === 'touch') return;
      enter_region(name);
    },
    onPointerLeave: (event: PointerEvent) => {
      if (event.pointerType === 'touch') return;
      leave_region(name);
    },
  }), [enter_region, leave_region]);

  useEffect(() => {
    wake();
    return clear_timers;
  }, [wake, clear_timers]);

  return {
    shown: awake || locked || hovering,
    wake,
    sleep,
    leave_stage,
    move,
    region,
    enter_region,
    leave_region,
    clear_regions,
  };
}
