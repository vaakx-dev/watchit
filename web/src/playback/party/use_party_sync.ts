import { useEffect, useRef } from 'react';
import type { Engine, EngineState } from '../engine/types';
import { decide_sync_action, NORMAL_RATE } from './sync';
import type { PartyController } from './use_party';

const SYNC_TICK_MS = 500;

export interface PartySyncInput {
  party: PartyController;
  engine: Engine | null;
  engine_state: EngineState;
  session_ready: boolean;
  title_id: string;
  info_hash: string | null;
  duration: number | null;
  user_speed: number;
}

export function use_party_sync(input: PartySyncInput) {
  const { party, engine, engine_state, session_ready, title_id, info_hash, duration, user_speed } = input;
  const last_hard_seek = useRef(0);
  const last_applied_rate = useRef(NORMAL_RATE);
  const in_party = party.state !== null;
  const was_in_party = useRef(false);
  const latest_time = useRef(engine_state.time);
  const latest_paused = useRef(engine_state.paused);
  latest_time.current = engine_state.time;
  latest_paused.current = engine_state.paused;

  useEffect(() => {
    if (was_in_party.current && !in_party && engine) {
      engine.set_speed(user_speed);
      last_applied_rate.current = user_speed;
    }
    was_in_party.current = in_party;
  }, [engine, in_party, user_speed]);

  useEffect(() => {
    if (!party.state || !session_ready) return;
    party.report_buffer(engine_state.waiting, latest_time.current);
  }, [engine_state.waiting, party, session_ready]);

  useEffect(() => {
    if (!party.state || !party.can_control || !session_ready) return;
    if (party.state.title_id === title_id) return;
    party.send_media(title_id, info_hash, duration);
  }, [duration, info_hash, party, session_ready, title_id]);

  useEffect(() => {
    if (!party.state || !engine || !session_ready) return;
    const room = party.state;

    const apply = () => {
      const now = Date.now();
      const decision = decide_sync_action({
        state: room,
        local_pos: latest_time.current,
        now_unix_ms: now,
        clock_offset_ms: party.clock_offset_ms,
        last_hard_seek_ms: last_hard_seek.current,
      });

      if (decision.kind === 'pause') {
        if (!latest_paused.current) engine.pause();
        if (decision.seek_pos !== undefined) {
          last_hard_seek.current = now;
          engine.seek(decision.seek_pos);
        }
        if (last_applied_rate.current !== NORMAL_RATE) {
          engine.set_speed(NORMAL_RATE);
          last_applied_rate.current = NORMAL_RATE;
        }
        return;
      }

      if (latest_paused.current) engine.play();

      if (decision.kind === 'seek') {
        last_hard_seek.current = now;
        engine.seek(decision.pos);
        if (last_applied_rate.current !== NORMAL_RATE) {
          engine.set_speed(NORMAL_RATE);
          last_applied_rate.current = NORMAL_RATE;
        }
        return;
      }

      if (last_applied_rate.current !== decision.rate) {
        engine.set_speed(decision.rate);
        last_applied_rate.current = decision.rate;
      }
    };

    apply();
    const timer = window.setInterval(apply, SYNC_TICK_MS);
    return () => window.clearInterval(timer);
  }, [engine, party.clock_offset_ms, party.state, session_ready]);
}
