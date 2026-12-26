import { useSyncExternalStore } from 'react';

interface ToastAction {
  label: string;
  on_click: () => void | Promise<void>;
}

interface ToastItem {
  id: number;
  message: string;
  tone: 'default' | 'error';
  action?: ToastAction;
}

interface ToastOptions {
  message: string;
  tone?: 'default' | 'error';
  action?: ToastAction;
  duration_ms?: number;
}

const DEFAULT_DURATION_MS = 5000;
const MAX_TOASTS = 3;

function create_toast_store() {
  let next_id = 1;
  let items: ToastItem[] = [];
  const timers = new Map<number, ReturnType<typeof setTimeout>>();
  const listeners = new Set<() => void>();

  function emit() {
    for (const listener of listeners) listener();
  }

  function clear_timer(id: number) {
    const timer = timers.get(id);
    if (timer === undefined) return;
    clearTimeout(timer);
    timers.delete(id);
  }

  function dismiss(id: number) {
    clear_timer(id);
    const next = items.filter(item => item.id !== id);
    if (next.length === items.length) return;
    items = next;
    emit();
  }

  function show(options: ToastOptions): number {
    const id = next_id++;
    const item: ToastItem = {
      id,
      message: options.message,
      tone: options.tone ?? 'default',
      action: options.action,
    };
    const evict_count = Math.max(0, items.length - MAX_TOASTS + 1);
    for (let index = 0; index < evict_count; index += 1) {
      clear_timer(items[index]!.id);
    }
    const trimmed = evict_count > 0 ? items.slice(evict_count) : items;
    items = [...trimmed, item];
    const duration = options.duration_ms ?? DEFAULT_DURATION_MS;
    if (duration > 0) {
      timers.set(id, setTimeout(() => dismiss(id), duration));
    }
    emit();
    return id;
  }

  function clear() {
    for (const timer of timers.values()) clearTimeout(timer);
    timers.clear();
    items = [];
    emit();
  }

  function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  }

  function snapshot() {
    return items;
  }

  return { show, dismiss, clear, subscribe, snapshot };
}

const store = create_toast_store();

function show_toast(options: ToastOptions): number {
  return store.show(options);
}

function dismiss_toast(id: number) {
  store.dismiss(id);
}

function use_toasts() {
  return useSyncExternalStore(store.subscribe, store.snapshot, store.snapshot);
}

export {
  create_toast_store,
  dismiss_toast,
  show_toast,
  use_toasts,
  type ToastAction,
  type ToastItem,
  type ToastOptions,
};
