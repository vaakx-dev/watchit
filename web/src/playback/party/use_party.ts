import { useCallback, useEffect, useRef, useState } from 'react';
import { error_message, read } from '../../catalog/client';
import type { ClientMessage } from '../../generated/party/ClientMessage';
import type { IntentAction } from '../../generated/party/IntentAction';
import type { PartyToken } from '../../generated/party/PartyToken';
import type { RoomState } from '../../generated/party/RoomState';
import type { ServerMessage } from '../../generated/party/ServerMessage';
import { compute_clock_sample, merge_clock_offset, party_ws_url, type ClockEstimate } from './sync';

const PING_INTERVAL_MS = 5000;
const BUFFER_DEBOUNCE_MS = 400;
const NAME_STORAGE_KEY = 'watchit.party.name';

export type PartyStatus = 'idle' | 'connecting' | 'connected';

export interface CreatePartyOptions {
  name: string;
  title_id: string | null;
  info_hash: string | null;
  duration: number | null;
  anyone_can_control: boolean;
}

export interface JoinPartyOptions {
  code: string;
  name: string;
}

export interface PartyController {
  status: PartyStatus;
  state: RoomState | null;
  peer_id: string | null;
  is_host: boolean;
  can_control: boolean;
  clock_offset_ms: number;
  error: string | null;
  saved_name: string;
  create_party: (options: CreatePartyOptions) => Promise<void>;
  join_party: (options: JoinPartyOptions) => Promise<void>;
  leave_party: () => void;
  send_intent: (action: IntentAction, pos: number | null) => void;
  report_buffer: (waiting: boolean, pos: number) => void;
  send_media: (title_id: string, info_hash: string | null, duration: number | null) => void;
  set_anyone_can_control: (anyone_can_control: boolean) => void;
  clear_error: () => void;
}

function load_saved_name(): string {
  try {
    return window.localStorage.getItem(NAME_STORAGE_KEY) ?? '';
  } catch {
    return '';
  }
}

function persist_name(name: string) {
  try {
    window.localStorage.setItem(NAME_STORAGE_KEY, name);
  } catch {
    undefined;
  }
}

