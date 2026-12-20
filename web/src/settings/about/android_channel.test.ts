import { afterAll, beforeEach, expect, it, vi } from 'vitest';

vi.hoisted(() => vi.resetModules());
vi.mock('../../platform/platform', () => ({ IS_ANDROID_TAURI: true, IS_DESKTOP: false }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('react', () => ({ useSyncExternalStore: (_subscribe: unknown, snapshot: () => unknown) => snapshot() }));

import { invoke } from '@tauri-apps/api/core';
import { apply_app_update, check_for_app_updates, download_app_update, select_update_channel, use_update_state } from './updater_store';

beforeEach(() => { vi.mocked(invoke).mockReset(); });

afterAll(() => {
  vi.doUnmock('react');
  vi.doUnmock('../../platform/platform');
  vi.doUnmock('@tauri-apps/api/core');
  vi.resetModules();
});

const offer = {
  channel: 'stable', current_version: '0.5.4-nightly.202612070300.abc1234', available: true,
  latest_version: '0.5.5', tag: 'v0.5.5', release_notes: 'Stable update',
  published_at: '2026-12-07', download_url: 'https://example.invalid/stable.apk',
};

it('preserves the Android offer when a check is requested during an APK download', async () => {
  const command = vi.mocked(invoke);
  command.mockResolvedValueOnce(offer);
  await check_for_app_updates();
  const available = use_update_state();
  expect(available).toMatchObject({ status: 'available', available_version: offer.latest_version, download_url: offer.download_url });

  let finish!: () => void;
  command.mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve; }));
  const download = download_app_update();
  const downloading = use_update_state();
  expect(downloading.status).toBe('downloading');
  expect(command).toHaveBeenLastCalledWith('download_android_update', { url: offer.download_url });
  await check_for_app_updates();
  expect.soft(command).toHaveBeenCalledTimes(2);
  expect.soft(use_update_state()).toBe(downloading);
  finish();
  await download;
  expect(use_update_state()).toEqual({ ...available, status: 'ready' });
});

it('clears Android offers before a channel check and ignores late results after switching again', async () => {
  const command = vi.mocked(invoke);
  command.mockResolvedValueOnce(offer);
  await check_for_app_updates();
  expect(use_update_state()).toMatchObject({ channel: 'stable', status: 'available', download_url: offer.download_url });

  let finish!: (value: unknown) => void;
  command.mockReturnValueOnce(new Promise(resolve => { finish = resolve; }));
  const pending = select_update_channel('nightly');
  const cleared = {
    current_version: offer.current_version, available_version: null, notes: '', published_at: null,
    download_url: null, tag: null, checked_at: null, progress: null,
  };
  expect(command).toHaveBeenLastCalledWith('check_android_update', { channel: 'nightly', switched: true });
  expect(use_update_state()).toMatchObject({ ...cleared, status: 'checking', channel: 'nightly' });
  command.mockRejectedValueOnce(new Error('Offline'));
  await select_update_channel('stable');
  finish({ ...offer, channel: 'nightly' });
  await pending;
  expect(use_update_state()).toMatchObject({ ...cleared, status: 'error', channel: 'stable', error: 'Offline' });
  await apply_app_update();
  expect(command).toHaveBeenCalledTimes(3);
});
