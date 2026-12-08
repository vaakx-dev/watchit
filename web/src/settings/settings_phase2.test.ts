import { describe, expect, it } from 'vitest';
import { create_back_router } from '../navigation/back_handler';
import { build_diagnostics, redact_diagnostics } from './about/diagnostics';
import { matches_settings_query } from './search';
import { parse_backup_file } from './storage/storage_section';

describe('settings search matching', () => {
  it('matches all space-separated terms case-insensitively', () => {
    expect(matches_settings_query('Storage & Data Clear cached posters', 'clear posters')).toBe(true);
    expect(matches_settings_query('Storage & Data Clear cached posters', 'CACHE  data')).toBe(true);
    expect(matches_settings_query('Storage & Data Clear cached posters', 'clear subtitles')).toBe(false);
    expect(matches_settings_query('Anything', '   ')).toBe(true);
  });
});

describe('diagnostics redaction and assembly', () => {
  it('redacts secrets and user home paths', () => {
    const raw = 'token=abc123 path=C:\\Users\\alice\\watchit /home/bob/data pin:9999';
    const redacted = redact_diagnostics(raw);
    expect(redacted).not.toContain('abc123');
    expect(redacted).not.toContain('alice');
    expect(redacted).not.toContain('bob');
    expect(redacted).not.toContain('9999');
    expect(redacted).toContain('[redacted]');
  });

  it('respects toggleable diagnostic sections', () => {
    const text = build_diagnostics({
      version: '0.4.0',
      git_sha: 'abc1234',
      include_app: true,
      include_platform: false,
      include_route: false,
      note: 'Player stalled',
    });
    expect(text).toContain('Player stalled');
    expect(text).toContain('Watchit 0.4.0 (abc1234)');
    expect(text).not.toContain('Platform:');
    expect(text).not.toContain('Route:');
  });
});

describe('backup file validation', () => {
  it('accepts valid v1 Watchit backup with optional UTF-8 BOM', () => {
    const raw = '\uFEFF' + JSON.stringify({ app: 'watchit', format: 1, settings: {} });
    const parsed = parse_backup_file(raw);
    expect(parsed.ok).toBe(true);
  });

  it('rejects invalid JSON, foreign files, and newer formats', () => {
    expect(parse_backup_file('{bad').ok).toBe(false);
    expect(parse_backup_file(JSON.stringify({ app: 'other', format: 1 })).ok).toBe(false);
    const newer = parse_backup_file(JSON.stringify({ app: 'watchit', format: 99 }));
    expect(newer.ok).toBe(false);
    if (!newer.ok) expect(newer.error).toContain('newer version');
  });
});

describe('layered back dismissal router', () => {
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
