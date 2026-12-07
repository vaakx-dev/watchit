import { describe, expect, it } from 'vitest';
import { INITIAL_STATE } from '../engine/types';
import { format_sleep_remaining, sleep_badge_text } from './sleep_timer';
import { buffered_ahead } from './stats_overlay';
import { mpv_subtitle_props, subtitle_css_vars } from './subtitle_style';
import { next_speed_step } from './use_shortcuts';

describe('sleep timer formatting', () => {
  it('formats remaining seconds as mm:ss and clamps negatives', () => {
    expect(format_sleep_remaining(905)).toBe('15:05');
    expect(format_sleep_remaining(60)).toBe('1:00');
    expect(format_sleep_remaining(-5)).toBe('0:00');
  });

  it('produces compact badge text for active modes', () => {
    expect(sleep_badge_text('off', null)).toBeNull();
    expect(sleep_badge_text('episode', null)).toBe('End of ep');
    expect(sleep_badge_text(30, 125)).toBe('2:05');
    expect(sleep_badge_text(15, null)).toBe('15m');
  });
});

describe('subtitle style mapping', () => {
  it('maps subtitle size, opacity, and position to CSS variables and mpv properties', () => {
    const vars = subtitle_css_vars({ size: 'xl', opacity: 'solid', position: 'high' });
    expect(vars['--sub-bg']).toBe('rgb(0 0 0 / .95)');
    expect(vars['--sub-offset']).toBe('-76px');

    const mpv = mpv_subtitle_props({ size: 'large', opacity: 'none', position: 'raised' });
    expect(mpv).toEqual({ scale: 1.25, back_color: '0/0/0/0', pos: 88 });
  });
});

describe('playback shortcuts & stats helpers', () => {
  it('steps playback speed within valid bounds', () => {
    expect(next_speed_step(1, 1)).toBe(1.25);
    expect(next_speed_step(1, -1)).toBe(0.75);
    expect(next_speed_step(2, 1)).toBe(2);
    expect(next_speed_step(0.75, -1)).toBe(0.75);
  });

  it('computes buffered seconds ahead of current playback time', () => {
    const state = {
      ...INITIAL_STATE,
      time: 40,
      buffered: [
        { start: 0, end: 20 },
        { start: 35, end: 64.45 },
      ],
    };
    expect(buffered_ahead(state)).toBe(24.5);
  });
});
