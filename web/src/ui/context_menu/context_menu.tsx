import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react';
import { X } from 'lucide-react';
import { register_back_handler } from '../../navigation/back_handler';
import { close_open_sheets } from '../sheet/sheet';
import { use_drag_dismiss } from '../sheet/use_drag_dismiss';
import type { ContextMenuItem } from './use_context_menu';
import './context_menu.css';

interface OpenContextMenu {
  title?: string;
  subtitle?: string;
  items: ContextMenuItem[];
  mode: 'floating' | 'sheet';
  x: number;
  y: number;
}

const VIEWPORT_MARGIN = 12;

let active_menu: OpenContextMenu | null = null;
const listeners = new Set<() => void>();

function emit() {
  for (const listener of listeners) listener();
}

function open_context_menu(menu: OpenContextMenu) {
  active_menu = menu;
  emit();
}

function close_context_menu() {
  if (active_menu === null) return;
  active_menu = null;
  emit();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

function clamp_menu_position(
  point: { x: number; y: number },
  menu: { width: number; height: number },
  viewport: { width: number; height: number },
) {
  const max_x = Math.max(VIEWPORT_MARGIN, viewport.width - menu.width - VIEWPORT_MARGIN);
  const max_y = Math.max(VIEWPORT_MARGIN, viewport.height - menu.height - VIEWPORT_MARGIN);
  return {
    left: Math.min(Math.max(point.x, VIEWPORT_MARGIN), max_x),
    top: Math.min(Math.max(point.y, VIEWPORT_MARGIN), max_y),
  };
}

function ContextMenuHost() {
  const menu = useSyncExternalStore(subscribe, () => active_menu, () => null);
  const panel = useRef<HTMLDivElement>(null);
  const drag = use_drag_dismiss(close_context_menu);
  const [coords, set_coords] = useState<{ left: number; top: number } | null>(null);

  useEffect(() => {
    if (!menu) return;
    close_open_sheets();
    const unregister = register_back_handler(() => {
      close_context_menu();
      return true;
    }, 'popover');
    function on_key(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault();
        close_context_menu();
        return;
      }
      if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
      const buttons = Array.from(panel.current?.querySelectorAll<HTMLButtonElement>('button.ctx-item:not(:disabled)') ?? []);
      if (!buttons.length) return;
      event.preventDefault();
      const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      const next = event.key === 'ArrowDown'
        ? (index + 1) % buttons.length
        : (index - 1 + buttons.length) % buttons.length;
      buttons[next]?.focus();
    }
    function on_scroll(event: Event) {
      if (panel.current && event.target instanceof Node && panel.current.contains(event.target)) return;
      close_context_menu();
    }
    window.addEventListener('keydown', on_key);
    window.addEventListener('resize', close_context_menu);
    window.addEventListener('scroll', on_scroll, true);
    window.addEventListener('hashchange', close_context_menu);
    return () => {
      unregister();
      window.removeEventListener('keydown', on_key);
      window.removeEventListener('resize', close_context_menu);
      window.removeEventListener('scroll', on_scroll, true);
      window.removeEventListener('hashchange', close_context_menu);
    };
  }, [menu]);

  useLayoutEffect(() => {
    if (!menu || menu.mode !== 'floating') {
      set_coords(null);
      return;
    }
    const rect = panel.current?.getBoundingClientRect();
    const size = rect ? { width: rect.width, height: rect.height } : { width: 220, height: 220 };
    set_coords(clamp_menu_position({ x: menu.x, y: menu.y }, size, { width: window.innerWidth, height: window.innerHeight }));
  }, [menu]);

  useEffect(() => {
    if (!menu) return;
    panel.current?.querySelector<HTMLButtonElement>('button.ctx-item:not(:disabled)')?.focus({ preventScroll: true });
  }, [menu]);

  if (!menu) return null;

  const style = menu.mode === 'floating' && coords
    ? { left: `${coords.left}px`, top: `${coords.top}px` }
    : menu.mode === 'floating'
      ? { left: `${menu.x}px`, top: `${menu.y}px` }
      : undefined;

  return <div
    className="ctx-backdrop"
    data-mode={menu.mode}
    onPointerDown={event => { if (event.target === event.currentTarget) close_context_menu(); }}
    onContextMenu={event => {
      event.preventDefault();
      if (event.target === event.currentTarget) close_context_menu();
    }}
  >
    <div ref={panel} className="ctx-panel" role="menu" aria-label={menu.title ?? 'Actions'} data-mode={menu.mode} style={style}>
      {menu.mode === 'sheet' && <div className="ctx-grab" {...drag}><span className="ctx-handle" aria-hidden="true" /></div>}
      {(menu.title || menu.mode === 'sheet') && (
        <header className="ctx-head" {...(menu.mode === 'sheet' ? drag : {})}>
          <div className="ctx-head-copy">
            {menu.title && <h2>{menu.title}</h2>}
            {menu.subtitle && <p>{menu.subtitle}</p>}
          </div>
          {menu.mode === 'sheet' && (
            <button type="button" className="icon-button small ghost" aria-label="Close" onClick={close_context_menu}><X /></button>
          )}
        </header>
      )}
      <div className="ctx-list">
        {menu.items.map(item => (
          <div key={item.id}>
            {item.divider_before && <hr className="ctx-divider" />}
            <button
              type="button"
              role="menuitem"
              className="ctx-item"
              data-danger={item.danger || undefined}
              disabled={item.disabled}
              onClick={() => {
                close_context_menu();
                void item.on_select();
              }}
            >
              {item.icon && <span className="ctx-icon" aria-hidden="true">{item.icon}</span>}
              <span>{item.label}</span>
            </button>
          </div>
        ))}
      </div>
    </div>
  </div>;
}

export {
  clamp_menu_position,
  ContextMenuHost,
  open_context_menu,
};
