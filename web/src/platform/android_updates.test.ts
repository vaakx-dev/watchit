import { describe, expect, it } from 'vitest';
import {
  format_install_error,
  read_android_update_channel,
  step_from_update_info,
  trim_release_notes,
  write_android_update_channel,
  type AndroidUpdateInfo,
} from './android_updates';

function memory_storage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => { map.set(key, value); },
  };
}

function sample_info(overrides: Partial<AndroidUpdateInfo> = {}): AndroidUpdateInfo {
  return {
    available: true,
    channel: 'stable',
    current_version: '0.1.6',
    latest_version: '0.2.0',
    tag: 'v0.2.0',
    release_notes: 'Added Watch Party and Android auto-updates.',
    download_url: 'https://github.com/vaakx-dev/watchit/releases/download/v0.2.0/watchit.apk',
    asset_name: 'watchit.apk',
    published_at: '2026-12-06T00:00:00Z',
    ...overrides,
  };
}

describe('android updates channel persistence and state handling', () => {
  it('defaults to stable and persists nightly channel selection', () => {
    const store = memory_storage();
    expect(read_android_update_channel(store)).toBe('stable');

    write_android_update_channel('nightly', store);
    expect(read_android_update_channel(store)).toBe('nightly');

    store.setItem('watchit.android.update_channel', 'beta');
    expect(read_android_update_channel(store)).toBe('stable');
  });

  it('transitions to available only when an update and download URL are present', () => {
    const ready = sample_info();
    expect(step_from_update_info(ready)).toEqual({ kind: 'available', info: ready });

    const no_asset = sample_info({ download_url: null });
    expect(step_from_update_info(no_asset)).toEqual({ kind: 'current', info: no_asset });

    const current = sample_info({ available: false });
    expect(step_from_update_info(current)).toEqual({ kind: 'current', info: current });
  });

  it('formats install permission errors with actionable Android recovery text', () => {
    expect(format_install_error('REQUEST_INSTALL_PACKAGES permission denied')).toContain('Install unknown apps');
    expect(format_install_error(new Error('Unknown sources not allowed'))).toContain('Install unknown apps');
    expect(format_install_error('install_packages blocked')).toContain('Install unknown apps');
    expect(format_install_error('Command check_android_update not allowed. Permissions associated with this command: ...'))
      .toBe('Command check_android_update not allowed. Permissions associated with this command: ...');
    expect(format_install_error(new Error('Permission denied by ACL'))).toBe('Permission denied by ACL');
    expect(format_install_error(new Error('Network timeout'))).toBe('Network timeout');
  });

  it('trims long release notes and leaves short notes intact', () => {
    expect(trim_release_notes('  Bug fixes.  ', 50)).toEqual({ preview: 'Bug fixes.', truncated: false });

    const long = 'A'.repeat(300);
    const trimmed = trim_release_notes(long, 100);
    expect(trimmed.truncated).toBe(true);
    expect(trimmed.preview.length).toBe(101);
    expect(trimmed.preview.endsWith('…')).toBe(true);
  });
});
