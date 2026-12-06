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
