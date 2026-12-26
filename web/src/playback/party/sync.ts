import type { RoomState } from '../../generated/party/RoomState';

export const DEADBAND_SECS = 0.15;
export const HARD_SEEK_SECS = 1.5;
export const HARD_SEEK_COOLDOWN_MS = 2000;
export const CATCH_UP_RATE = 1.04;
export const SLOW_DOWN_RATE = 0.96;
export const NORMAL_RATE = 1.0;

export interface ClockSample {
  rtt_ms: number;
  offset_ms: number;
}

export interface ClockEstimate {
  offset_ms: number;
  best_rtt_ms: number;
}

export type SyncDecision =
  | { kind: 'pause'; seek_pos?: number }
  | { kind: 'seek'; pos: number; drift: number }
  | { kind: 'rate'; rate: number; drift: number };

export interface SyncInput {
  state: RoomState;
  local_pos: number;
  now_unix_ms: number;
  clock_offset_ms: number;
  last_hard_seek_ms: number;
}

export function compute_clock_sample(client_sent_ms: number, server_unix_ms: number, client_recv_ms: number): ClockSample {
  const rtt_ms = Math.max(0, client_recv_ms - client_sent_ms);
  const midpoint_ms = client_sent_ms + rtt_ms / 2;
  return { rtt_ms, offset_ms: server_unix_ms - midpoint_ms };
}

export function merge_clock_offset(current: ClockEstimate | null, sample: ClockSample): ClockEstimate {
  if (!current) return { offset_ms: sample.offset_ms, best_rtt_ms: sample.rtt_ms };
  if (sample.rtt_ms <= current.best_rtt_ms * 1.25 + 20) {
    return {
      offset_ms: current.offset_ms * 0.5 + sample.offset_ms * 0.5,
      best_rtt_ms: Math.min(current.best_rtt_ms, sample.rtt_ms),
    };
  }
  return {
    offset_ms: current.offset_ms * 0.85 + sample.offset_ms * 0.15,
    best_rtt_ms: current.best_rtt_ms,
  };
}

export function expected_room_position(state: RoomState, now_unix_ms: number, clock_offset_ms: number): number {
  const raw = state.playing && state.waiting_peers.length === 0
    ? state.anchor_pos + (now_unix_ms + clock_offset_ms - state.anchor_unix_ms) / 1000
    : state.anchor_pos;
  const clamped_low = Math.max(0, raw);
  return state.duration !== null && state.duration > 0 ? Math.min(clamped_low, state.duration) : clamped_low;
}

export function decide_sync_action(input: SyncInput): SyncDecision {
  const { state, local_pos, now_unix_ms, clock_offset_ms, last_hard_seek_ms } = input;
  const target = expected_room_position(state, now_unix_ms, clock_offset_ms);
  const drift = target - local_pos;
  const abs_drift = Math.abs(drift);

  if (!state.playing || state.waiting_peers.length > 0) {
    if (abs_drift > DEADBAND_SECS && now_unix_ms - last_hard_seek_ms >= HARD_SEEK_COOLDOWN_MS) {
      return { kind: 'pause', seek_pos: target };
    }
    return { kind: 'pause' };
  }

  if (abs_drift > HARD_SEEK_SECS) {
    if (now_unix_ms - last_hard_seek_ms >= HARD_SEEK_COOLDOWN_MS) {
      return { kind: 'seek', pos: target, drift };
    }
    return { kind: 'rate', rate: drift > 0 ? CATCH_UP_RATE : SLOW_DOWN_RATE, drift };
  }

  if (abs_drift < DEADBAND_SECS) {
    return { kind: 'rate', rate: NORMAL_RATE, drift };
  }

  return { kind: 'rate', rate: drift > 0 ? CATCH_UP_RATE : SLOW_DOWN_RATE, drift };
}

export function waiting_label(state: RoomState): string | null {
  if (state.waiting_peers.length === 0) return null;
  const names = state.waiting_peers
    .map(id => state.peers.find(peer => peer.id === id)?.name)
    .filter((name): name is string => Boolean(name));
  if (names.length === 0) return 'Waiting for peers…';
  if (names.length === 1) return `Waiting for ${names[0]}…`;
  return `Waiting for ${names[0]} +${names.length - 1}…`;
}

export function party_ws_url(ws_url: string, location_href: string): string {
  const base = new URL(location_href);
  const resolved = new URL(ws_url, base);
  resolved.protocol = resolved.protocol === 'https:' ? 'wss:' : 'ws:';
  return resolved.href;
}
