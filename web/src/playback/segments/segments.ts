import { request } from '../../catalog/client';

export type SegmentKind = 'intro' | 'recap' | 'credits';
export type SegmentSource = 'chapters' | 'introdb' | 'aniskip';

export interface PlaybackSegment {
  kind: SegmentKind;
  start_secs: number;
  end_secs: number;
  source: SegmentSource;
}

export interface EndingCheckInput {
  dismissed: boolean;
  ended: boolean;
  time: number;
  duration: number | null;
  segments: readonly PlaybackSegment[];
  fallback_seconds: number;
}

const SKIP_END_MARGIN = 0.5;

export async function fetch_segments(title_id: string, session_id: string, signal?: AbortSignal): Promise<PlaybackSegment[]> {
  const query = new URLSearchParams({ session_id });
  const response = await request<{ segments: PlaybackSegment[] }>(`/api/playback/segments/${encodeURIComponent(title_id)}?${query}`, { signal })
    .catch(() => ({ segments: [] }));
  return Array.isArray(response.segments) ? response.segments : [];
}

export function active_skip_segment(segments: readonly PlaybackSegment[], time: number): PlaybackSegment | null {
  return segments.find(segment =>
    (segment.kind === 'intro' || segment.kind === 'recap')
    && time >= segment.start_secs
    && time < segment.end_secs - SKIP_END_MARGIN) ?? null;
}

export function in_credits_segment(segments: readonly PlaybackSegment[], time: number): boolean {
  return segments.some(segment => segment.kind === 'credits' && time >= segment.start_secs && time <= segment.end_secs + 1);
}

export function should_show_ending(input: EndingCheckInput): boolean {
  if (input.dismissed) return false;
  if (input.ended) return true;
  const has_credits = input.segments.some(segment => segment.kind === 'credits');
  if (has_credits) {
    if (in_credits_segment(input.segments, input.time)) return true;
    return input.duration !== null && input.time > 0 && input.duration - input.time <= 5;
  }
  return input.duration !== null && input.time > 0 && input.duration - input.time <= input.fallback_seconds;
}

export function skip_segment_label(kind: 'intro' | 'recap'): string {
  return kind === 'recap' ? 'Skip Recap' : 'Skip Intro';
}

export function auto_skipped_label(kind: 'intro' | 'recap'): string {
  return kind === 'recap' ? 'Skipped recap' : 'Skipped intro';
}

export function segment_key(title_id: string, segment: Pick<PlaybackSegment, 'kind' | 'start_secs'>): string {
  return `${title_id}:${segment.kind}:${segment.start_secs}`;
}

export function should_auto_skip(
  segment: PlaybackSegment | null,
  prefs: { auto_skip_intros: boolean; auto_skip_recaps: boolean },
): segment is PlaybackSegment & { kind: 'intro' | 'recap' } {
  if (!segment) return false;
  if (segment.kind === 'intro') return prefs.auto_skip_intros;
  if (segment.kind === 'recap') return prefs.auto_skip_recaps;
  return false;
}

export interface AutoSkipTrigger {
  kind: 'intro' | 'recap';
  seek_to: number;
  return_to: number;
}

export function create_auto_skip_session() {
  const skipped = new Set<string>();
  let active_undo: { kind: 'intro' | 'recap'; return_to: number } | null = null;

  return {
    evaluate(
      title_id: string,
      segment: PlaybackSegment | null,
      time: number,
      prefs: { auto_skip_intros: boolean; auto_skip_recaps: boolean },
    ): AutoSkipTrigger | null {
      if (!should_auto_skip(segment, prefs)) return null;
      const key = segment_key(title_id, segment);
      if (skipped.has(key)) return null;
      skipped.add(key);
      const return_to = Math.max(0, time);
      active_undo = { kind: segment.kind, return_to };
      return { kind: segment.kind, seek_to: segment.end_secs, return_to };
    },
    undo(): number | null {
      if (!active_undo) return null;
      const target = active_undo.return_to;
      active_undo = null;
      return target;
    },
    clear_undo() {
      active_undo = null;
    },
    reset() {
      skipped.clear();
      active_undo = null;
    },
  };
}
