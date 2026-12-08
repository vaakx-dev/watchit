import { describe, expect, it } from 'vitest';
import type { DesktopUpdateState } from '../../desktop/updater';
import type { AndroidUpdateInfo } from '../../platform/android_updates';
import {
  error_heading,
  format_bytes,
  has_pending_update,
  map_android_info,
  map_desktop_state,
  parse_release_notes,
  read_android_auto_check,
  write_android_auto_check,
  type UpdateStatus,
} from './updater_store';

function memory_storage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => { map.set(key, value); },
  };
}

function desktop_snapshot(overrides: Partial<DesktopUpdateState> = {}): DesktopUpdateState {
  return {
    current_version: '0.4.0',
    channel: 'stable',
    auto_check: true,
    status: 'available',
    available_version: '0.4.1',
    body: '- Unified updater\n- Faster playback',
    published_at: '2026-12-07T18:00:00Z',
    progress: null,
    error: null,
    ...overrides,
  };
}

function android_info(overrides: Partial<AndroidUpdateInfo> = {}): AndroidUpdateInfo {
  return {
    available: true,
    channel: 'nightly',
    current_version: '0.4.0',
    latest_version: '0.4.0-nightly.abc1234',
    tag: 'nightly',
    release_notes: '* Build from main\n* Fixed resume',
    download_url: 'https://github.com/vaakx-dev/watchit/releases/download/nightly/watchit-android-nightly.apk',
    asset_name: 'watchit-android-nightly.apk',
    published_at: '2026-12-07T18:00:00Z',
    ...overrides,
  };
}

describe('unified updater store helpers', () => {
  it('flags pending updates only for available and ready states', () => {
    const statuses: UpdateStatus[] = ['idle', 'checking', 'up_to_date', 'available', 'downloading', 'ready', 'error'];
    const pending = statuses.filter(status => has_pending_update({ status }));
    expect(pending).toEqual(['available', 'ready']);
  });

  it('maps desktop stable and nightly states into unified snapshots', () => {
    const stable = map_desktop_state(desktop_snapshot(), null);
    expect(stable.platform).toBe('desktop');
    expect(stable.tag).toBe('v0.4.1');
    expect(stable.checked_at).not.toBeNull();

    const nightly = map_desktop_state(
      desktop_snapshot({
        channel: 'nightly',
        available_version: '0.4.0-nightly.202612071800.abc1234',
        status: 'downloading',
        progress: { downloaded: 512, total: 1024, percent: 50 },
      }),
      1234,
    );
    expect(nightly.tag).toBe('nightly');
    expect(nightly.checked_at).toBe(1234);
    expect(nightly.progress?.percent).toBe(50);
  });

  it('maps android update info and falls back to up_to_date without a download url', () => {
    const available = map_android_info(android_info(), true, 9000);
    expect(available.status).toBe('available');
    expect(available.available_version).toBe('0.4.0-nightly.abc1234');
    expect(available.tag).toBe('nightly');

    const missing_asset = map_android_info(android_info({ download_url: null }), false, 9000);
    expect(missing_asset.status).toBe('up_to_date');
    expect(missing_asset.available_version).toBeNull();
    expect(missing_asset.auto_check).toBe(false);
  });

  it('parses markdown and numbered release note lines cleanly', () => {
    expect(parse_release_notes('- First item\n* Second item\n1. Third item\n\n  Plain line  ')).toEqual([
      'First item',
      'Second item',
      'Third item',
      'Plain line',
    ]);
  });

  it('formats byte counts across B, KB, and MB ranges', () => {
    expect(format_bytes(512)).toBe('512 B');
    expect(format_bytes(2048)).toBe('2 KB');
    expect(format_bytes(44_145_050)).toBe('42.1 MB');
  });

  it('persists android auto-check preference with true default', () => {
    const store = memory_storage();
    expect(read_android_auto_check(store)).toBe(true);

    write_android_auto_check(false, store);
    expect(read_android_auto_check(store)).toBe(false);

    write_android_auto_check(true, store);
    expect(read_android_auto_check(store)).toBe(true);
  });

  it('tracks error stage and picks matching error headings', () => {
    const download_err = map_desktop_state(
      desktop_snapshot({ status: 'error', error: 'connection reset' }),
      null,
      'download',
    );
    expect(download_err.error_stage).toBe('download');
    expect(error_heading(download_err.error_stage)).toBe('Update download failed');

    const persisted_install_err = map_desktop_state(
      desktop_snapshot({ status: 'error', error: 'Update installation failed: access denied' }),
      null,
    );
    expect(persisted_install_err.error_stage).toBe('install');
    expect(error_heading(persisted_install_err.error_stage)).toBe('Update install failed');

    const unknown_err = map_desktop_state(
      desktop_snapshot({ status: 'error', error: 'unexpected failure' }),
      null,
    );
    expect(unknown_err.error_stage).toBeNull();
    expect(error_heading(unknown_err.error_stage)).toBe('Update failed');
    expect(error_heading('check')).toBe('Update check failed');
  });
});
