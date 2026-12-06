import { describe, expect, it } from 'vitest';
import {
  active_skip_segment,
  in_credits_segment,
  should_show_ending,
  skip_segment_label,
  type PlaybackSegment,
} from './segments';

const SAMPLE_SEGMENTS: PlaybackSegment[] = [
  { kind: 'recap', start_secs: 0, end_secs: 45, source: 'chapters' },
  { kind: 'intro', start_secs: 60, end_secs: 150, source: 'introdb' },
  { kind: 'credits', start_secs: 2400, end_secs: 2520, source: 'chapters' },
];

describe('playback segments', () => {
  it('matches active recap and intro skip segments with end margin', () => {
    expect(active_skip_segment(SAMPLE_SEGMENTS, 10)?.kind).toBe('recap');
    expect(active_skip_segment(SAMPLE_SEGMENTS, 44.8)).toBeNull();
    expect(active_skip_segment(SAMPLE_SEGMENTS, 55)).toBeNull();
    expect(active_skip_segment(SAMPLE_SEGMENTS, 60)?.kind).toBe('intro');
    expect(active_skip_segment(SAMPLE_SEGMENTS, 149.2)?.kind).toBe('intro');
    expect(active_skip_segment(SAMPLE_SEGMENTS, 149.7)).toBeNull();
    expect(active_skip_segment(SAMPLE_SEGMENTS, 2420)).toBeNull();
    expect(skip_segment_label('intro')).toBe('Skip Intro');
    expect(skip_segment_label('recap')).toBe('Skip Recap');
  });

  it('triggers Up Next on credits segment when available, otherwise falls back to last 30s', () => {
    expect(in_credits_segment(SAMPLE_SEGMENTS, 2399)).toBe(false);
    expect(in_credits_segment(SAMPLE_SEGMENTS, 2400)).toBe(true);

    expect(should_show_ending({ dismissed: false, ended: false, time: 2395, duration: 2520, segments: SAMPLE_SEGMENTS, fallback_seconds: 30 })).toBe(false);
    expect(should_show_ending({ dismissed: false, ended: false, time: 2405, duration: 2520, segments: SAMPLE_SEGMENTS, fallback_seconds: 30 })).toBe(true);
    expect(should_show_ending({ dismissed: true, ended: false, time: 2405, duration: 2520, segments: SAMPLE_SEGMENTS, fallback_seconds: 30 })).toBe(false);

    expect(should_show_ending({ dismissed: false, ended: false, time: 2480, duration: 2520, segments: [], fallback_seconds: 30 })).toBe(false);
    expect(should_show_ending({ dismissed: false, ended: false, time: 2492, duration: 2520, segments: [], fallback_seconds: 30 })).toBe(true);
    expect(should_show_ending({ dismissed: false, ended: true, time: 0, duration: null, segments: [], fallback_seconds: 30 })).toBe(true);
  });
});
