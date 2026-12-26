import { describe, expect, it } from 'vitest';
import type { RoomState } from '../../generated/party/RoomState';
import {
  CATCH_UP_RATE,
  compute_clock_sample,
  decide_sync_action,
  expected_room_position,
  merge_clock_offset,
  NORMAL_RATE,
  party_ws_url,
  SLOW_DOWN_RATE,
  waiting_label,
} from './sync';

function room(overrides: Partial<RoomState> = {}): RoomState {
  return {
    room_id: 'room-1',
    mode: 'p2p',
    invite_code: 'WP1-TEST',
    short_code: 'K9M-4XQ',
    host_id: 'peer-1',
    peers: [
      { id: 'peer-1', name: 'Alex', waiting: false, pos: 100 },
      { id: 'peer-2', name: 'Sam', waiting: false, pos: 100 },
    ],
    waiting_peers: [],
    playing: true,
    anchor_pos: 100,
    anchor_unix_ms: 10_000,
    title_id: 'tt123',
    info_hash: null,
    duration: 3600,
    anyone_can_control: false,
    ...overrides,
  };
}

describe('watch party sync math', () => {
  it('computes NTP clock offset and weights lower-RTT samples', () => {
    const sample = compute_clock_sample(1000, 1550, 1100);
    expect(sample.rtt_ms).toBe(100);
    expect(sample.offset_ms).toBe(500);

    const first = merge_clock_offset(null, sample);
    const spiky = merge_clock_offset(first, { rtt_ms: 600, offset_ms: 900 });
    expect(spiky.best_rtt_ms).toBe(100);
    expect(spiky.offset_ms).toBeCloseTo(560, 1);

    const fast = merge_clock_offset(first, { rtt_ms: 40, offset_ms: 520 });
    expect(fast.best_rtt_ms).toBe(40);
    expect(fast.offset_ms).toBeCloseTo(510, 1);
  });

  it('pauses when room is paused or any peer is waiting', () => {
    expect(decide_sync_action({
      state: room({ playing: false }),
      local_pos: 100,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 0,
    })).toEqual({ kind: 'pause' });

    expect(decide_sync_action({
      state: room({ waiting_peers: ['peer-2'] }),
      local_pos: 100,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 0,
    })).toEqual({ kind: 'pause' });

    expect(decide_sync_action({
      state: room({ playing: false, anchor_pos: 250 }),
      local_pos: 100,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 0,
    })).toEqual({ kind: 'pause', seek_pos: 250 });

    expect(decide_sync_action({
      state: room({ playing: false, anchor_pos: 250 }),
      local_pos: 100,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 11_000,
    })).toEqual({ kind: 'pause' });
  });

  it('keeps 1.0x inside 150ms deadband and nudges rate for 150ms–1500ms drift', () => {
    const state = room({ anchor_pos: 100, anchor_unix_ms: 10_000 });

    expect(decide_sync_action({
      state,
      local_pos: 101.9,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 0,
    })).toMatchObject({ kind: 'rate', rate: NORMAL_RATE });

    expect(decide_sync_action({
      state,
      local_pos: 101.4,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 0,
    })).toMatchObject({ kind: 'rate', rate: CATCH_UP_RATE });

    expect(decide_sync_action({
      state,
      local_pos: 102.6,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 0,
    })).toMatchObject({ kind: 'rate', rate: SLOW_DOWN_RATE });
  });

  it('hard-seeks above 1.5s drift and respects the 2s cooldown', () => {
    const state = room({ anchor_pos: 100, anchor_unix_ms: 10_000 });

    expect(decide_sync_action({
      state,
      local_pos: 95,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 9_000,
    })).toMatchObject({ kind: 'seek', pos: 102 });

    expect(decide_sync_action({
      state,
      local_pos: 95,
      now_unix_ms: 12_000,
      clock_offset_ms: 0,
      last_hard_seek_ms: 10_800,
    })).toMatchObject({ kind: 'rate', rate: CATCH_UP_RATE });
  });

  it('clamps expected room position to duration and formats waiting labels and ws URLs', () => {
    expect(expected_room_position(room({ anchor_pos: 3595, duration: 3600 }), 20_000, 0)).toBe(3600);
    expect(waiting_label(room())).toBeNull();
    expect(waiting_label(room({ waiting_peers: ['peer-1'] }))).toBe('Waiting for Alex…');
    expect(waiting_label(room({ waiting_peers: ['peer-1', 'peer-2'] }))).toBe('Waiting for Alex +1…');
    expect(party_ws_url('/api/party/ws?token=abc', 'https://home.ts.net/#/watch/tt1')).toBe('wss://home.ts.net/api/party/ws?token=abc');
    expect(party_ws_url('/api/party/ws?token=abc', 'http://192.168.1.50:3000/')).toBe('ws://192.168.1.50:3000/api/party/ws?token=abc');
  });
});
