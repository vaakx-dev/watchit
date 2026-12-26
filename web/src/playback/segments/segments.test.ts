import { describe, expect, it } from 'vitest';
import {
  active_skip_segment,
  create_auto_skip_session,
  in_credits_segment,
  should_auto_skip,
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

  it('auto-skips intros and recaps by preference and suppresses re-skip after undo', () => {
    const recap = SAMPLE_SEGMENTS[0]!;
    const intro = SAMPLE_SEGMENTS[1]!;
    const credits = SAMPLE_SEGMENTS[2]!;

    expect(should_auto_skip(intro, { auto_skip_intros: true, auto_skip_recaps: false })).toBe(true);
    expect(should_auto_skip(recap, { auto_skip_intros: true, auto_skip_recaps: false })).toBe(false);
    expect(should_auto_skip(recap, { auto_skip_intros: false, auto_skip_recaps: true })).toBe(true);
    expect(should_auto_skip(credits, { auto_skip_intros: true, auto_skip_recaps: true })).toBe(false);

    const session = create_auto_skip_session();
    const prefs = { auto_skip_intros: true, auto_skip_recaps: true };
    const skipped_recap = session.evaluate('tt1:1:1', recap, 12, prefs);
    expect(skipped_recap).toEqual({ kind: 'recap', seek_to: 45, return_to: 12 });
    expect(session.has_skipped('tt1:1:1', recap)).toBe(true);
    expect(session.has_skipped('tt1:1:1', intro)).toBe(false);

    expect(session.undo()).toBe(12);
    expect(session.undo()).toBeNull();
    expect(session.has_skipped('tt1:1:1', recap)).toBe(true);
    expect(session.evaluate('tt1:1:1', recap, 14, prefs)).toBeNull();

    const skipped_intro = session.evaluate('tt1:1:1', intro, 62, prefs);
    expect(skipped_intro).toEqual({ kind: 'intro', seek_to: 150, return_to: 62 });

    session.reset();
    expect(session.has_skipped('tt1:1:1', recap)).toBe(false);
    expect(session.evaluate('tt1:1:1', recap, 11, prefs)).toEqual({ kind: 'recap', seek_to: 45, return_to: 11 });
  });
});
