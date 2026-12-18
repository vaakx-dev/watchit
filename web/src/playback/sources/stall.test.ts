import { describe, expect, it } from 'vitest';
import type { Transfer } from '../../torrents/types';
import { is_stalled, MIN_STREAM_BPS, STALL_SECONDS, stall_delay_ms } from './use_stall_fallback';

function make_transfer(overrides: Partial<Transfer> = {}): Transfer {
  return {
    id: 'tr-1',
    info_hash: 'abc123',
    name: 'Episode 1',
    title_id: 'tt1234567:1:1',
    kind: 'stream',
    state: 'downloading',
    error: null,
    files: [],
    size_bytes: 1_000_000_000,
    downloaded_bytes: 5_000_000,
    progress: 0.005,
    download_bps: MIN_STREAM_BPS * 4,
    upload_bps: 0,
    peers: 8,
    eta_seconds: 120,
    added_at: 1000,
    notify_when_ready: false,
    pinned: false,
    readiness: { state: 'waiting', ready_in_seconds: 10, bitrate_bps: 2_000_000 },
    queue_position: 0,
    ...overrides,
  };
}

describe('stall detection', () => {
  it('treats missing, metadata, paused, and zero-peer transfers as stalled with standard delay', () => {
    expect(stall_delay_ms(null)).toBe(STALL_SECONDS * 1000);
    expect(stall_delay_ms(make_transfer({ state: 'metadata', download_bps: MIN_STREAM_BPS * 2 }))).toBe(STALL_SECONDS * 1000);
    expect(stall_delay_ms(make_transfer({ state: 'paused', download_bps: MIN_STREAM_BPS * 2 }))).toBe(STALL_SECONDS * 1000);
    expect(stall_delay_ms(make_transfer({ peers: 0, downloaded_bytes: 0, download_bps: 0 }))).toBe(STALL_SECONDS * 1000);
  });

  it('detects low-throughput stalls even when peers and bytes are non-zero', () => {
    const trickle = make_transfer({ peers: 2, downloaded_bytes: 256_000, download_bps: MIN_STREAM_BPS - 1 });
    expect(is_stalled(trickle)).toBe(true);
    expect(stall_delay_ms(trickle)).toBe(STALL_SECONDS * 1000);

    const healthy = make_transfer({ peers: 2, downloaded_bytes: 256_000, download_bps: MIN_STREAM_BPS });
    expect(is_stalled(healthy)).toBe(false);
    expect(stall_delay_ms(healthy)).toBeNull();
  });

  it('falls back immediately when transfer enters error state', () => {
    const failed = make_transfer({ state: 'error', error: 'tracker failed' });
    expect(is_stalled(failed)).toBe(true);
    expect(stall_delay_ms(failed)).toBe(0);
  });

  it('never marks completed, seeding, or ready transfers as stalled', () => {
    expect(is_stalled(make_transfer({ state: 'completed', peers: 0, download_bps: 0 }))).toBe(false);
    expect(is_stalled(make_transfer({ state: 'seeding', peers: 0, download_bps: 0 }))).toBe(false);
    expect(is_stalled(make_transfer({ readiness: { state: 'ready', ready_in_seconds: 0, bitrate_bps: 2_000_000 }, download_bps: 0 }))).toBe(false);
  });

  it('satisfies stall threshold invariants across generated transfers', () => {
    const states: Transfer['state'][] = ['metadata', 'queued', 'downloading', 'paused', 'moving', 'seeding', 'completed', 'error'];
    const readiness_states: Transfer['readiness']['state'][] = ['ready', 'waiting', 'unknown'];

    for (const state of states) {
      for (const ready of readiness_states) {
        for (const bps of [0, 1024, MIN_STREAM_BPS - 1, MIN_STREAM_BPS, MIN_STREAM_BPS * 10]) {
          const transfer = make_transfer({
            state,
            download_bps: bps,
            peers: 3,
            downloaded_bytes: 100_000,
            readiness: { state: ready, ready_in_seconds: null, bitrate_bps: null },
          });
          if (state === 'completed' || state === 'seeding' || ready === 'ready') {
            expect(is_stalled(transfer)).toBe(false);
            expect(stall_delay_ms(transfer)).toBeNull();
          } else if (state === 'error') {
            expect(stall_delay_ms(transfer)).toBe(0);
          } else if (bps < MIN_STREAM_BPS) {
            expect(is_stalled(transfer)).toBe(true);
          }
        }
      }
    }
  });
});
