import { describe, expect, it } from 'vitest';
import { build_diagnostics, extra_revision, redact_diagnostics } from './about/diagnostics';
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
  it('shows only revision information missing from the version', () => {
    const nightly = '0.5.4-nightly.202612191200.abc12345';
    expect(extra_revision(nightly, 'abc1234')).toBe('');
    expect(extra_revision('0.5.4-nightly.202612191200.g0123456', '0123456789abcdef')).toBe('');
    expect(extra_revision(nightly, 'abc12345')).toBe('');
    expect(extra_revision(nightly, 'abc1234567890abcdef1234567890abcdef12345')).toBe('');
    expect(extra_revision(nightly, 'def1234')).toBe('def1234');
    expect(extra_revision('0.5.4', 'abc1234')).toBe('abc1234');
    expect(extra_revision('0.5.4', 'dev')).toBe('dev');
  });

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
