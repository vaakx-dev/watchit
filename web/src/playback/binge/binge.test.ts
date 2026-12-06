import { describe, expect, it } from 'vitest';
import type { QualityPreferences } from '../../settings/quality/api';
import { apply_quality_preset, quality_preset_of } from '../../settings/quality/options';
import { AUTO_PLAY_SECONDS, next_countdown_tick, should_run_countdown } from './countdown';
import type { PrebufferStatus } from './preload_api';
import {
  derive_preload_status,
  PRELOAD_REMAINING_SECONDS,
  preload_badge_text,
  should_trigger_preload,
} from './preload_logic';

function make_prebuffer(overrides: Partial<PrebufferStatus> = {}): PrebufferStatus {
  return {
    title_id: 'tt1:1:2',
    state: 'idle',
    progress: 0,
    buffered_bytes: 0,
    total_bytes: 1_000_000_000,
    ready_for_instant_play: false,
    source: null,
    error: null,
    ...overrides,
  };
}

describe('binge preload trigger and PrebufferStatus mapping', () => {
  it('triggers past 50% or within the last 8 minutes when playing and ready', () => {
    expect(should_trigger_preload({ enabled: true, next_id: 'tt1:1:2', time: 1000, duration: 3000, ready: true, paused: false })).toBe(false);
    expect(should_trigger_preload({ enabled: true, next_id: 'tt1:1:2', time: 1500, duration: 3000, ready: true, paused: false })).toBe(true);
    expect(should_trigger_preload({ enabled: true, next_id: 'tt1:1:2', time: 3000 - PRELOAD_REMAINING_SECONDS, duration: 3000, ready: true, paused: false })).toBe(true);
    expect(should_trigger_preload({ enabled: false, next_id: 'tt1:1:2', time: 2900, duration: 3000, ready: true, paused: false })).toBe(false);
    expect(should_trigger_preload({ enabled: true, next_id: 'tt1:1:2', time: 2900, duration: 3000, ready: true, paused: true })).toBe(false);
    expect(should_trigger_preload({ enabled: true, next_id: null, time: 2900, duration: 3000, ready: true, paused: false })).toBe(false);
    expect(should_trigger_preload({ enabled: true, next_id: 'tt1:1:2', time: 2900, duration: 0, ready: true, paused: false })).toBe(false);
  });

  it('maps server PrebufferStatus states and badge labels accurately', () => {
    const idle = derive_preload_status({ prebuffer: null, transfer: null, failed: false });
    expect(idle).toEqual({ state: 'idle', progress: 0, ready_for_instant_play: false });
    expect(preload_badge_text(idle)).toBeNull();

    const searching = derive_preload_status({ prebuffer: make_prebuffer({ state: 'searching' }), transfer: null, failed: false });
    expect(searching.state).toBe('searching');
    expect(preload_badge_text(searching)).toBe('Finding next episode...');

    const buffering = derive_preload_status({
      prebuffer: make_prebuffer({ state: 'buffering', progress: 0.65 }),
      transfer: null,
      failed: false,
    });
    expect(buffering).toEqual({ state: 'buffering', progress: 0.65, ready_for_instant_play: false });
    expect(preload_badge_text(buffering)).toBe('Preloading 65%');

    const instant = derive_preload_status({
      prebuffer: make_prebuffer({ state: 'buffering', progress: 0.35, ready_for_instant_play: true }),
      transfer: null,
      failed: false,
    });
    expect(instant).toEqual({ state: 'ready', progress: 1, ready_for_instant_play: true });
    expect(preload_badge_text(instant)).toBe('Ready for instant play');

    const ready = derive_preload_status({
      prebuffer: make_prebuffer({ state: 'ready', progress: 1, ready_for_instant_play: true }),
      transfer: null,
      failed: false,
    });
    expect(preload_badge_text(ready)).toBe('Ready for instant play');

    const failed = derive_preload_status({
      prebuffer: make_prebuffer({ state: 'failed', error: 'no sources' }),
      transfer: null,
      failed: false,
    });
    expect(failed.state).toBe('failed');
    expect(preload_badge_text(failed)).toBeNull();
  });
});

describe('Up Next auto-play countdown', () => {
  it('runs only when ended, auto-play enabled, next exists, and neither dismissed nor cancelled', () => {
    expect(should_run_countdown({ auto_play: true, ended: true, dismissed: false, cancelled: false, has_next: true })).toBe(true);
    expect(should_run_countdown({ auto_play: false, ended: true, dismissed: false, cancelled: false, has_next: true })).toBe(false);
    expect(should_run_countdown({ auto_play: true, ended: false, dismissed: false, cancelled: false, has_next: true })).toBe(false);
    expect(should_run_countdown({ auto_play: true, ended: true, dismissed: true, cancelled: false, has_next: true })).toBe(false);
    expect(should_run_countdown({ auto_play: true, ended: true, dismissed: false, cancelled: true, has_next: true })).toBe(false);
    expect(should_run_countdown({ auto_play: true, ended: true, dismissed: false, cancelled: false, has_next: false })).toBe(false);
  });

  it('decrements countdown cleanly and clamps at zero', () => {
    let value = AUTO_PLAY_SECONDS;
    for (let step = 0; step < AUTO_PLAY_SECONDS + 3; step++) value = next_countdown_tick(value);
    expect(value).toBe(0);
  });
});

describe('default quality profile presets', () => {
  it('persists profile field and round-trips compact, balanced, and best presets', () => {
    const base: QualityPreferences = {
      profile: 'balanced',
      resolution: '720p',
      hdr: 'allow',
      dolby_vision: 'allow',
      max_size_bytes: null,
      languages: ['en', 'ja'],
      hide_cam: true,
    };

    for (const preset of ['compact', 'balanced', 'best'] as const) {
      const updated = apply_quality_preset(base, preset);
      expect(updated.profile).toBe(preset);
      expect(quality_preset_of(updated)).toBe(preset);
      expect(updated.languages).toEqual(['en', 'ja']);
      expect(updated.hide_cam).toBe(true);
    }

    expect(quality_preset_of({ ...base, profile: 'best' })).toBe('best');
  });
});
