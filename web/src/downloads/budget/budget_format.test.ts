import { describe, expect, it } from 'vitest';
import type { BudgetCheck, Transfer } from '../../torrents/types';
import { banner_groups } from './budget_banner';
import { budget_can_raise, budget_input_spec, budget_summary, drive_label, parse_budget_input, validate_budget_input } from './budget_format';

const GIB = 1024 ** 3;
const MIB = 1024 ** 2;

function make_check(overrides: Partial<BudgetCheck> = {}): BudgetCheck {
  return {
    status: 'budget_exceeded',
    drive: 'D:\\',
    required_bytes: 12 * GIB,
    used_bytes: 40 * GIB,
    pending_bytes: 0,
    projected_bytes: 52 * GIB,
    budget_bytes: 50 * GIB,
    shortfall_bytes: 2 * GIB,
    recommended_budget_bytes: 52 * GIB,
    free_bytes: 200 * GIB,
    needed_disk_bytes: 12 * GIB,
    disk_shortfall_bytes: 0,
    ...overrides,
  };
}

function make_blocked(id: string, storage_block: 'disk_budget' | 'disk_space'): Transfer {
  return {
    id,
    info_hash: id,
    name: `Transfer ${id}`,
    title_id: 'tt0000001',
    kind: 'download',
    state: 'queued',
    error: 'Waiting',
    storage_block,
    files: [],
    size_bytes: 5 * GIB,
    downloaded_bytes: 0,
    progress: 0,
    download_bps: 0,
    upload_bps: 0,
    peers: 0,
    eta_seconds: null,
    readiness: { state: 'unknown', ready_in_seconds: null, bitrate_bps: null },
    queue_position: 0,
    pinned: false,
    notify_when_ready: false,
    added_at: 1,
  };
}

describe('budget_format', () => {
  it('selects matching units and parses user input back to bytes', () => {
    const gb = budget_input_spec(52 * GIB);
    expect(gb).toEqual({ unit: 'GB', scale: GIB, initial: '52', step: '1' });
    expect(parse_budget_input('55.5', gb.scale)).toBe(Math.round(55.5 * GIB));

    const mb = budget_input_spec(12 * MIB + 1);
    expect(mb).toEqual({ unit: 'MB', scale: MIB, initial: '13', step: '1' });
    expect(parse_budget_input('0', mb.scale)).toBeNull();
    expect(parse_budget_input('-5', mb.scale)).toBeNull();
    expect(parse_budget_input('abc', mb.scale)).toBeNull();
  });

  it('only allows raising budget when physical disk space is sufficient', () => {
    expect(budget_can_raise('budget_exceeded')).toBe(true);
    expect(budget_can_raise('disk_space_insufficient')).toBe(false);
    expect(budget_can_raise('both_exceeded')).toBe(false);
    expect(budget_can_raise('ok')).toBe(false);
  });

  it('distinguishes budget warnings from disk space shortfalls without calling drives full', () => {
    expect(drive_label('D:\\')).toBe('D:');
    expect(drive_label('/')).toBe('/');

    const budget_msg = budget_summary(make_check(), 'Sample Film', 'enqueue');
    expect(budget_msg).toContain('Sample Film');
    expect(budget_msg).toContain('storage budget');
    expect(budget_msg).not.toContain('52 GB');

    const disk_msg = budget_summary(make_check({
      status: 'disk_space_insufficient',
      budget_bytes: null,
      shortfall_bytes: 0,
      free_bytes: 409 * GIB,
      needed_disk_bytes: 500 * GIB,
      disk_shortfall_bytes: 91 * GIB,
    }), 'Sample Film', 'enqueue');
    expect(disk_msg).toContain('91 GB more free space on D:');
    expect(disk_msg.toLowerCase()).not.toContain('full');
    expect(disk_msg).not.toContain('budget');

    const both_msg = budget_summary(make_check({
      status: 'both_exceeded',
      free_bytes: 409 * GIB,
      needed_disk_bytes: 500 * GIB,
      disk_shortfall_bytes: 91 * GIB,
    }), 'Sample Film', 'enqueue');
    expect(both_msg).toContain('91 GB more free space on D:');
    expect(both_msg).toContain('storage budget');
    expect(both_msg.toLowerCase()).not.toContain('full');
  });

  it('shows banners only for bulk blocks or single blocks hidden by filters', () => {
    const first = make_blocked('one', 'disk_budget');
    const second = make_blocked('two', 'disk_budget');
    const disk_only = make_blocked('three', 'disk_space');

    expect(banner_groups([first], [first])).toEqual({ budget: [], disk: [] });
    expect(banner_groups([first], [])).toEqual({ budget: [first], disk: [] });
    expect(banner_groups([first, second], [first, second])).toEqual({ budget: [first, second], disk: [] });
    expect(banner_groups([disk_only], [disk_only])).toEqual({ budget: [], disk: [] });
    expect(banner_groups([disk_only], [])).toEqual({ budget: [], disk: [disk_only] });
  });

  it('validates budget raise bounds against minimum required bytes and max cap', () => {
    const spec = budget_input_spec(52 * GIB);
    expect('error' in validate_budget_input('0', spec, 52 * GIB)).toBe(true);
    expect('error' in validate_budget_input('50', spec, 52 * GIB)).toBe(true);
    expect('error' in validate_budget_input('100001', spec, 52 * GIB)).toBe(true);
    expect(validate_budget_input('60', spec, 52 * GIB)).toEqual({ bytes: 60 * GIB });
  });
});
