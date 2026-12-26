import { useCallback, useRef, useSyncExternalStore, type Dispatch, type SetStateAction } from 'react';
import {
  compute_anchor_scroll,
  create_scroll_history,
  type NavigationEntry,
  type ScrollAnchor,
  type ScrollSnapshot,
} from './scroll_history';

const HISTORY_STATE_KEY = '__watchit_nav_id';
const ANCHOR_SELECTOR = 'a.card-link[href^="#/"], a[href^="#/title/"], a[href^="#/watch/"], a[href^="#/downloads/"], a[href^="#/settings/"]';
const SCROLL_KEYS = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' ']);
const SETTLE_MS = 350;
const ANCHOR_WAIT_MS = 1200;
const MAX_RESTORE_MS = 5000;
const POSITION_TOLERANCE_PX = 2;

interface RestoreController {
  cancel: () => void;
  has_reached: () => boolean;
}

const session_prefix = `nav-${Math.random().toString(36).slice(2, 8)}`;
const history_store = create_scroll_history(session_prefix);
const entry_listeners = new Set<() => void>();
const state_listeners = new Map<string, Set<() => void>>();
const UNSET = Symbol('unset');

let listeners_installed = false;
let last_hash = '';
let active_restore: RestoreController | null = null;

function scroll_container(): HTMLElement | null {
  return typeof document === 'undefined' ? null : document.getElementById('main-content');
}

function read_history_entry_id(): string | null {
  if (typeof window === 'undefined') return null;
  const state = window.history.state as Record<string, unknown> | null;
  const value = state?.[HISTORY_STATE_KEY];
  return typeof value === 'string' && value.length > 0 ? value : null;
}

function write_history_entry_id(id: string) {
  if (typeof window === 'undefined') return;
  const state = window.history.state as Record<string, unknown> | null;
  const next = state && typeof state === 'object' ? { ...state, [HISTORY_STATE_KEY]: id } : { [HISTORY_STATE_KEY]: id };
  try {
    window.history.replaceState(next, '');
  } catch {
    undefined;
  }
}

function find_visible_anchor(container: HTMLElement): ScrollAnchor | null {
  if (container.scrollTop <= 0) return null;
  const container_rect = container.getBoundingClientRect();
  const candidates = container.querySelectorAll<HTMLAnchorElement>(ANCHOR_SELECTOR);
  for (const link of candidates) {
    const href = link.getAttribute('href');
    if (!href) continue;
    const rect = link.getBoundingClientRect();
    if (rect.height <= 0) continue;
    if (rect.bottom > container_rect.top + 8 && rect.top < container_rect.bottom) {
      return { href, offset_top: Math.round(rect.top - container_rect.top) };
    }
  }
  return null;
}

function capture_scroll_snapshot(): ScrollSnapshot | null {
  const container = scroll_container();
  if (!container) return null;
  return {
    top: container.scrollTop,
    anchor: find_visible_anchor(container),
  };
}

function cancel_active_restore() {
  if (!active_restore) return;
  const controller = active_restore;
  active_restore = null;
  controller.cancel();
}

function save_outgoing_scroll() {
  const current = history_store.current();
  if (!current.id) return;
  if (active_restore && !active_restore.has_reached()) return;
  const snapshot = capture_scroll_snapshot();
  if (!snapshot) return;
  history_store.save_scroll(current.id, snapshot);
}

function notify_entry_listeners() {
  for (const listener of entry_listeners) listener();
}

function sync_navigation_entry(): NavigationEntry {
  if (typeof window === 'undefined') return history_store.current();
  const existing_id = read_history_entry_id();
  const current = history_store.current();
  const replaced = Boolean(current.id && existing_id === current.id && window.location.hash !== last_hash);
  if (current.id && existing_id === current.id && !replaced) {
    return current;
  }
  if (current.id && !replaced) {
    save_outgoing_scroll();
  }
  cancel_active_restore();
  const next = history_store.enter(existing_id);
  last_hash = window.location.hash;
  if (existing_id !== next.id) {
    write_history_entry_id(next.id);
  }
  notify_entry_listeners();
  return next;
}

