export const PLAYBACK_SPEEDS = [0.75, 1, 1.25, 1.5, 2] as const;
export const SUBTITLE_OFFSET_STEP = 0.5;
export const SUBTITLE_OFFSET_MIN = -10;
export const SUBTITLE_OFFSET_MAX = 10;

export interface TimedCue {
  startTime: number;
  endTime: number;
}

export interface CueBaseline {
  start: number;
  end: number;
}

export function clamp_subtitle_offset(seconds: number): number {
  const rounded = Math.round(seconds * 10) / 10;
  const clamped = Math.min(Math.max(rounded, SUBTITLE_OFFSET_MIN), SUBTITLE_OFFSET_MAX);
  return Object.is(clamped, -0) ? 0 : clamped;
}

export function format_subtitle_offset(seconds: number): string {
  const value = clamp_subtitle_offset(seconds);
  if (value === 0) return '0s';
  const sign = value > 0 ? '+' : '';
  return `${sign}${value.toFixed(1)}s`;
}

export function format_speed(speed: number): string {
  return `${speed}x`;
}

export function apply_cue_offset(cues: Iterable<TimedCue>, offset_seconds: number, baselines: WeakMap<object, CueBaseline>) {
  const offset = clamp_subtitle_offset(offset_seconds);
  for (const cue of cues) {
    let base = baselines.get(cue);
    if (!base) {
      base = { start: cue.startTime, end: cue.endTime };
      baselines.set(cue, base);
    }
    const duration = Math.max(0, base.end - base.start);
    const start = Math.max(0, base.start + offset);
    cue.startTime = start;
    cue.endTime = Math.max(start, base.end + offset > 0 ? base.end + offset : start + duration);
  }
}
