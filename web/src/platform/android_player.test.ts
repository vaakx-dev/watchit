import { describe, expect, it } from 'vitest';
import { absolute_media_url, map_native_state, type NativePlayerState } from './android_player';

describe('android native Media3 player adapter', () => {
  it('resolves relative playback URLs against a base origin and preserves absolute URLs', () => {
    expect(absolute_media_url('/api/playback/abc/stream', 'http://127.0.0.1:41234/')).toBe(
      'http://127.0.0.1:41234/api/playback/abc/stream',
    );
    expect(absolute_media_url('  http://192.168.1.50:3000/api/sync/pc-media/1/stream  ')).toBe(
      'http://192.168.1.50:3000/api/sync/pc-media/1/stream',
    );
    expect(absolute_media_url('   ')).toBe('');
  });

  it('maps native player state, timestamps, buffered range, and selected tracks', () => {
    const raw: NativePlayerState = {
      active: true,
      playing: true,
      buffering: false,
      ended: false,
      position_ms: 91_500,
      duration_ms: 3_600_000,
      buffered_ms: 150_000,
      speed: 1.25,
      error: null,
      audio_tracks: [
        { id: 'a0', label: 'Japanese 5.1', language: 'ja', codec: 'aac', channels: 6, selected: false },
        { id: 'a1', label: 'English Stereo', language: 'en', codec: 'opus', channels: 2, selected: true },
      ],
      subtitle_tracks: [
        { id: 's0', label: 'English', language: 'en', codec: 'vtt', selected: true },
        { id: 's1', label: 'Spanish', language: 'es', codec: 'srt', selected: false },
      ],
    };

    const mapped = map_native_state(raw);
    expect(mapped.patch).toMatchObject({
      paused: false,
      waiting: false,
      ended: false,
      time: 91.5,
      duration: 3600,
      buffered: [{ start: 0, end: 150 }],
      speed: 1.25,
      error: null,
      audio: 2,
      subtitle: 1,
    });
    expect(mapped.audio_id_map?.get(1)).toBe('a0');
    expect(mapped.audio_id_map?.get(2)).toBe('a1');
    expect(mapped.subtitle_id_map?.get(1)).toBe('s0');
    expect(mapped.subtitle_id_map?.get(2)).toBe('s1');
  });

  it('omits track patches and id maps on minimal tick updates so existing tracks stay intact', () => {
    const tick: NativePlayerState = {
      active: true,
      playing: true,
      buffering: false,
      ended: false,
      position_ms: 92_000,
      duration_ms: 3_600_000,
      buffered_ms: 155_000,
      speed: 1,
      error: null,
    };

    const mapped = map_native_state(tick);
    expect(mapped.patch).toEqual({
      paused: false,
      waiting: false,
      ended: false,
      time: 92,
      duration: 3600,
      buffered: [{ start: 0, end: 155 }],
      speed: 1,
      error: null,
    });
    expect('audio_tracks' in mapped.patch).toBe(false);
    expect('subtitle_tracks' in mapped.patch).toBe(false);
    expect('audio' in mapped.patch).toBe(false);
    expect('subtitle' in mapped.patch).toBe(false);
    expect(mapped.audio_id_map).toBeUndefined();
    expect(mapped.subtitle_id_map).toBeUndefined();
  });

  it('handles unknown duration, invalid speed, buffering, and error states safely', () => {
    const raw: NativePlayerState = {
      active: false,
      playing: false,
      buffering: true,
      ended: false,
      position_ms: -50,
      duration_ms: 0,
      buffered_ms: 0,
      speed: 0,
      error: 'Decoder failed',
      audio_tracks: [],
      subtitle_tracks: [],
    };

    const mapped = map_native_state(raw);
    expect(mapped.patch).toMatchObject({
      paused: true,
      waiting: true,
      time: 0,
      duration: null,
      buffered: [],
      speed: 1,
      error: 'Decoder failed',
      audio: null,
      subtitle: null,
    });
  });
});
