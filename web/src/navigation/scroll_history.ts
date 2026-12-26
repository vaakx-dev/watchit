const MAX_ENTRIES = 60;

type NavigationKind = 'fresh' | 'traverse';

interface NavigationEntry {
  readonly id: string;
  readonly kind: NavigationKind;
}

interface ScrollAnchor {
  readonly href: string;
  readonly offset_top: number;
}

interface ScrollSnapshot {
  readonly top: number;
  readonly anchor: ScrollAnchor | null;
}

interface EntryRecord {
  scroll: ScrollSnapshot | null;
  view_state: Map<string, unknown>;
}

function create_scroll_history(session_prefix = 'nav') {
  const entries = new Map<string, EntryRecord>();
  let sequence = 0;
  let active: NavigationEntry = { id: '', kind: 'fresh' };

  function touch(id: string, record: EntryRecord) {
    if (entries.has(id)) entries.delete(id);
    entries.set(id, record);
    if (entries.size > MAX_ENTRIES) {
      const oldest = entries.keys().next().value;
      if (oldest !== undefined) entries.delete(oldest);
    }
  }

  function enter(existing_id: string | null): NavigationEntry {
    if (existing_id && existing_id !== active.id) {
      const existing = entries.get(existing_id);
      if (existing) {
        touch(existing_id, existing);
        active = { id: existing_id, kind: 'traverse' };
        return active;
      }
    }
    if (existing_id && existing_id === active.id) {
      entries.delete(existing_id);
    }
    sequence += 1;
    const id = `${session_prefix}-${sequence}`;
    touch(id, { scroll: null, view_state: new Map() });
    active = { id, kind: 'fresh' };
    return active;
  }

  function current(): NavigationEntry {
    return active;
  }

  function save_scroll(id: string, snapshot: ScrollSnapshot) {
    if (!id) return;
    const record = entries.get(id) ?? { scroll: null, view_state: new Map() };
    record.scroll = {
      top: Math.max(0, Math.round(snapshot.top)),
      anchor: snapshot.anchor
        ? { href: snapshot.anchor.href, offset_top: Math.round(snapshot.anchor.offset_top) }
        : null,
    };
    touch(id, record);
  }

  function load_scroll(id: string): ScrollSnapshot | null {
    return entries.get(id)?.scroll ?? null;
  }

  function save_view_state(id: string, key: string, value: unknown) {
    if (!id || !key) return;
    const record = entries.get(id) ?? { scroll: null, view_state: new Map() };
    record.view_state.set(key, value);
    touch(id, record);
  }

  function read_view_state<T, F>(id: string, key: string, fallback: F): T | F {
    const record = entries.get(id);
    if (!record || !record.view_state.has(key)) return fallback;
    return record.view_state.get(key) as T;
  }

  function load_view_state<T>(id: string, key: string): T | undefined {
    return read_view_state<T, undefined>(id, key, undefined);
  }

  function clear() {
    entries.clear();
    sequence = 0;
    active = { id: '', kind: 'fresh' };
  }

  return {
    enter,
    current,
    save_scroll,
    load_scroll,
    save_view_state,
    read_view_state,
    load_view_state,
    clear,
  };
}

function compute_anchor_scroll(
  current_top: number,
  anchor_top: number,
  container_top: number,
  saved_offset_top: number,
): number {
  return Math.max(0, Math.round(current_top + (anchor_top - container_top) - saved_offset_top));
}

export {
  compute_anchor_scroll,
  create_scroll_history,
  type NavigationEntry,
  type NavigationKind,
  type ScrollAnchor,
  type ScrollSnapshot,
};
