import { describe, expect, it } from 'vitest';
import { binge_preferences, set_binge_preferences } from '../binge/preferences';
import { INITIAL_STATE } from '../engine/types';
import { player_control_placement } from './layout_controls';
import { format_sleep_remaining, sleep_badge_text } from './sleep_timer';
import { buffered_ahead } from './stats_overlay';
import { mpv_subtitle_props, native_subtitle_style, subtitle_css_vars } from './subtitle_style';
import { next_speed_step } from './use_shortcuts';
import { compute_scrub_delta } from './use_surface_clicks';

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

    const native = native_subtitle_style({ size: 'small', opacity: 'dim', position: 'bottom' });
    expect(native).toEqual({ font_scale: 0.8, bg_opacity: 0.65, bottom_padding_fraction: 0.08 });
  });
});

describe('split-bar control placement and binge auto-skip preferences', () => {
  it('places utility controls in the top bar, hides Screen Lock on desktop, and caps bottom-right to 4 icons', () => {
    const desktop_layout = player_control_placement({
      platform: 'desktop',
      touch: false,
      has_episodes: true,
      has_subtitles: true,
      pip_supported: true,
    });
    expect(desktop_layout.top_right).toEqual(['sources', 'party', 'pin', 'pip']);
    expect(desktop_layout.top_right).not.toContain('lock');
    expect(desktop_layout.bottom_right).toEqual(['subtitles', 'episodes', 'settings', 'fullscreen']);

    const android_layout = player_control_placement({
      platform: 'android_tauri',
      touch: true,
      has_episodes: true,
      has_subtitles: true,
      pip_supported: true,
    });
    expect(android_layout.top_right).toEqual(['sources', 'party', 'pip', 'orientation', 'lock']);
    expect(android_layout.bottom_right).toEqual(['subtitles', 'episodes', 'settings']);

    const touch_movie = player_control_placement({
      platform: 'web',
      touch: true,
      has_episodes: false,
      has_subtitles: false,
      pip_supported: false,
    });
    expect(touch_movie.top_right).toEqual(['sources', 'party', 'lock']);
    expect(touch_movie.bottom_right).toEqual(['settings', 'fullscreen']);

    const android_tv = player_control_placement({
      platform: 'android_tauri',
      touch: false,
      tv: true,
      has_episodes: true,
      has_subtitles: true,
      pip_supported: true,
    });
    expect(android_tv.top_right).toEqual(['sources', 'party', 'pip']);
    expect(android_tv.bottom_right).toEqual(['subtitles', 'episodes', 'settings']);
  });

  it('syncs auto_skip_intros, auto_skip_recaps, and auto_play_next through watchit.binge', () => {
    const initial = binge_preferences();
    set_binge_preferences({ auto_skip_intros: true, auto_skip_recaps: true, auto_play_next: false });
    expect(binge_preferences()).toMatchObject({
      auto_skip_intros: true,
      auto_skip_recaps: true,
      auto_play_next: false,
    });
    set_binge_preferences(initial);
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

  it('scales horizontal scrub distance into seek seconds', () => {
    expect(compute_scrub_delta(180, 360)).toBe(45);
    expect(compute_scrub_delta(-90, 360)).toBe(-22);
    expect(compute_scrub_delta(120, 100)).toBe(45);
  });
});
