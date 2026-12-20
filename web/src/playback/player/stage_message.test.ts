import { describe, expect, it } from 'vitest';
import type { Transfer } from '../../torrents/types';
import { INITIAL_STATE } from '../engine/types';
import type { PlaybackSession } from '../session/types';
import { buffering_pill_text, stage_loading_layout, stage_locks_hud } from './stage_message';

const SESSION = { id: 'session-1' } as PlaybackSession;

function transfer_fixture(overrides: Partial<Transfer> = {}): Transfer {
  return {
    id: 't1',
    info_hash: 'abc',
    title: 'Sample',
    kind: 'stream',
    state: 'downloading',
    progress: 0.46,
    download_bps: 6_396_314,
    upload_bps: 0,
    peers: 18,
    downloaded_bytes: 0,
    total_bytes: 1000,
    error: null,
    files: [],
    readiness: null,
    ...overrides,
  } as Transfer;
}

describe('stage loading layout', () => {
  it('hides touch center controls during initial startup so the status card is unobstructed', () => {
    const starting_torrent = stage_loading_layout({
      has_file: false,
      session: null,
      state: INITIAL_STATE,
      touch: true,
      hud_shown: true,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 0,
    });
    expect(starting_torrent).toEqual({
      message: 'Starting the torrent…',
      show_status_card: true,
      show_center_controls: false,
      inline_buffering: false,
    });

    const preparing_session = stage_loading_layout({
      has_file: true,
      session: null,
      state: INITIAL_STATE,
      touch: true,
      hud_shown: true,
      ending: false,
      error: null,
      source_kind: 'local',
      start: 0,
    });
    expect(preparing_session).toEqual({
      message: 'Preparing playback…',
      show_status_card: true,
      show_center_controls: false,
      inline_buffering: false,
    });

    const torrent_before_first_frame = stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 120 },
      touch: true,
      hud_shown: true,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 120,
    });
    expect(torrent_before_first_frame).toEqual({
      message: 'Loading…',
      show_status_card: true,
      show_center_controls: false,
      inline_buffering: false,
    });
  });

  it('switches to inline buffering when touch HUD is shown mid-playback and falls back to the status card when hidden', () => {
    const hud_shown = stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 245 },
      touch: true,
      hud_shown: true,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 120,
    });
    expect(hud_shown).toEqual({
      message: 'Loading…',
      show_status_card: false,
      show_center_controls: true,
      inline_buffering: true,
    });

    const hud_hidden = stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 245 },
      touch: true,
      hud_shown: false,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 120,
    });
    expect(hud_hidden).toEqual({
      message: 'Loading…',
      show_status_card: true,
      show_center_controls: false,
      inline_buffering: false,
    });

    const local_buffering = stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 0 },
      touch: true,
      hud_shown: true,
      ending: false,
      error: null,
      source_kind: 'local',
      start: 0,
    });
    expect(local_buffering).toEqual({
      message: 'Loading…',
      show_status_card: false,
      show_center_controls: true,
      inline_buffering: true,
    });
  });

  it('handles steady playback, errors, ending cards, and non-touch desktop playback without overlap', () => {
    expect(stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: false, time: 90 },
      touch: true,
      hud_shown: true,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 0,
    })).toEqual({
      message: null,
      show_status_card: false,
      show_center_controls: true,
      inline_buffering: false,
    });

    expect(stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 90 },
      touch: true,
      hud_shown: true,
      ending: false,
      error: 'Playback failed',
      source_kind: 'torrent',
      start: 0,
    })).toEqual({
      message: null,
      show_status_card: true,
      show_center_controls: false,
      inline_buffering: false,
    });

    expect(stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 90 },
      touch: true,
      hud_shown: true,
      ending: true,
      error: null,
      source_kind: 'torrent',
      start: 0,
    })).toEqual({
      message: 'Loading…',
      show_status_card: true,
      show_center_controls: false,
      inline_buffering: false,
    });

    expect(stage_loading_layout({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 90 },
      touch: false,
      hud_shown: true,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 0,
    })).toEqual({
      message: 'Loading…',
      show_status_card: true,
      show_center_controls: false,
      inline_buffering: false,
    });
  });
});

describe('buffering pill text', () => {
  it('omits unknown peer counts without hiding a measured zero', () => {
    const loading = { message: 'Loading…', switched: null };
    expect(buffering_pill_text({ ...loading, transfer: transfer_fixture({ state: 'metadata', peers: null }) })).toBe('Loading…');
    expect(buffering_pill_text({ ...loading, transfer: transfer_fixture({ peers: null }) })).toBe('Loading… · 6.1 MB/s · 46%');
    expect(buffering_pill_text({ ...loading, transfer: transfer_fixture({ peers: 0 }) })).toBe('Loading… · 0 peers · 6.1 MB/s · 46%');
  });

  it('formats active transfer stats, falls back to switched note, and omits completed transfer stats', () => {
    expect(buffering_pill_text({
      message: 'Loading…',
      transfer: transfer_fixture(),
      switched: 'Switched to 1080p · 4K stalled',
    })).toBe('Loading… · 18 peers · 6.1 MB/s · 46%');

    expect(buffering_pill_text({
      message: 'Loading…',
      transfer: transfer_fixture({ state: 'metadata', peers: 1 }),
      switched: null,
    })).toBe('Loading… · 1 peer');

    expect(buffering_pill_text({
      message: 'Loading…',
      transfer: transfer_fixture({ state: 'completed' }),
      switched: 'Switched to 1080p · 4K stalled',
    })).toBe('Loading… · Switched to 1080p · 4K stalled');

    expect(buffering_pill_text({
      message: 'Loading…',
      transfer: null,
      switched: null,
    })).toBe('Loading…');
  });
});

describe('stage_locks_hud', () => {
  it('locks the HUD during desktop loading, buffering, and errors, while keeping steady playback and touch mid-playback buffering toggleable', () => {
    expect(stage_locks_hud({
      has_file: false,
      session: null,
      state: INITIAL_STATE,
      touch: false,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 0,
    })).toBe(true);

    expect(stage_locks_hud({
      has_file: true,
      session: null,
      state: INITIAL_STATE,
      touch: false,
      ending: false,
      error: null,
      source_kind: 'local',
      start: 0,
    })).toBe(true);

    expect(stage_locks_hud({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 90 },
      touch: false,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 0,
    })).toBe(true);

    expect(stage_locks_hud({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: false, time: 90 },
      touch: false,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 0,
    })).toBe(false);

    expect(stage_locks_hud({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: false, time: 90 },
      touch: true,
      ending: false,
      error: 'Playback failed',
      source_kind: 'torrent',
      start: 0,
    })).toBe(true);

    expect(stage_locks_hud({
      has_file: true,
      session: null,
      state: INITIAL_STATE,
      touch: true,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 0,
    })).toBe(true);

    expect(stage_locks_hud({
      has_file: true,
      session: SESSION,
      state: { ...INITIAL_STATE, waiting: true, time: 245 },
      touch: true,
      ending: false,
      error: null,
      source_kind: 'torrent',
      start: 120,
    })).toBe(false);
  });
});