function ensure_navigation_listeners() {
  if (listeners_installed || typeof window === 'undefined') return;
  listeners_installed = true;
  if ('scrollRestoration' in window.history) {
    window.history.scrollRestoration = 'manual';
  }
  sync_navigation_entry();
  window.addEventListener('popstate', sync_navigation_entry);
  window.addEventListener('hashchange', sync_navigation_entry);
}

function current_navigation_entry(): NavigationEntry {
  ensure_navigation_listeners();
  return history_store.current();
}

function subscribe_navigation_entry(listener: () => void): () => void {
  ensure_navigation_listeners();
  entry_listeners.add(listener);
  return () => {
    entry_listeners.delete(listener);
  };
}

function use_navigation_entry(): NavigationEntry {
  return useSyncExternalStore(subscribe_navigation_entry, current_navigation_entry, current_navigation_entry);
}

function find_anchor_element(container: HTMLElement, href: string): HTMLElement | null {
  const escaped = typeof CSS !== 'undefined' && typeof CSS.escape === 'function' ? CSS.escape(href) : href.replace(/"/g, '\\"');
  return container.querySelector<HTMLElement>(`a[href="${escaped}"]`);
}

function restore_navigation_scroll(entry: NavigationEntry): () => void {
  ensure_navigation_listeners();
  cancel_active_restore();
  const container = scroll_container();
  if (!container) return () => undefined;

  if (entry.kind === 'fresh') {
    container.scrollTo(0, 0);
    return () => undefined;
  }

  const saved = history_store.load_scroll(entry.id);
  if (!saved || saved.top <= 0) {
    container.scrollTo(0, 0);
    return () => undefined;
  }

  const host: HTMLElement = container;
  const snapshot: ScrollSnapshot = saved;

  let canceled = false;
  let reached = false;
  let frame_id: number | null = null;
  let settle_timer: ReturnType<typeof setTimeout> | null = null;
  let observed_child: Element | null = null;

  function schedule_settle(delay_ms: number) {
    if (settle_timer !== null) clearTimeout(settle_timer);
    settle_timer = setTimeout(() => {
      cancel();
    }, delay_ms);
  }

  function apply() {
    if (canceled) return;
    const element = scroll_container();
    if (!element) return;
    const max_scroll = Math.max(0, element.scrollHeight - element.clientHeight);
    let anchor_locked = false;

    if (snapshot.anchor) {
      const anchor_element = find_anchor_element(element, snapshot.anchor.href);
      if (anchor_element) {
        const anchor_rect = anchor_element.getBoundingClientRect();
        if (anchor_rect.height > 0) {
          const container_rect = element.getBoundingClientRect();
          const desired = compute_anchor_scroll(
            element.scrollTop,
            anchor_rect.top,
            container_rect.top,
            snapshot.anchor.offset_top,
          );
          if (Math.abs(element.scrollTop - desired) > 1) {
            element.scrollTop = desired;
          }
          if (Math.abs(element.scrollTop - desired) <= POSITION_TOLERANCE_PX) {
            anchor_locked = true;
            reached = true;
            schedule_settle(SETTLE_MS);
          }
        }
      }
    }

    if (!anchor_locked) {
      const target = Math.min(snapshot.top, max_scroll);
      if (Math.abs(element.scrollTop - target) > 1) {
        element.scrollTop = target;
      }
      if (max_scroll >= snapshot.top - POSITION_TOLERANCE_PX && Math.abs(element.scrollTop - snapshot.top) <= POSITION_TOLERANCE_PX) {
        reached = true;
        schedule_settle(snapshot.anchor ? ANCHOR_WAIT_MS : SETTLE_MS);
      }
    }
  }

  function schedule_apply() {
    if (canceled || frame_id !== null) return;
    frame_id = window.requestAnimationFrame(() => {
      frame_id = null;
      apply();
    });
  }

  function sync_resize_target() {
    if (!resize_observer) return;
    const next_child = host.firstElementChild;
    if (next_child === observed_child) return;
    if (observed_child) resize_observer.unobserve(observed_child);
    observed_child = next_child;
    if (observed_child) resize_observer.observe(observed_child);
  }

  const mutation_observer = typeof MutationObserver !== 'undefined'
    ? new MutationObserver(() => {
        sync_resize_target();
        schedule_apply();
      })
    : null;

  const resize_observer = typeof ResizeObserver !== 'undefined'
    ? new ResizeObserver(() => {
        schedule_apply();
      })
    : null;

  function on_user_intent() {
    cancel();
  }

  function on_keydown(event: KeyboardEvent) {
    if (SCROLL_KEYS.has(event.key)) cancel();
  }

  const hard_cap_timer = setTimeout(() => {
    cancel();
  }, MAX_RESTORE_MS);

  function cancel() {
    if (canceled) return;
    canceled = true;
    if (frame_id !== null) {
      window.cancelAnimationFrame(frame_id);
      frame_id = null;
    }
    if (settle_timer !== null) {
      clearTimeout(settle_timer);
      settle_timer = null;
    }
    clearTimeout(hard_cap_timer);
    mutation_observer?.disconnect();
    resize_observer?.disconnect();
    host.removeEventListener('wheel', on_user_intent);
    host.removeEventListener('touchstart', on_user_intent);
    host.removeEventListener('pointerdown', on_user_intent);
    window.removeEventListener('keydown', on_keydown);
    if (active_restore === controller) active_restore = null;
  }

  const controller: RestoreController = {
    cancel,
    has_reached: () => reached,
  };
  active_restore = controller;

  host.addEventListener('wheel', on_user_intent, { passive: true });
  host.addEventListener('touchstart', on_user_intent, { passive: true });
  host.addEventListener('pointerdown', on_user_intent, { passive: true });
  window.addEventListener('keydown', on_keydown);
  mutation_observer?.observe(host, { childList: true, subtree: true });
  resize_observer?.observe(host);
  sync_resize_target();

  apply();
  schedule_apply();

  return cancel;
}

function subscribe_entry_state(key: string, listener: () => void): () => void {
  ensure_navigation_listeners();
  entry_listeners.add(listener);
  let listeners = state_listeners.get(key);
  if (!listeners) {
    listeners = new Set();
    state_listeners.set(key, listeners);
  }
  listeners.add(listener);
  return () => {
    entry_listeners.delete(listener);
    const current = state_listeners.get(key);
    if (!current) return;
    current.delete(listener);
    if (current.size === 0) state_listeners.delete(key);
  };
}

function notify_state_listeners(key: string) {
  const listeners = state_listeners.get(key);
  if (!listeners) return;
  for (const listener of listeners) listener();
}

function use_entry_state<T>(key: string, initial: T): [T, Dispatch<SetStateAction<T>>] {
  const initial_ref = useRef(initial);
  initial_ref.current = initial;

  const subscribe = useCallback(
    (listener: () => void) => subscribe_entry_state(key, listener),
    [key],
  );

  const snapshot = useSyncExternalStore<T | typeof UNSET>(
    subscribe,
    () => history_store.read_view_state<T, typeof UNSET>(current_navigation_entry().id, key, UNSET),
    () => UNSET,
  );

  const value = snapshot === UNSET ? initial : snapshot;

  const update = useCallback<Dispatch<SetStateAction<T>>>(next => {
    const entry_id = current_navigation_entry().id;
    const saved = history_store.read_view_state<T, typeof UNSET>(entry_id, key, UNSET);
    const previous = saved === UNSET ? initial_ref.current : saved;
    const resolved = typeof next === 'function' ? (next as (prev: T) => T)(previous) : next;
    if (saved !== UNSET && Object.is(saved, resolved)) return;
    history_store.save_view_state(entry_id, key, resolved);
    notify_state_listeners(key);
  }, [key]);

  return [value, update];
}

export {
  create_scroll_history,
  current_navigation_entry,
  ensure_navigation_listeners,
  restore_navigation_scroll,
  sync_navigation_entry,
  use_entry_state,
  use_navigation_entry,
};
