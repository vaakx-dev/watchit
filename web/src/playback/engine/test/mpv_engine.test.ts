import { afterEach, expect, it, vi } from 'vitest';
import type { MpvMessage } from '../mpv_bridge';
import { create_mpv_engine } from '../mpv_engine';

const bridge = vi.hoisted(() => ({
  handler: null as ((event: [string, Record<string, unknown>]) => void) | null,
  mpv_listen: vi.fn(async (cb: (event: [string, Record<string, unknown>]) => void) => {
    bridge.handler = cb;
    return () => undefined;
  }),
  mpv_send: vi.fn<(message: MpvMessage) => Promise<void>>(),
}));

vi.mock('../mpv_bridge', () => bridge);

afterEach(() => {
  bridge.handler = null;
  bridge.mpv_send.mockReset();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

it('leaves loading when mpv rejects a file without sending an end event', async () => {
  vi.stubGlobal('window', { location: { href: 'http://localhost/' } });
  vi.spyOn(console, 'error').mockImplementation(() => undefined);
  bridge.mpv_send.mockImplementation(async ([method, args]) => {
    if (method === 'mpv-command' && args[0] === 'loadfile') throw new Error('Cannot open input');
  });
  const player = create_mpv_engine();
  try {
    player.load({ url: '/movie', protocol: 'file', start: 120, subtitle: null, subtitles: [] });
    await vi.waitFor(() => expect(player.state()).toMatchObject({ waiting: false, error: expect.any(String) }));
  } finally {
    player.destroy();
  }
});

it('ignores stale mpv-event-ended from a replaced load and resolves subtitle URLs', async () => {
  vi.stubGlobal('window', { location: { href: 'http://localhost:3000/#/watch/tt1' } });
  let release_second_load!: () => void;
  let load_count = 0;
  bridge.mpv_send.mockImplementation(async ([method, args]) => {
    if (method === 'mpv-command' && args[0] === 'loadfile') {
      load_count += 1;
      if (load_count === 2) {
        await new Promise<void>(resolve => { release_second_load = resolve; });
      }
    }
  });

  const player = create_mpv_engine();
  try {
    player.load({ url: '/movie-1', protocol: 'file', start: 0, subtitle: null, subtitles: [] });
    await vi.waitFor(() => expect(load_count).toBe(1));

    player.load({
      url: '/movie-2',
      protocol: 'file',
      start: 0,
      subtitle: null,
      subtitles: [{ id: 1, url: '/api/sub/1.vtt', language: 'en', title: 'English' }],
    });
    await vi.waitFor(() => expect(load_count).toBe(2));

    bridge.handler?.(['mpv-event-ended', { reason: 'error' }]);
    expect(player.state().error).toBeNull();

    release_second_load();
    await Promise.resolve();
    bridge.handler?.(['mpv-prop-change', { name: 'track-list', data: [{ id: 1, type: 'audio' }] }]);
    expect(bridge.mpv_send).toHaveBeenCalledWith([
      'mpv-command',
      ['sub-add', 'http://localhost:3000/api/sub/1.vtt', 'auto', 'English', 'en'],
    ]);
  } finally {
    player.destroy();
  }
});
