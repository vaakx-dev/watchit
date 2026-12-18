import { afterEach, expect, it, vi } from 'vitest';
import type { MpvMessage } from '../mpv_bridge';
import { create_mpv_engine } from '../mpv_engine';

const bridge = vi.hoisted(() => ({
  mpv_listen: vi.fn(async () => () => undefined),
  mpv_send: vi.fn<(message: MpvMessage) => Promise<void>>(),
}));

vi.mock('../mpv_bridge', () => bridge);

afterEach(() => {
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
