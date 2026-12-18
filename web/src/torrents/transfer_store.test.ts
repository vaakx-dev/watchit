import { act, createElement, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  find_transfer_for,
  finish_deletion,
  hide_for_deletion,
  on_ready_event,
  remove_transfer,
  use_disk_polling,
  use_downloaded_title_ids,
  use_has_downloaded_titles,
  use_transfer_selector,
  use_transfers,
} from './transfer_store';
import type { ReadyEvent, SpeedStatus, Transfer, TransferList } from './types';

function make_transfer(id: string, title_id: string, progress: number, state: Transfer['state'] = 'downloading'): Transfer {
  return {
    id,
    info_hash: `hash-${id}`,
    name: `Title ${id}`,
    title_id,
    kind: 'download',
    state,
    error: null,
    files: [{ index: 0, name: 'video.mkv', size_bytes: 1_000_000_000, progress, title_id }],
    size_bytes: 1_000_000_000,
    downloaded_bytes: Math.round(progress * 1_000_000_000),
    progress,
    download_bps: state === 'downloading' ? 5_000_000 : 0,
    upload_bps: 0,
    peers: 10,
    eta_seconds: state === 'downloading' ? 100 : null,
    added_at: 1000,
    notify_when_ready: false,
    pinned: false,
    readiness: { state: state === 'completed' ? 'ready' : 'waiting', ready_in_seconds: null, bitrate_bps: null },
    queue_position: null,
  };
}

function create_dom() {
  const doc: Record<string, unknown> = {
    nodeType: 9,
    hidden: false,
    activeElement: null,
    defaultView: null as unknown,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
    createElement: (tag: string) => ({
      tagName: tag.toUpperCase(),
      nodeType: 1,
      style: {},
      ownerDocument: doc,
      appendChild: () => undefined,
      removeChild: () => undefined,
      insertBefore: () => undefined,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }),
    createTextNode: (text: string) => ({ nodeType: 3, nodeValue: text, ownerDocument: doc }),
    createComment: (text: string) => ({ nodeType: 8, nodeValue: text, ownerDocument: doc }),
  };
  const win = {
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
    setInterval: globalThis.setInterval.bind(globalThis),
    clearInterval: globalThis.clearInterval.bind(globalThis),
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
    HTMLIFrameElement: class {},
    HTMLElement: class {},
    Element: class {},
  };
  doc.defaultView = win;
  doc.documentElement = (doc.createElement as (tag: string) => unknown)('div');
  return { doc, win };
}

function set_global(key: PropertyKey, value: unknown) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, key);
  Object.defineProperty(globalThis, key, { value, configurable: true, writable: true, enumerable: true });
  return () => {
    if (previous) Object.defineProperty(globalThis, key, previous);
    else Reflect.deleteProperty(globalThis, key);
  };
}

async function flush() {
  for (let step = 0; step < 6; step += 1) await Promise.resolve();
}

