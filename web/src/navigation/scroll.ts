const MAX_ENTRIES = 60;

function create_scroll_history() {
  const positions = new Map<string, number>();

  function save(key: string, top: number) {
    if (!key) return;
    const clamped = Math.max(0, Math.round(top));
    if (positions.has(key)) positions.delete(key);
    positions.set(key, clamped);
    if (positions.size > MAX_ENTRIES) {
      const oldest = positions.keys().next().value;
      if (oldest !== undefined) positions.delete(oldest);
    }
  }

  function load(key: string): number | null {
    return positions.get(key) ?? null;
  }

  function clear() {
    positions.clear();
  }

  return { save, load, clear };
}

const history_store = create_scroll_history();
let last_pop_at = 0;
let listener_installed = false;

function ensure_pop_listener() {
  if (listener_installed || typeof window === 'undefined') return;
  listener_installed = true;
  window.addEventListener('popstate', () => {
    last_pop_at = Date.now();
  });
}

function is_back_navigation(): boolean {
  ensure_pop_listener();
  return Date.now() - last_pop_at < 250;
}

function scroll_container(): HTMLElement | null {
  return typeof document === 'undefined' ? null : document.getElementById('main-content');
}

function save_scroll_position(key: string) {
  const element = scroll_container();
  if (!element) return;
  history_store.save(key, element.scrollTop);
}

function scroll_to_top() {
  scroll_container()?.scrollTo(0, 0);
}

function restore_scroll_position(key: string) {
  const element = scroll_container();
  if (!element) return;
  if (!is_back_navigation()) {
    element.scrollTo(0, 0);
    return;
  }
  const saved = history_store.load(key);
  if (saved === null) {
    element.scrollTo(0, 0);
    return;
  }
  element.scrollTo(0, saved);
  window.requestAnimationFrame(() => {
    scroll_container()?.scrollTo(0, saved);
  });
}

export {
  create_scroll_history,
  ensure_pop_listener,
  restore_scroll_position,
  save_scroll_position,
  scroll_to_top,
};