export function use_party(current_title_id: string): PartyController {
  const [status, set_status] = useState<PartyStatus>('idle');
  const [state, set_state] = useState<RoomState | null>(null);
  const [peer_id, set_peer_id] = useState<string | null>(null);
  const [clock_offset_ms, set_clock_offset_ms] = useState(0);
  const [error, set_error] = useState<string | null>(null);
  const [saved_name, set_saved_name] = useState(load_saved_name);

  const socket_ref = useRef<WebSocket | null>(null);
  const ping_timer = useRef(0);
  const buffer_timer = useRef(0);
  const last_buffer_sent = useRef<boolean | null>(null);
  const clock_ref = useRef<ClockEstimate | null>(null);
  const current_title_ref = useRef(current_title_id);
  current_title_ref.current = current_title_id;

  const send_raw = useCallback((message: ClientMessage) => {
    const socket = socket_ref.current;
    if (!socket || socket.readyState !== WebSocket.OPEN) return;
    socket.send(JSON.stringify(message));
  }, []);

  const teardown = useCallback(() => {
    window.clearInterval(ping_timer.current);
    window.clearTimeout(buffer_timer.current);
    last_buffer_sent.current = null;
    clock_ref.current = null;
    const socket = socket_ref.current;
    socket_ref.current = null;
    if (socket && (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)) {
      socket.onclose = null;
      socket.close();
    }
    set_status('idle');
    set_state(null);
    set_peer_id(null);
    set_clock_offset_ms(0);
  }, []);

  useEffect(() => teardown, [teardown]);

  const apply_room_state = useCallback((next: RoomState) => {
    set_state(next);
    if (next.title_id && next.title_id !== current_title_ref.current) {
      window.location.hash = `#/watch/${encodeURIComponent(next.title_id)}`;
    }
  }, []);

  const connect_with = useCallback(async (initial_message: ClientMessage) => {
    teardown();
    set_error(null);
    set_status('connecting');
    try {
      const token = await read<PartyToken>('/api/party/token');
      const socket = new WebSocket(party_ws_url(token.ws_url, window.location.href));
      socket_ref.current = socket;

      socket.onopen = () => {
        if (socket_ref.current !== socket) return;
        socket.send(JSON.stringify(initial_message));
        socket.send(JSON.stringify({ type: 'ping', client_unix_ms: Date.now() } satisfies ClientMessage));
        ping_timer.current = window.setInterval(() => {
          send_raw({ type: 'ping', client_unix_ms: Date.now() });
        }, PING_INTERVAL_MS);
      };

      socket.onmessage = event => {
        if (socket_ref.current !== socket || typeof event.data !== 'string') return;
        let parsed: ServerMessage;
        try {
          parsed = JSON.parse(event.data) as ServerMessage;
        } catch {
          return;
        }
        switch (parsed.type) {
          case 'joined':
            set_status('connected');
            set_peer_id(parsed.peer_id);
            apply_room_state(parsed.state);
            return;
          case 'state':
            apply_room_state(parsed.state);
            return;
          case 'pong': {
            const sample = compute_clock_sample(parsed.client_unix_ms, parsed.server_unix_ms, Date.now());
            const merged = merge_clock_offset(clock_ref.current, sample);
            clock_ref.current = merged;
            set_clock_offset_ms(merged.offset_ms);
            return;
          }
          case 'left':
            teardown();
            if (parsed.reason) set_error(parsed.reason);
            return;
          case 'error':
            set_error(parsed.message);
            if (!peer_id) {
              set_status(current => current === 'connecting' ? 'idle' : current);
            }
            return;
        }
      };

      socket.onerror = () => {
        if (socket_ref.current !== socket) return;
        set_error('Watch Party connection failed.');
      };

      socket.onclose = () => {
        if (socket_ref.current !== socket) return;
        teardown();
      };
    } catch (cause) {
      teardown();
      set_error(error_message(cause));
    }
  }, [apply_room_state, peer_id, send_raw, teardown]);

  const create_party = useCallback(async (options: CreatePartyOptions) => {
    const clean_name = options.name.trim() || 'Host';
    persist_name(clean_name);
    set_saved_name(clean_name);
    await connect_with({
      type: 'create',
      mode: 'p2p',
      name: clean_name,
      title_id: options.title_id,
      info_hash: options.info_hash,
      duration: options.duration,
      anyone_can_control: options.anyone_can_control,
    });
  }, [connect_with]);

  const join_party = useCallback(async (options: JoinPartyOptions) => {
    const clean_code = options.code.trim();
    if (!clean_code) {
      set_error('Enter an invite code or short code.');
      return;
    }
    const clean_name = options.name.trim() || 'Guest';
    persist_name(clean_name);
    set_saved_name(clean_name);
    await connect_with({
      type: 'join',
      code: clean_code,
      name: clean_name,
    });
  }, [connect_with]);

  const leave_party = useCallback(() => {
    send_raw({ type: 'leave' });
    teardown();
    set_error(null);
  }, [send_raw, teardown]);

  const send_intent = useCallback((action: IntentAction, pos: number | null) => {
    send_raw({ type: 'intent', action, pos });
  }, [send_raw]);

  const report_buffer = useCallback((waiting: boolean, pos: number) => {
    if (!socket_ref.current || socket_ref.current.readyState !== WebSocket.OPEN) return;
    if (last_buffer_sent.current === waiting) return;
    window.clearTimeout(buffer_timer.current);
    buffer_timer.current = window.setTimeout(() => {
      last_buffer_sent.current = waiting;
      send_raw({ type: 'buffer', waiting, pos });
    }, BUFFER_DEBOUNCE_MS);
  }, [send_raw]);

  const send_media = useCallback((title_id: string, info_hash: string | null, duration: number | null) => {
    send_raw({ type: 'media', title_id, info_hash, duration });
  }, [send_raw]);

  const set_anyone_can_control = useCallback((anyone_can_control: boolean) => {
    send_raw({ type: 'settings', anyone_can_control });
  }, [send_raw]);

  const clear_error = useCallback(() => set_error(null), []);

  const is_host = state !== null && peer_id !== null && state.host_id === peer_id;
  const can_control = state !== null && (is_host || state.anyone_can_control);

  return {
    status,
    state,
    peer_id,
    is_host,
    can_control,
    clock_offset_ms,
    error,
    saved_name,
    create_party,
    join_party,
    leave_party,
    send_intent,
    report_buffer,
    send_media,
    set_anyone_can_control,
    clear_error,
  };
}
