import { in_credits_segment, type PlaybackSegment } from '../segments/segments';

type AutoNextReason = 'credits' | 'ended';

interface AutoNextInput {
  enabled: boolean;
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
}

interface AutoNextDecision {
  next_id: string;
  reason: AutoNextReason;
}

function auto_next_decision(input: AutoNextInput): AutoNextDecision | null {
  if (!input.enabled || !input.session_id || !input.next_id) return null;
  if (input.next_id === input.title_id) return null;
  if (input.error || input.dragging || input.loop || input.sleep_at_end || input.party_follower) return null;
  if (input.ended) return { next_id: input.next_id, reason: 'ended' };
  if (input.paused || input.waiting) return null;
  if (in_credits_segment(input.segments, input.time)) return { next_id: input.next_id, reason: 'credits' };
  return null;
}

function create_auto_next_session() {
  const handled = new Set<string>();

  return {
    evaluate(input: AutoNextInput): AutoNextDecision | null {
      const decision = auto_next_decision(input);
      if (!decision || !input.session_id) return null;
      const key = `${input.title_id}:${input.session_id}`;
      if (handled.has(key)) return null;
      handled.add(key);
      return decision;
    },
    suppress(title_id: string, session_id: string | null) {
      if (session_id) handled.add(`${title_id}:${session_id}`);
    },
    reset() {
      handled.clear();
    },
  };
}

export {
  auto_next_decision,
  create_auto_next_session,
  type AutoNextDecision,
  type AutoNextInput,
  type AutoNextReason,
};