describe('transfer_store subscriptions and disk polling', () => {
  const encoder = new TextEncoder();
  let restore_globals: Array<() => void> = [];
  let fetch_count = 0;
  let fetch_failures = 0;
  let stream_opens = 0;
  let stream_aborts = 0;
  let stream_controller: ReadableStreamDefaultController<Uint8Array> | null = null;
  let mock_list: TransferList;

  function emit_sse(name: string, payload: unknown) {
    stream_controller?.enqueue(encoder.encode(`event: ${name}\ndata: ${JSON.stringify(payload)}\n\n`));
  }

  beforeEach(() => {
    vi.useFakeTimers();
    fetch_count = 0;
    fetch_failures = 0;
    stream_opens = 0;
    stream_aborts = 0;
    stream_controller = null;
    mock_list = {
      transfers: [],
      disks: [{ root: 'C:\\', used_bytes: 0, budget_bytes: null, free_bytes: 100_000_000_000 }],
      speed: { mode: 'normal', alternative: false, download_bps_limit: null, upload_bps_limit: null },
    };

    const mock_fetch = (input: string | URL | Request, init?: RequestInit) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      if (url.endsWith('/api/transfers/events')) {
        stream_opens += 1;
        const body = new ReadableStream<Uint8Array>({
          start(controller) {
            stream_controller = controller;
            init?.signal?.addEventListener('abort', () => {
              stream_aborts += 1;
              try { controller.close(); } catch { }
            }, { once: true });
          },
        });
        return Promise.resolve(new Response(body, { status: 200, headers: { 'content-type': 'text/event-stream' } }));
      }
      if (url.endsWith('/api/transfers')) {
        fetch_count += 1;
        if (fetch_failures > 0) {
          fetch_failures -= 1;
          return Promise.resolve(new Response(JSON.stringify({ error: 'Temporary server error' }), {
            status: 503,
            headers: { 'content-type': 'application/json' },
          }));
        }
        return Promise.resolve(new Response(JSON.stringify(mock_list), {
          status: 200,
          headers: { 'content-type': 'application/json' },
        }));
      }
      return Promise.reject(new Error(`Unexpected fetch: ${url}`));
    };

    const { doc, win } = create_dom();
    restore_globals = [
      set_global('document', doc),
      set_global('window', win),
      set_global('fetch', mock_fetch),
      set_global('IS_REACT_ACT_ENVIRONMENT', true),
    ];
  });

  afterEach(() => {
    vi.useRealTimers();
    for (const restore of restore_globals.reverse()) restore();
    restore_globals = [];
  });

  it('skips renders on Home, OfflineBar, ContinueRow, and ReadyNotifications during 60s of 1 Hz SSE ticks and runs zero disk polls', async () => {
    let home_renders = 0;
    let offline_renders = 0;
    let prewarm_renders = 0;
    let ready_renders = 0;
    let unrelated_renders = 0;
    let latest_has_downloads = false;
    let latest_filter_ids: ReadonlySet<string> | null = null as ReadonlySet<string> | null;
    let toggle_downloaded_only: (() => void) | null = null;
    const ready_events: ReadyEvent[] = [];

    function ReadyShim() {
      ready_renders += 1;
      useEffect(() => on_ready_event(event => { ready_events.push(event); }), []);
      return null;
    }

    function OfflineBarShim() {
      offline_renders += 1;
      latest_has_downloads = use_has_downloaded_titles();
      return createElement('div', null, latest_has_downloads ? 'has-downloads' : 'none');
    }

    function ContinueShim() {
      prewarm_renders += 1;
      const ready = use_transfer_selector(state => {
        const existing = find_transfer_for(state.transfers, 'tt9999999');
        return Boolean(existing && (existing.state === 'completed' || existing.progress >= 1));
      });
      return createElement('div', null, ready ? 'ready' : 'idle');
    }

    function UnrelatedTitleShim() {
      unrelated_renders += 1;
      const transfer = use_transfer_selector(state => find_transfer_for(state.transfers, 'tt8888888', item => item.kind === 'download'));
      return createElement('div', null, transfer?.id ?? 'none');
    }

    function HomeShim() {
      home_renders += 1;
      const [downloaded_only, set_downloaded_only] = useState(false);
      toggle_downloaded_only = () => set_downloaded_only(value => !value);
      latest_filter_ids = use_downloaded_title_ids(downloaded_only);
      return createElement('div', null, createElement(OfflineBarShim), createElement(ContinueShim));
    }

    const container = document.createElement('div');
    const root = createRoot(container);

    await act(async () => {
      root.render(createElement('div', null, createElement(ReadyShim), createElement(HomeShim), createElement(UnrelatedTitleShim)));
    });
    await act(async () => { await flush(); });

    const baseline = {
      home: home_renders,
      offline: offline_renders,
      prewarm: prewarm_renders,
      ready: ready_renders,
      unrelated: unrelated_renders,
      fetches: fetch_count,
    };

    const speed: SpeedStatus = { mode: 'alternative', alternative: true, download_bps_limit: 2_000_000, upload_bps_limit: 500_000 };

    for (let tick = 1; tick <= 60; tick += 1) {
      await act(async () => {
        emit_sse('transfer', make_transfer('tr-1', 'tt0000001', tick / 100));
        if (tick === 30) emit_sse('speed', speed);
        vi.advanceTimersByTime(1000);
        await flush();
      });
    }

    expect(home_renders - baseline.home).toBe(0);
    expect(offline_renders - baseline.offline).toBe(0);
    expect(prewarm_renders - baseline.prewarm).toBe(0);
    expect(ready_renders - baseline.ready).toBe(0);
    expect(unrelated_renders - baseline.unrelated).toBe(0);
    expect(fetch_count - baseline.fetches).toBe(0);
    expect(latest_has_downloads).toBe(false);

    const completed = make_transfer('tr-1', 'tt0000001', 1, 'completed');
    await act(async () => {
      emit_sse('transfer', completed);
      emit_sse('ready', { transfer_id: 'tr-1', title_id: 'tt0000001', name: 'Title tr-1' });
      await flush();
    });

    expect(latest_has_downloads).toBe(true);
    expect(offline_renders - baseline.offline).toBe(1);
    expect(home_renders - baseline.home).toBe(0);
    expect(ready_events).toHaveLength(1);

    await act(async () => { toggle_downloaded_only?.(); });
    expect(latest_filter_ids?.has('tt0000001')).toBe(true);

    await act(async () => { hide_for_deletion([completed]); });
    expect(latest_has_downloads).toBe(false);
    expect(latest_filter_ids?.has('tt0000001')).toBe(false);

    await act(async () => { finish_deletion(['tr-1']); });
    expect(latest_has_downloads).toBe(true);
    expect(latest_filter_ids?.has('tt0000001')).toBe(true);

    await act(async () => { remove_transfer('tr-1'); });
    await act(async () => { root.unmount(); });
  });

  it('polls disks only while use_disk_polling is mounted', async () => {
    function ReadyOnly() {
      useEffect(() => on_ready_event(() => undefined), []);
      return null;
    }

    function DownloadsShim() {
      use_disk_polling();
      return null;
    }

    const container = document.createElement('div');
    const root = createRoot(container);

    await act(async () => { root.render(createElement('div', null, createElement(ReadyOnly), null)); });
    await act(async () => { await flush(); });
    expect(stream_opens).toBe(1);
    expect(fetch_count).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(30_000);
      await flush();
    });
    expect(fetch_count).toBe(1);

    await act(async () => { root.render(createElement('div', null, createElement(ReadyOnly), createElement(DownloadsShim))); });
    await act(async () => { await flush(); });
    expect(fetch_count).toBe(2);

    await act(async () => {
      vi.advanceTimersByTime(30_000);
      await flush();
    });
    expect(fetch_count).toBe(5);

    await act(async () => { root.render(createElement('div', null, createElement(ReadyOnly), null)); });
    await act(async () => {
      vi.advanceTimersByTime(30_000);
      await flush();
    });
    expect(fetch_count).toBe(5);

    await act(async () => { root.unmount(); });
    expect(stream_aborts).toBe(1);
  });

  it('resyncs missed removals and completions when SSE emits resync', async () => {
    const initial = make_transfer('tr-1', 'tt0000001', 1, 'completed');
    mock_list = { ...mock_list, transfers: [initial] };
    let latest_has = false;
    let latest_ids: ReadonlySet<string> | null = null as ReadonlySet<string> | null;

    function Viewer() {
      latest_has = use_has_downloaded_titles();
      latest_ids = use_downloaded_title_ids(true);
      return null;
    }

    const container = document.createElement('div');
    const root = createRoot(container);

    await act(async () => { root.render(createElement(Viewer)); });
    await act(async () => { await flush(); });
    expect(latest_has).toBe(true);
    expect(latest_ids?.has('tt0000001')).toBe(true);
    expect(fetch_count).toBe(1);

    mock_list = { ...mock_list, transfers: [] };
    await act(async () => {
      emit_sse('resync', { skipped: 4 });
      await flush();
    });
    expect(fetch_count).toBe(2);
    expect(latest_has).toBe(false);
    expect(latest_ids?.has('tt0000001')).toBe(false);

    mock_list = { ...mock_list, transfers: [make_transfer('tr-2', 'tt0000002', 1, 'completed')] };
    await act(async () => {
      emit_sse('resync', { skipped: 2 });
      await flush();
    });
    expect(fetch_count).toBe(3);
    expect(latest_has).toBe(true);
    expect(latest_ids?.has('tt0000002')).toBe(true);

    await act(async () => {
      vi.advanceTimersByTime(60_000);
      await flush();
    });
    expect(fetch_count).toBe(3);

    await act(async () => { remove_transfer('tr-2'); });
    await act(async () => { root.unmount(); });
  });

  it('recovers from failed initial snapshot with backoff and stops retrying once synced', async () => {
    fetch_failures = 2;
    mock_list = { ...mock_list, transfers: [make_transfer('tr-3', 'tt0000003', 1, 'completed')] };
    let latest_error: string | null = null;
    let latest_live = false;
    let latest_has = false;
    let latest_ids: ReadonlySet<string> | null = null as ReadonlySet<string> | null;

    function Viewer() {
      const state = use_transfers();
      latest_error = state.error;
      latest_live = state.live;
      latest_has = use_has_downloaded_titles();
      latest_ids = use_downloaded_title_ids(true);
      return null;
    }

    const container = document.createElement('div');
    const root = createRoot(container);

    await act(async () => { root.render(createElement(Viewer)); });
    await act(async () => { await flush(); });
    expect(latest_live).toBe(true);
    expect(latest_error).toBe('Temporary server error');
    expect(latest_has).toBe(false);
    expect(latest_ids?.has('tt0000003')).toBe(false);
    expect(fetch_count).toBe(1);

    await act(async () => {
      vi.advanceTimersByTime(1500);
      await flush();
    });
    expect(fetch_count).toBe(2);
    expect(latest_error).toBe('Temporary server error');
    expect(latest_has).toBe(false);

    await act(async () => {
      vi.advanceTimersByTime(2999);
      await flush();
    });
    expect(fetch_count).toBe(2);

    await act(async () => {
      vi.advanceTimersByTime(1);
      await flush();
    });
    expect(fetch_count).toBe(3);
    expect(latest_error).toBeNull();
    expect(latest_has).toBe(true);
    expect(latest_ids?.has('tt0000003')).toBe(true);

    await act(async () => {
      vi.advanceTimersByTime(60_000);
      await flush();
    });
    expect(fetch_count).toBe(3);

    await act(async () => { remove_transfer('tr-3'); });
    await act(async () => { root.unmount(); });
  });
});
