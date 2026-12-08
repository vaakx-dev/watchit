import { useRef, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { native_haptic } from '../../platform/android_player';
import { open_context_menu } from './context_menu';

interface ContextMenuItem {
  id: string;
  label: string;
  icon?: ReactNode;
  danger?: boolean;
  disabled?: boolean;
  divider_before?: boolean;
  on_select: () => void | Promise<void>;
}

interface ContextMenuConfig {
  title?: string;
  subtitle?: string;
  items: ContextMenuItem[];
}

const LONG_PRESS_MS = 450;
const MOVE_SLOP_PX = 10;

function use_context_menu(build: () => ContextMenuConfig | null) {
  const timer = useRef<number | undefined>(undefined);
  const start = useRef({ x: 0, y: 0 });
  const fired = useRef(false);

  function cancel() {
    if (timer.current !== undefined) {
      window.clearTimeout(timer.current);
      timer.current = undefined;
    }
  }

  return {
    onContextMenu(event: MouseEvent<HTMLElement>) {
      if (timer.current !== undefined || fired.current) {
        event.preventDefault();
        return;
      }
      const config = build();
      if (!config || !config.items.length) return;
      event.preventDefault();
      event.stopPropagation();
      open_context_menu({ ...config, mode: 'floating', x: event.clientX, y: event.clientY });
    },
    onPointerDown(event: PointerEvent<HTMLElement>) {
      if (event.pointerType === 'mouse') return;
      cancel();
      fired.current = false;
      const point = { x: event.clientX, y: event.clientY };
      start.current = point;
      timer.current = window.setTimeout(() => {
        timer.current = undefined;
        const config = build();
        if (!config || !config.items.length) return;
        fired.current = true;
        void native_haptic('long_press');
        navigator.vibrate?.(10);
        open_context_menu({ ...config, mode: 'sheet', x: point.x, y: point.y });
      }, LONG_PRESS_MS);
    },
    onPointerMove(event: PointerEvent<HTMLElement>) {
      if (timer.current !== undefined && Math.hypot(event.clientX - start.current.x, event.clientY - start.current.y) > MOVE_SLOP_PX) {
        cancel();
      }
    },
    onPointerUp: cancel,
    onPointerCancel: cancel,
    onClickCapture(event: MouseEvent<HTMLElement>) {
      if (!fired.current) return;
      fired.current = false;
      event.preventDefault();
      event.stopPropagation();
    },
  };
}

export { use_context_menu, type ContextMenuConfig, type ContextMenuItem };
