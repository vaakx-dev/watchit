import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ClientProfile } from '../engine/client_profile';
import type { FileSource, PlaybackSession, SessionTracks } from './types';

const open_session_mock = vi.fn<
  (title_id: string, source: FileSource, client: ClientProfile, start_seconds: number, tracks: SessionTracks, signal: AbortSignal) => Promise<PlaybackSession>
>();
const close_session_mock = vi.fn<(id: string) => void>();
const client_profile_mock = vi.fn<() => Promise<ClientProfile>>();

vi.mock('./api', () => ({
  open_session: (...args: Parameters<typeof open_session_mock>) => open_session_mock(...args),
  close_session: (id: string) => close_session_mock(id),
}));

vi.mock('../engine/client_profile', () => ({
  client_profile: () => client_profile_mock(),
}));

import { use_session } from './use_session';

const CLIENT: ClientProfile = {
  player: 'browser',
  containers: ['mp4'],
  video_codecs: ['h264'],
  audio_codecs: ['aac'],
  hdr: false,
  max_height: 1080,
};

function make_session(id: string): PlaybackSession {
  return {
    id,
    mode: 'direct',
    protocol: 'file',
    url: `/api/playback/sessions/${id}/stream`,
    duration_seconds: 1200,
    video: null,
    audio_tracks: [],
    subtitle_tracks: [],
  };
}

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

interface HarnessProps {
  title_id: string;
  source: FileSource | null;
  start: number;
  tick?: number;
}

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

describe('use_session', () => {
  let root: Root | null = null;
  let latest: ReturnType<typeof use_session>;

  function Harness({ title_id, source, start }: HarnessProps) {
    latest = use_session(title_id, source, start);
    return null;
  }

  async function render(props: HarnessProps) {
    await act(async () => {
      root!.render(createElement(Harness, props));
    });
    await flush();
  }

  beforeEach(() => {
    const globals = globalThis as Record<string, unknown>;
    globals.IS_REACT_ACT_ENVIRONMENT = true;
    globals.window = globalThis;
    if (!globals.HTMLElement) globals.HTMLElement = class {};
    if (!globals.HTMLIFrameElement) globals.HTMLIFrameElement = class {};
    const container = create_dom_container();
    globals.document = container.ownerDocument;
    open_session_mock.mockReset();
    close_session_mock.mockReset();
    client_profile_mock.mockReset();
    client_profile_mock.mockResolvedValue(CLIENT);
    root = createRoot(container);
  });

  afterEach(async () => {
    if (root) {
      await act(async () => {
        root!.unmount();
      });
      root = null;
    }
    const globals = globalThis as Record<string, unknown>;
    delete globals.window;
    delete globals.document;
    delete globals.IS_REACT_ACT_ENVIRONMENT;
  });

  it('opens once when source resolves from null and stays stable across re-renders', async () => {
    const s1 = make_session('sess-1');
    open_session_mock.mockResolvedValue(s1);

    await render({ title_id: 'tt1', source: null, start: 12 });
    expect(open_session_mock).not.toHaveBeenCalled();
    expect(latest.session).toBeNull();

    await render({ title_id: 'tt1', source: { info_hash: 'hash-a', file_index: 0 }, start: 12 });
    expect(open_session_mock).toHaveBeenCalledTimes(1);
    expect(open_session_mock).toHaveBeenCalledWith('tt1', { info_hash: 'hash-a', file_index: 0 }, CLIENT, 12, {}, expect.any(AbortSignal));
    expect(latest.session).toEqual(s1);
    expect(latest.error).toBeNull();
    expect(close_session_mock).not.toHaveBeenCalled();

    await render({ title_id: 'tt1', source: { info_hash: 'hash-a', file_index: 0 }, start: 99, tick: 1 });
    await render({ title_id: 'tt1', source: { info_hash: 'hash-a', file_index: 0 }, start: 140, tick: 2 });
    expect(open_session_mock).toHaveBeenCalledTimes(1);
    expect(close_session_mock).not.toHaveBeenCalled();
    expect(latest.session).toEqual(s1);
  });

  it('closes previous session and opens a new one on restart, retry, source switch, and unmount', async () => {
    const s1 = make_session('sess-1');
    const s2 = make_session('sess-2');
    const s3 = make_session('sess-3');
    const s4 = make_session('sess-4');
    open_session_mock
      .mockResolvedValueOnce(s1)
      .mockResolvedValueOnce(s2)
      .mockResolvedValueOnce(s3)
      .mockResolvedValueOnce(s4);

    await render({ title_id: 'tt1', source: { info_hash: 'hash-a', file_index: 0 }, start: 0 });
    expect(latest.session).toEqual(s1);

    await act(async () => {
      latest.restart(45, { audio_track: 2 });
    });
    await flush();
    expect(close_session_mock).toHaveBeenCalledWith('sess-1');
    expect(open_session_mock).toHaveBeenCalledTimes(2);
    expect(open_session_mock).toHaveBeenLastCalledWith('tt1', { info_hash: 'hash-a', file_index: 0 }, CLIENT, 45, { audio_track: 2 }, expect.any(AbortSignal));
    expect(latest.session).toEqual(s2);
    expect(latest.tracks).toEqual({ audio_track: 2 });

    await act(async () => {
      latest.restart(45, { audio_track: 2 });
    });
    await flush();
    expect(close_session_mock).toHaveBeenCalledWith('sess-2');
    expect(open_session_mock).toHaveBeenCalledTimes(3);
    expect(latest.session).toEqual(s3);

    await render({ title_id: 'tt1', source: { info_hash: 'hash-b', file_index: 1 }, start: 60 });
    expect(close_session_mock).toHaveBeenCalledWith('sess-3');
    expect(open_session_mock).toHaveBeenCalledTimes(4);
    expect(open_session_mock).toHaveBeenLastCalledWith('tt1', { info_hash: 'hash-b', file_index: 1 }, CLIENT, 60, {}, expect.any(AbortSignal));
    expect(latest.session).toEqual(s4);
    expect(latest.tracks).toEqual({});

    await act(async () => {
      root!.unmount();
      root = null;
    });
    expect(close_session_mock).toHaveBeenCalledWith('sess-4');
  });

  it('aborts and closes a session that resolves after unmount', async () => {
    let resolve_open!: (session: PlaybackSession) => void;
    let captured_signal: AbortSignal | null = null;
    open_session_mock.mockImplementation((_title_id, _source, _client, _start, _tracks, signal) => {
      captured_signal = signal;
      return new Promise<PlaybackSession>(resolve => { resolve_open = resolve; });
    });

    await render({ title_id: 'tt1', source: { info_hash: 'hash-a', file_index: 0 }, start: 0 });
    expect(open_session_mock).toHaveBeenCalledTimes(1);
    expect(latest.session).toBeNull();

    await act(async () => {
      root!.unmount();
      root = null;
    });
    expect(captured_signal!.aborted).toBe(true);

    resolve_open(make_session('sess-late'));
    await flush();
    expect(close_session_mock).toHaveBeenCalledWith('sess-late');
  });
});
