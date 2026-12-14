import { act, createElement, useRef, type PointerEvent } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SnapPointer } from '../../title_bar/use_snap_button';

const invoke_mock = vi.fn<(command: string, payload?: unknown) => Promise<void>>();
let snap_listener: ((event: { payload: SnapPointer }) => void) | null = null;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (command: string, payload?: unknown) => invoke_mock(command, payload),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: (_event: string, handler: (event: { payload: SnapPointer }) => void) => {
    snap_listener = handler;
    return Promise.resolve(() => {
      if (snap_listener === handler) snap_listener = null;
    });
  },
}));

import { use_snap_button } from '../../title_bar/use_snap_button';
import { HIDE_AFTER_MS, LEAVE_GRACE_MS, pointer_enters_rect, use_idle } from './use_idle';

const MAXIMIZE_RECT = { left: 1188, right: 1234, top: 0, bottom: 48, width: 46, height: 48 };

function create_dom_container(): Element {
  const listeners = new Map<string, Set<EventListener>>();
  const doc: Record<string, unknown> = {
    nodeType: 9,
    createElement: (tag: string) => ({
      tagName: tag.toUpperCase(),
      nodeType: 1,
      style: {},
      ownerDocument: doc,
      appendChild: () => undefined,
      removeChild: () => undefined,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }),
    createTextNode: (text: string) => ({ nodeType: 3, nodeValue: text, ownerDocument: doc }),
    createComment: (text: string) => ({ nodeType: 8, nodeValue: text, ownerDocument: doc }),
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  };
  const container: Record<string, unknown> = {
    nodeType: 1,
    tagName: 'DIV',
    namespaceURI: 'http://www.w3.org/1999/xhtml',
    ownerDocument: doc,
    childNodes: [],
    firstChild: null,
    lastChild: null,
    style: {},
    appendChild: () => undefined,
    insertBefore: () => undefined,
    removeChild: () => undefined,
    addEventListener: (type: string, listener: EventListener) => {
      const set = listeners.get(type) ?? new Set();
      set.add(listener);
      listeners.set(type, set);
    },
    removeEventListener: (type: string, listener: EventListener) => {
      listeners.get(type)?.delete(listener);
    },
  };
  doc.defaultView = globalThis;
  doc.documentElement = container;
  return container as unknown as Element;
}

function mouse_event(overrides: Partial<PointerEvent> = {}): PointerEvent {
  return {
    pointerType: 'mouse',
    clientX: 0,
    clientY: 0,
    screenX: 0,
    screenY: 0,
    ...overrides,
  } as PointerEvent;
}

describe('pointer_enters_rect', () => {
  it('matches points entering the maximize button from inside the stage and rejects top-edge exits', () => {
    expect(pointer_enters_rect({ x: 1188, y: 24 }, MAXIMIZE_RECT)).toBe(true);
    expect(pointer_enters_rect({ x: 1210, y: 48 }, MAXIMIZE_RECT)).toBe(true);
    expect(pointer_enters_rect({ x: 1234, y: 2 }, MAXIMIZE_RECT)).toBe(true);
    expect(pointer_enters_rect({ x: 1210, y: 0 }, MAXIMIZE_RECT)).toBe(false);
    expect(pointer_enters_rect({ x: 1210, y: 1 }, MAXIMIZE_RECT)).toBe(false);
    expect(pointer_enters_rect({ x: 1187, y: 24 }, MAXIMIZE_RECT)).toBe(false);
    expect(pointer_enters_rect({ x: 1260, y: 24 }, MAXIMIZE_RECT)).toBe(false);
  });
});

