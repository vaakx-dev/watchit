import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

type Area = { x: number; y: number; width: number; height: number };
export type SnapPointer = 'hover' | 'press' | 'leave';

function place(area: Area | null) {
  void invoke('maximize_button_area', { area }).catch((cause: unknown) => console.error('title bar', cause));
}

function measure(button: HTMLElement): Area {
  const rect = button.getBoundingClientRect();
  const scale = window.devicePixelRatio;
  return { x: rect.left * scale, y: rect.top * scale, width: rect.width * scale, height: rect.height * scale };
}

export function use_snap_button(
  button: RefObject<HTMLElement | null>,
  active: boolean,
  on_pointer?: (pointer: SnapPointer) => void,
) {
  const [pointer, set_pointer] = useState<SnapPointer>('leave');
  const active_ref = useRef(active);
  active_ref.current = active;
  const callback_ref = useRef(on_pointer);
  callback_ref.current = on_pointer;
  const last_pointer = useRef<SnapPointer>('leave');

  const report = useCallback((next: SnapPointer) => {
    if (last_pointer.current === next) return;
    last_pointer.current = next;
    set_pointer(next);
    callback_ref.current?.(next);
  }, []);

  useEffect(() => {
    const unlisten = listen<SnapPointer>('maximize-button', event => {
      report(active_ref.current ? event.payload : 'leave');
    });
    return () => { void unlisten.then(stop => stop()); };
  }, [report]);

  useEffect(() => {
    const element = button.current;
    if (!active || !element) {
      report('leave');
      return;
    }
    const update = () => place(measure(element));
    const observer = new ResizeObserver(update);
    observer.observe(element);
    observer.observe(document.documentElement);
    update();
    return () => {
      observer.disconnect();
      place(null);
      report('leave');
    };
  }, [button, active, report]);

  return pointer;
}
