import { afterEach, describe, expect, it, vi } from 'vitest';
import { filter_and_sort_transfers } from '../downloads/filter';
import { create_back_router } from '../navigation/back_handler';
import { parse_deep_link } from '../navigation/deep_link';
import { create_scroll_history } from '../navigation/scroll';
import type { Transfer } from '../torrents/types';
import { clamp_menu_position } from './context_menu/context_menu';
import { downloaded_title_ids } from './offline/use_online';
import { classify_pull_axis } from './pull_to_refresh';
import { create_toast_store } from './toast/toast_store';

function transfer(overrides: Partial<Transfer> = {}): Transfer {
  return {
    id: 't1',
    info_hash: 'abc',
    name: 'Dune',
    title_id: 'tt1160419',
    kind: 'download',
    state: 'completed',
    error: null,
    files: [],
    size_bytes: 5_000_000_000,
    downloaded_bytes: 5_000_000_000,
    progress: 1,
    download_bps: 0,
    upload_bps: 0,
    peers: 0,
    eta_seconds: null,
    added_at: 1000,
    notify_when_ready: false,
    pinned: false,
    readiness: { state: 'ready', ready_in_seconds: 0, bitrate_bps: null },
    queue_position: null,
    ...overrides,
  };
}

describe('context menu positioning', () => {
  it('clamps floating menu inside viewport margins', () => {
    const pos = clamp_menu_position(
      { x: 1200, y: 850 },
      { width: 240, height: 220 },
      { width: 1280, height: 900 },
    );
    expect(pos).toEqual({ left: 1028, top: 668 });
  });

  it('clamps negative coordinates to margin', () => {
    const pos = clamp_menu_position(
      { x: -20, y: -5 },
      { width: 200, height: 150 },
      { width: 800, height: 600 },
    );
    expect(pos).toEqual({ left: 12, top: 12 });
  });
});

describe('scroll history', () => {
  it('saves, loads, and evicts oldest entries past capacity', () => {
    const history = create_scroll_history();
    history.save('#/', 420.6);
    expect(history.load('#/')).toBe(421);
    expect(history.load('#/missing')).toBeNull();

    for (let i = 0; i < 65; i += 1) history.save(`#/route-${i}`, i * 10);
    expect(history.load('#/')).toBeNull();
    expect(history.load('#/route-64')).toBe(640);
  });
});

describe('toast store', () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it('caps stack size and auto-dismisses after duration', () => {
    vi.useFakeTimers();
    const store = create_toast_store();
    store.show({ message: 'First', duration_ms: 5000 });
    store.show({ message: 'Second', duration_ms: 5000 });
    store.show({ message: 'Third', duration_ms: 5000 });
    store.show({ message: 'Fourth', duration_ms: 5000 });

    expect(store.snapshot().map(item => item.message)).toEqual(['Second', 'Third', 'Fourth']);

    vi.advanceTimersByTime(5000);
    expect(store.snapshot()).toEqual([]);
  });

  it('dismisses a specific toast immediately', () => {
    const store = create_toast_store();
    const id = store.show({ message: 'Removed', duration_ms: 0 });
    store.show({ message: 'Kept', duration_ms: 0 });
    store.dismiss(id);
    expect(store.snapshot().map(item => item.message)).toEqual(['Kept']);
  });
});

describe('android back handler router', () => {
  it('runs handlers in LIFO order and stops at the first that handles back', () => {
    const calls: string[] = [];
    const fallback = () => {
      calls.push('fallback');
      return true;
    };
    const router = create_back_router(fallback);
    router.register(() => {
      calls.push('player');
      return true;
    });
    const unregister_modal = router.register(() => {
      calls.push('modal');
      return true;
    });

    expect(router.dispatch()).toBe(true);
    expect(calls).toEqual(['modal']);

    unregister_modal();
    expect(router.dispatch()).toBe(true);
    expect(calls).toEqual(['modal', 'player']);
  });

  it('falls back when no registered handler consumes back', () => {
    let fell_back = false;
    const router = create_back_router(() => {
      fell_back = true;
      return true;
    });
    router.register(() => false);
    expect(router.dispatch()).toBe(true);
    expect(fell_back).toBe(true);
  });

  it('dismisses strictly one highest-priority layer at a time', () => {
    const dismissed: string[] = [];
    const router = create_back_router(() => {
      dismissed.push('fallback');
      return true;
    });

    let dialog_open = true;
    let popover_open = true;
    let toast_open = true;

    router.register(() => {
      if (!toast_open) return false;
      toast_open = false;
      dismissed.push('toast');
      return true;
    }, 'toast');
    router.register(() => {
      if (!dialog_open) return false;
      dialog_open = false;
      dismissed.push('dialog');
      return true;
    }, 'dialog');
    router.register(() => {
      if (!popover_open) return false;
      popover_open = false;
      dismissed.push('popover');
      return true;
    }, 'popover');

    expect(router.dispatch(false)).toBe(true);
    expect(router.dispatch(false)).toBe(true);
    expect(router.dispatch(false)).toBe(true);
    expect(router.dispatch(false)).toBe(false);
    expect(router.dispatch(true)).toBe(true);
    expect(dismissed).toEqual(['popover', 'dialog', 'toast', 'fallback']);
  });
});

