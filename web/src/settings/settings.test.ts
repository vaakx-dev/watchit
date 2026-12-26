import { describe, expect, it } from 'vitest';
import { build_diagnostics, extra_revision, redact_diagnostics } from './about/diagnostics';
import { parse_number_input, type NumberSpec } from './controls/number_input';
import { matches_settings_query } from './search';
import { toggle_schedule_day } from './speed/schedule_setting';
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

describe('numeric setting validation', () => {
  const gb = 1024 ** 3;
  const mb = 1024 ** 2;
  const budget_spec: NumberSpec = { id: 'disk_budget', label: 'Space', hint: '', unit: 'GB', scale: gb, min: 1, max: 100000, empty: 'No limit' };
  const rate_spec: NumberSpec = { id: 'max_download', label: 'Download', hint: '', unit: 'MB/s', scale: mb, min: 0.1, max: 4000, empty: 'No limit' };
  const minutes_spec: NumberSpec = { id: 'seed_minutes', label: 'Stop after', hint: '', unit: 'min', integer: true, min: 0, max: 525600, empty: 'Never' };

  it('rejects 0 on positive optional limits and suggests leaving empty', () => {
    const budget_zero = parse_number_input('0', budget_spec);
    expect('error' in budget_zero && budget_zero.error).toContain('leave empty for no limit');
    expect(parse_number_input('', budget_spec)).toEqual({ value: null });

    const rate_zero = parse_number_input('0', rate_spec);
    expect('error' in rate_zero && rate_zero.error).toContain('leave empty for no limit');
    expect(parse_number_input('', rate_spec)).toEqual({ value: null });
  });

  it('enforces upper bounds and integer rules', () => {
    expect('error' in parse_number_input('100001', budget_spec)).toBe(true);
    expect(parse_number_input('50', budget_spec)).toEqual({ value: 50 * gb });
    expect('error' in parse_number_input('4001', rate_spec)).toBe(true);
    expect(parse_number_input('25.5', rate_spec)).toEqual({ value: Math.round(25.5 * mb) });
    expect('error' in parse_number_input('525601', minutes_spec)).toBe(true);
    expect('error' in parse_number_input('12.5', minutes_spec)).toBe(true);
    expect(parse_number_input('0', minutes_spec)).toEqual({ value: 0 });
  });
});

describe('schedule day toggling', () => {
  it('allows unchecking the last day and re-adding days in sorted order', () => {
    expect(toggle_schedule_day([2], 2)).toEqual([]);
    expect(toggle_schedule_day([], 5)).toEqual([5]);
    expect(toggle_schedule_day([5, 1], 3)).toEqual([1, 3, 5]);
  });
});
