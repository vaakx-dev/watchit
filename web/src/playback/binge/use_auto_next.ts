import { useCallback, useEffect, useRef } from 'react';
import type { PlaybackSegment } from '../segments/segments';
import { auto_next_decision, create_auto_next_session } from './auto_next';
import { use_binge_preferences } from './preferences';

interface UseAutoNextParams {
  title_id: string;
  session_id: string | null;
  next_id: string | null;
  time: number;
  ended: boolean;
  paused: boolean;
  waiting: boolean;
  dragging: boolean;
  error: boolean;
  loop: boolean;
  sleep_at_end: boolean;
  party_follower: boolean;
  segments: readonly PlaybackSegment[];
  on_advance: (next_id: string) => void;
}

function use_auto_next(params: UseAutoNextParams) {
  const { auto_play_next } = use_binge_preferences();
  const session = useRef(create_auto_next_session());
  const advance_ref = useRef(params.on_advance);
  advance_ref.current = params.on_advance;

  const input = {
    enabled: auto_play_next,
    title_id: params.title_id,
    session_id: params.session_id,
    next_id: params.next_id,
    time: params.time,
    ended: params.ended,
    paused: params.paused,
    waiting: params.waiting,
    dragging: params.dragging,
    error: params.error,
    loop: params.loop,
    sleep_at_end: params.sleep_at_end,
    party_follower: params.party_follower,
    segments: params.segments,
  };

  const pending = auto_next_decision(input) !== null;

  useEffect(() => {
    session.current.reset();
  }, [params.title_id]);

  useEffect(() => {
    const decision = session.current.evaluate(input);
    if (!decision) return;
    advance_ref.current(decision.next_id);
  }, [
    auto_play_next,
    params.title_id,
    params.session_id,
    params.next_id,
    params.time,
    params.ended,
    params.paused,
    params.waiting,
    params.dragging,
    params.error,
    params.loop,
    params.sleep_at_end,
    params.party_follower,
    params.segments,
  ]);

  const suppress = useCallback(() => {
    session.current.suppress(params.title_id, params.session_id);
  }, [params.title_id, params.session_id]);

  return { pending, suppress };
}

export { use_auto_next, type UseAutoNextParams };
