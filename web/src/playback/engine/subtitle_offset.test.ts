import { describe, expect, it } from 'vitest';
import {
  apply_cue_offset,
  clamp_subtitle_offset,
  format_speed,
  format_subtitle_offset,
  SUBTITLE_OFFSET_MAX,
  SUBTITLE_OFFSET_MIN,
  type CueBaseline,
  type TimedCue,
} from './subtitle_offset';

describe('subtitle_offset', () => {
  it('clamps and formats subtitle timing offsets and speeds cleanly', () => {
    expect(clamp_subtitle_offset(-0)).toBe(0);
    expect(clamp_subtitle_offset(0.25)).toBe(0.25);
    expect(clamp_subtitle_offset(0.25 - 0.25)).toBe(0);
    expect(clamp_subtitle_offset(0.5 + 0.5 + 0.5)).toBe(1.5);
    expect(clamp_subtitle_offset(99)).toBe(SUBTITLE_OFFSET_MAX);
    expect(clamp_subtitle_offset(-99)).toBe(SUBTITLE_OFFSET_MIN);

    expect(format_subtitle_offset(0)).toBe('0s');
    expect(format_subtitle_offset(0.25)).toBe('+0.25s');
    expect(format_subtitle_offset(-0.25)).toBe('-0.25s');
    expect(format_subtitle_offset(0.5)).toBe('+0.5s');
    expect(format_subtitle_offset(-1)).toBe('-1.0s');
    expect(format_speed(1.25)).toBe('1.25x');
  });

  it('shifts cue timings without cumulative drift, hides cues shifted past zero, and restores exact baselines on reset', () => {
    const baselines = new WeakMap<object, CueBaseline>();
    const cues: TimedCue[] = [
      { startTime: 0.4, endTime: 2.4 },
      { startTime: 10.0, endTime: 13.5 },
    ];

    apply_cue_offset(cues, 0.5, baselines);
    expect(cues).toEqual([
      { startTime: 0.9, endTime: 2.9 },
      { startTime: 10.5, endTime: 14.0 },
    ]);

    apply_cue_offset(cues, -1.0, baselines);
    expect(cues[0]!.startTime).toBe(0);
    expect(cues[0]!.endTime).toBeCloseTo(1.4, 5);
    expect(cues[1]!.startTime).toBeCloseTo(9.0, 5);
    expect(cues[1]!.endTime).toBeCloseTo(12.5, 5);

    apply_cue_offset(cues, -5.0, baselines);
    expect(cues[0]!.startTime).toBe(0);
    expect(cues[0]!.endTime).toBe(0);

    apply_cue_offset(cues, 0, baselines);
    expect(cues).toEqual([
      { startTime: 0.4, endTime: 2.4 },
      { startTime: 10.0, endTime: 13.5 },
    ]);
  });
});
