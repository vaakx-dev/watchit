import { afterEach, expect, it, vi } from 'vitest';
import { create_browser_engine } from '../browser_engine';

const hls_spy = vi.hoisted(() => ({
  loaded: 0,
  sources: [] as string[],
  attached: 0,
  destroyed: 0,
}));

vi.mock('hls.js', () => {
  hls_spy.loaded += 1;
  class MockHls {
    static Events = { ERROR: 'hlsError' };
    on() {
      return undefined;
    }
    loadSource(url: string) {
      hls_spy.sources.push(url);
    }
    attachMedia() {
      hls_spy.attached += 1;
    }
    destroy() {
      hls_spy.destroyed += 1;
    }
  }
  return { default: MockHls };
});

function create_fake_video(can_play_hls: '' | 'maybe' | 'probably' = '') {
  const listeners = new Map<string, Set<() => void>>();
  const element = {
    volume: 1,
    muted: false,
    paused: true,
    ended: false,
    seeking: false,
    readyState: 0,
    currentTime: 0,
    duration: Number.NaN,
    playbackRate: 1,
    src: '',
    buffered: { length: 0, start: () => 0, end: () => 0 },
    seekable: { length: 0, start: () => 0, end: () => 0 },
    textTracks: [],
    error: null,
    canPlayType: (type: string) => (type === 'application/vnd.apple.mpegurl' ? can_play_hls : ''),
    addEventListener(name: string, fn: () => void, options?: AddEventListenerOptions) {
      let set = listeners.get(name);
      if (!set) {
        set = new Set();
        listeners.set(name, set);
      }
      set.add(fn);
      options?.signal?.addEventListener('abort', () => { set.delete(fn); }, { once: true });
    },
    listener_count() {
      let total = 0;
      for (const set of listeners.values()) total += set.size;
      return total;
    },
    removeAttribute(name: string) {
      if (name === 'src') element.src = '';
    },
    querySelectorAll: () => [],
    load: () => undefined,
    play: () => Promise.resolve(),
    pause: () => undefined,
  };
  return element as unknown as HTMLVideoElement & { listener_count: () => number };
}

afterEach(() => {
  hls_spy.sources.length = 0;
  hls_spy.attached = 0;
  hls_spy.destroyed = 0;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it('defers loading hls.js until an hls session is loaded', async () => {
  const video = create_fake_video('');
  const engine = create_browser_engine(video);
  try {
    engine.load({ url: '/api/media/direct.mp4', protocol: 'file', start: 0, subtitle: null, subtitles: [] });
    await Promise.resolve();
    expect(hls_spy.loaded).toBe(0);
    expect(video.src).toBe('/api/media/direct.mp4');

    engine.load({ url: '/api/playback/sessions/1/hls/main.m3u8', protocol: 'hls', start: 12, subtitle: null, subtitles: [] });
    await vi.waitFor(() => expect(hls_spy.attached).toBe(1));
    expect(hls_spy.loaded).toBe(1);
    expect(hls_spy.sources).toEqual(['/api/playback/sessions/1/hls/main.m3u8']);
  } finally {
    engine.destroy();
  }
});

it('removes all video listeners on destroy and reuses cached AudioContext per video element', () => {
  const created_sources = new Set<HTMLVideoElement>();
  let contexts_created = 0;
  let resume_calls = 0;
  let close_calls = 0;
  let last_gain = 1;

  class FakeAudioContext {
    state: AudioContextState = 'suspended';
    destination = {};
    constructor() {
      contexts_created += 1;
    }
    createMediaElementSource(el: HTMLVideoElement) {
      if (created_sources.has(el)) throw new DOMException('Already connected', 'InvalidStateError');
      created_sources.add(el);
      return { connect: () => undefined };
    }
    createGain() {
      return {
        gain: {
          get value() { return last_gain; },
          set value(next: number) { last_gain = next; },
        },
        connect: () => undefined,
      };
    }
    resume() {
      resume_calls += 1;
      this.state = 'running';
      return Promise.resolve();
    }
    close() {
      close_calls += 1;
      this.state = 'closed';
      return Promise.resolve();
    }
  }

  vi.stubGlobal('window', { AudioContext: FakeAudioContext });

  const video = create_fake_video('');
  const first = create_browser_engine(video);
  expect(video.listener_count()).toBeGreaterThan(0);

  first.set_volume(180);
  expect(contexts_created).toBe(1);
  expect(resume_calls).toBe(1);
  expect(last_gain).toBe(1.8);

  first.destroy();
  expect(video.listener_count()).toBe(0);
  expect(close_calls).toBe(0);
  expect(last_gain).toBe(1);

  const second = create_browser_engine(video);
  second.set_volume(200);
  expect(contexts_created).toBe(1);
  expect(last_gain).toBe(2);
  second.destroy();
  expect(video.listener_count()).toBe(0);
});