describe('offline downloaded filter & downloads search/sort', () => {
  it('collects ready download title and series ids while ignoring streams and pending downloads', () => {
    const ids = downloaded_title_ids([
      transfer({ id: '1', title_id: 'tt0903747:1:1', state: 'completed' }),
      transfer({ id: '2', title_id: 'tt1160419', state: 'downloading', progress: 0.4, readiness: { state: 'ready', ready_in_seconds: 0, bitrate_bps: null } }),
      transfer({ id: '3', title_id: 'tt9999999', state: 'downloading', progress: 0.1, readiness: { state: 'waiting', ready_in_seconds: 30, bitrate_bps: null } }),
      transfer({ id: '4', title_id: 'tt8888888', kind: 'stream', state: 'completed' }),
    ]);

    expect(ids.has('tt0903747:1:1')).toBe(true);
    expect(ids.has('tt0903747')).toBe(true);
    expect(ids.has('tt1160419')).toBe(true);
    expect(ids.has('tt9999999')).toBe(false);
    expect(ids.has('tt8888888')).toBe(false);
  });

  it('filters by query, type, state and sorts by name, size, or recent', () => {
    const list = [
      transfer({ id: 'a', name: 'Severance S01E01', title_id: 'tt11280740:1:1', state: 'downloading', progress: 0.5, size_bytes: 2_000, added_at: 300 }),
      transfer({ id: 'b', name: 'Arrival', title_id: 'tt2543164', state: 'completed', progress: 1, size_bytes: 9_000, added_at: 100 }),
      transfer({ id: 'c', name: 'Dune', title_id: 'tt1160419', state: 'completed', progress: 1, size_bytes: 4_000, added_at: 200 }),
    ];

    expect(filter_and_sort_transfers(list, { query: '', filter: 'shows', sort: 'recent' }).map(t => t.id)).toEqual(['a']);
    expect(filter_and_sort_transfers(list, { query: '', filter: 'movies', sort: 'size' }).map(t => t.id)).toEqual(['b', 'c']);
    expect(filter_and_sort_transfers(list, { query: 'dun', filter: 'all', sort: 'name' }).map(t => t.id)).toEqual(['c']);
    expect(filter_and_sort_transfers(list, { query: '', filter: 'all', sort: 'name' }).map(t => t.id)).toEqual(['b', 'c', 'a']);
  });
});

describe('pull-to-refresh axis locking', () => {
  it('stays pending within slop, locks out sideways swipes, and locks vertical on downward pulls', () => {
    expect(classify_pull_axis(6, 5)).toBe('pending');
    expect(classify_pull_axis(18, 4)).toBe('locked_out');
    expect(classify_pull_axis(-14, 12)).toBe('locked_out');
    expect(classify_pull_axis(4, 16)).toBe('vertical');
  });
});

describe('deep link parsing', () => {
  it('maps watchit schemes and magnet URIs to navigation actions', () => {
    expect(parse_deep_link('watchit://resume')).toEqual({ kind: 'resume' });
    expect(parse_deep_link('watchit://search?q=dune%20part')).toEqual({ kind: 'navigate', hash: '#/search?q=dune+part' });
    expect(parse_deep_link('watchit://downloads')).toEqual({ kind: 'navigate', hash: '#/downloads' });
    expect(parse_deep_link('watchit://downloads/tt0903747')).toEqual({ kind: 'navigate', hash: '#/downloads/tt0903747' });
    expect(parse_deep_link('watchit://title/tt1160419')).toEqual({ kind: 'navigate', hash: '#/title/tt1160419' });
    expect(parse_deep_link('watchit://home')).toEqual({ kind: 'navigate', hash: '#/' });
    expect(parse_deep_link('magnet:?xt=urn:btih:abcdef')).toEqual({ kind: 'magnet', uri: 'magnet:?xt=urn:btih:abcdef' });
    expect(parse_deep_link('https://example.com')).toBeNull();
  });
});