describe('use_idle and native snap-button coordination', () => {
  let root: Root | null = null;
  let latest_idle: ReturnType<typeof use_idle>;
  let shown_history: boolean[] = [];

  function IdleHarness({ locked }: { locked: boolean }) {
    latest_idle = use_idle(locked);
    shown_history.push(latest_idle.shown);
    return null;
  }

  function SnapStageHarness({ locked }: { locked: boolean }) {
    const idle = use_idle(locked);
    latest_idle = idle;
    shown_history.push(idle.shown);
    const button = useRef<HTMLElement>({
      getBoundingClientRect: () => MAXIMIZE_RECT,
    } as HTMLElement);
    const snap_hovered = useRef(false);

    use_snap_button(button, idle.shown, pointer => {
      if (pointer === 'hover' || pointer === 'press') {
        snap_hovered.current = true;
        idle.enter_region('snap-button');
        return;
      }
      if (!snap_hovered.current) return;
      snap_hovered.current = false;
      idle.leave_region('snap-button');
      idle.leave_stage();
    });

    return null;
  }

  beforeEach(() => {
    vi.useFakeTimers();
    const globals = globalThis as Record<string, unknown>;
    globals.IS_REACT_ACT_ENVIRONMENT = true;
    globals.window = globalThis;
    globals.devicePixelRatio = 1;
    if (!globals.HTMLElement) globals.HTMLElement = class {};
    if (!globals.HTMLIFrameElement) globals.HTMLIFrameElement = class {};
    globals.ResizeObserver = class {
      observe() {}
      disconnect() {}
    };
    const container = create_dom_container();
    globals.document = container.ownerDocument;
    invoke_mock.mockReset();
    invoke_mock.mockResolvedValue(undefined);
    snap_listener = null;
    shown_history = [];
    root = createRoot(container);
  });

  afterEach(async () => {
    if (root) {
      await act(async () => {
        root!.unmount();
      });
      root = null;
    }
    vi.useRealTimers();
    const globals = globalThis as Record<string, unknown>;
    delete globals.window;
    delete globals.document;
    delete globals.devicePixelRatio;
    delete globals.ResizeObserver;
    delete globals.IS_REACT_ACT_ENVIRONMENT;
  });

  it('tracks independent hover regions so moving across bars never drops the HUD', async () => {
    await act(async () => {
      root!.render(createElement(IdleHarness, { locked: false }));
    });
    expect(latest_idle.shown).toBe(true);

    const top_bar = latest_idle.region('top-bar');
    const window_controls = latest_idle.region('window-controls');

    await act(async () => {
      top_bar.onPointerEnter(mouse_event());
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });
    expect(latest_idle.shown).toBe(true);

    await act(async () => {
      window_controls.onPointerEnter(mouse_event());
      top_bar.onPointerLeave(mouse_event());
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });
    expect(latest_idle.shown).toBe(true);

    await act(async () => {
      window_controls.onPointerLeave(mouse_event());
      vi.advanceTimersByTime(HIDE_AFTER_MS - 1);
    });
    expect(latest_idle.shown).toBe(true);

    await act(async () => {
      vi.advanceTimersByTime(1);
    });
    expect(latest_idle.shown).toBe(false);
  });

  it('keeps the HUD and native maximize button active through the pointerleave to maximize-button race', async () => {
    await act(async () => {
      root!.render(createElement(SnapStageHarness, { locked: false }));
    });
    expect(latest_idle.shown).toBe(true);
    expect(invoke_mock).toHaveBeenCalledWith('maximize_button_area', {
      area: { x: 1188, y: 0, width: 46, height: 48 },
    });
    invoke_mock.mockClear();
    shown_history = [];

    const window_controls = latest_idle.region('window-controls');
    await act(async () => {
      window_controls.onPointerEnter(mouse_event());
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });

    await act(async () => {
      window_controls.onPointerLeave(mouse_event());
      latest_idle.leave_stage();
      vi.advanceTimersByTime(10);
      snap_listener?.({ payload: 'hover' });
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });

    expect(latest_idle.shown).toBe(true);
    expect(shown_history).not.toContain(false);
    expect(invoke_mock).not.toHaveBeenCalledWith('maximize_button_area', { area: null });

    await act(async () => {
      snap_listener?.({ payload: 'press' });
      vi.advanceTimersByTime(500);
      snap_listener?.({ payload: 'hover' });
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });
    expect(latest_idle.shown).toBe(true);

    await act(async () => {
      snap_listener?.({ payload: 'leave' });
      vi.advanceTimersByTime(10);
      window_controls.onPointerEnter(mouse_event());
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });
    expect(latest_idle.shown).toBe(true);
    expect(shown_history).not.toContain(false);

    await act(async () => {
      window_controls.onPointerLeave(mouse_event());
      latest_idle.leave_stage();
      vi.advanceTimersByTime(LEAVE_GRACE_MS);
    });
    expect(latest_idle.shown).toBe(false);
    expect(invoke_mock).toHaveBeenCalledWith('maximize_button_area', { area: null });
  });

  it('hides cleanly after leaving the native maximize button out of the window and ignores stale hover while inactive', async () => {
    await act(async () => {
      root!.render(createElement(SnapStageHarness, { locked: false }));
    });

    await act(async () => {
      latest_idle.leave_stage();
      snap_listener?.({ payload: 'hover' });
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });
    expect(latest_idle.shown).toBe(true);

    await act(async () => {
      snap_listener?.({ payload: 'leave' });
      vi.advanceTimersByTime(LEAVE_GRACE_MS);
    });
    expect(latest_idle.shown).toBe(false);

    await act(async () => {
      snap_listener?.({ payload: 'hover' });
    });
    expect(latest_idle.shown).toBe(false);
  });

  it('keeps the HUD locked open during loading and resumes auto-hide once unlocked', async () => {
    await act(async () => {
      root!.render(createElement(IdleHarness, { locked: true }));
    });

    await act(async () => {
      latest_idle.leave_stage();
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });
    expect(latest_idle.shown).toBe(true);

    await act(async () => {
      root!.render(createElement(IdleHarness, { locked: false }));
    });
    expect(latest_idle.shown).toBe(false);
  });

  it('ignores touch hover and releases active hover regions on clear_regions', async () => {
    await act(async () => {
      root!.render(createElement(IdleHarness, { locked: false }));
    });

    const top_bar = latest_idle.region('top-bar');
    await act(async () => {
      top_bar.onPointerEnter(mouse_event({ pointerType: 'touch' }));
      vi.advanceTimersByTime(HIDE_AFTER_MS);
    });
    expect(latest_idle.shown).toBe(false);

    await act(async () => {
      top_bar.onPointerEnter(mouse_event({ pointerType: 'mouse' }));
      vi.advanceTimersByTime(HIDE_AFTER_MS * 2);
    });
    expect(latest_idle.shown).toBe(true);

    await act(async () => {
      latest_idle.clear_regions();
      vi.advanceTimersByTime(HIDE_AFTER_MS);
    });
    expect(latest_idle.shown).toBe(false);
  });
});
