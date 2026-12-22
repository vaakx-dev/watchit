import { describe, expect, it } from 'vitest';
import type { QualityPreferences } from '../../settings/quality/api';
import { apply_quality_preset, quality_preset_of } from '../../settings/quality/options';
import type { PlaybackSegment } from '../segments/segments';
import { auto_next_decision, create_auto_next_session, type AutoNextInput } from './auto_next';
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

const CREDITS: PlaybackSegment[] = [
  { kind: 'credits', start_secs: 2400, end_secs: 2520, source: 'chapters' },
];

function make_auto_next(overrides: Partial<AutoNextInput> = {}): AutoNextInput {
  return {
    enabled: true,
    title_id: 'tt1:1:1',
    session_id: 'session-1',
    next_id: 'tt1:1:2',
    time: 1200,
    ended: false,
    paused: false,
    waiting: false,
    dragging: false,
    error: false,
    loop: false,
    sleep_at_end: false,
    party_follower: false,
    segments: CREDITS,
    ...overrides,
  };
}

describe('auto-next episode transitions', () => {
  it('advances immediately when credits start or when markers arrive while already in credits', () => {
    expect(auto_next_decision(make_auto_next({ time: 2399.9 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ time: 2400 }))).toEqual({ next_id: 'tt1:1:2', reason: 'credits' });
    expect(auto_next_decision(make_auto_next({ time: 2440, segments: [] }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ time: 2440, segments: CREDITS }))).toEqual({ next_id: 'tt1:1:2', reason: 'credits' });
  });

  it('falls back to advancing on episode end when no credits marker exists', () => {
    expect(auto_next_decision(make_auto_next({ time: 2500, segments: [], ended: false }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ time: 2520, segments: [], ended: true, paused: true }))).toEqual({ next_id: 'tt1:1:2', reason: 'ended' });
  });

  it('does not advance when disabled, on final episodes, or when blocked by playback guards', () => {
    expect(auto_next_decision(make_auto_next({ enabled: false, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ enabled: false, ended: true }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ next_id: null, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ next_id: 'tt1:1:1', time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ session_id: null, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ paused: true, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ waiting: true, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ dragging: true, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ error: true, ended: true }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ loop: true, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ sleep_at_end: true, time: 2405 }))).toBeNull();
    expect(auto_next_decision(make_auto_next({ party_follower: true, time: 2405 }))).toBeNull();
  });

  it('fires at most once per episode session and respects manual suppression', () => {
    const session = create_auto_next_session();
    expect(session.evaluate(make_auto_next({ time: 2400 }))).toEqual({ next_id: 'tt1:1:2', reason: 'credits' });
    expect(session.evaluate(make_auto_next({ time: 2405 }))).toBeNull();
    expect(session.evaluate(make_auto_next({ time: 2520, ended: true }))).toBeNull();

    session.reset();
    session.suppress('tt1:1:2', 'session-2');
    expect(session.evaluate(make_auto_next({ title_id: 'tt1:1:2', session_id: 'session-2', next_id: 'tt1:1:3', time: 2400 }))).toBeNull();
    expect(session.evaluate(make_auto_next({ title_id: 'tt1:1:3', session_id: 'session-3', next_id: 'tt1:1:4', time: 2400 }))).toEqual({ next_id: 'tt1:1:4', reason: 'credits' });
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
