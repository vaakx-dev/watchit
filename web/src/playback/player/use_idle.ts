import { useCallback, useEffect, useRef, useState, type PointerEvent } from 'react';

const HIDE_AFTER_MS = 3000;

export function use_idle(locked: boolean) {
  const [awake, set_awake] = useState(true);
  const [hovering, set_hovering] = useState(false);
  const timer = useRef(0);
  const pointer = useRef<{ x: number; y: number } | null>(null);

  const wake = useCallback(() => {
    set_awake(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => set_awake(false), HIDE_AFTER_MS);
  }, []);

  const sleep = useCallback(() => {
    window.clearTimeout(timer.current);
    set_awake(false);
  }, []);

  const move = useCallback((event: PointerEvent) => {
    if (event.pointerType === 'touch') return;
    const previous = pointer.current;
    if (previous && event.screenX === previous.x && event.screenY === previous.y) return;
    pointer.current = { x: event.screenX, y: event.screenY };
    wake();
  }, [wake]);

  const enter = useCallback((event: PointerEvent) => {
    if (event.pointerType === 'touch') return;
    set_hovering(true);
  }, []);

  const leave = useCallback((event: PointerEvent) => {
    if (event.pointerType === 'touch') return;
    set_hovering(false);
  }, []);

  useEffect(() => {
    wake();
    return () => window.clearTimeout(timer.current);
  }, [wake]);

  return { shown: awake || locked || hovering, wake, sleep, move, enter, leave, hover: set_hovering };
}
