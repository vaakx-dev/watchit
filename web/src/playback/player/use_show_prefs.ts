import { useCallback, useEffect, useRef, useState } from 'react';
import { request, send } from '../../catalog/client';
import type { ShowPreferences } from '../../generated/profiles/ShowPreferences';
import type { ShowPreferencesPatch } from '../../generated/profiles/ShowPreferencesPatch';
import { read_storage, write_storage } from '../../platform/storage';
import { clamp_subtitle_offset, PLAYBACK_SPEEDS, SUBTITLE_OFFSET_STEP } from '../engine/subtitle_offset';
import type { Engine } from '../engine/types';

export interface ShowPlaybackPrefs {
  speed: number;
  subtitle_offset: number;
  audio_lang: string | null;
  subtitle_lang: string | null;
}

const STORAGE_PREFIX = 'watchit.show_prefs.';
const DEFAULTS: ShowPlaybackPrefs = { speed: 1, subtitle_offset: 0, audio_lang: null, subtitle_lang: null };

function storage_key(scope: string) {
  return `${STORAGE_PREFIX}${scope}`;
}

function valid_speed(value: number | undefined): number {
  if (typeof value === 'number' && PLAYBACK_SPEEDS.includes(value as (typeof PLAYBACK_SPEEDS)[number])) return value;
  return DEFAULTS.speed;
}

function read_local_prefs(scope: string): ShowPlaybackPrefs {
  try {
    const raw = read_storage(storage_key(scope));
    if (!raw) return DEFAULTS;
    const parsed = JSON.parse(raw) as Partial<ShowPlaybackPrefs>;
    return {
      speed: valid_speed(parsed.speed),
      subtitle_offset: typeof parsed.subtitle_offset === 'number' ? clamp_subtitle_offset(parsed.subtitle_offset) : DEFAULTS.subtitle_offset,
      audio_lang: typeof parsed.audio_lang === 'string' ? parsed.audio_lang : null,
      subtitle_lang: typeof parsed.subtitle_lang === 'string' ? parsed.subtitle_lang : null,
    };
  } catch {
    return DEFAULTS;
  }
}

function write_local_prefs(scope: string, prefs: ShowPlaybackPrefs) {
  write_storage(storage_key(scope), JSON.stringify(prefs));
}

function from_server(data: ShowPreferences): ShowPlaybackPrefs {
  return {
    speed: valid_speed(data.playback_rate),
    subtitle_offset: clamp_subtitle_offset(data.subtitle_offset_ms / 1000),
    audio_lang: data.audio_lang,
    subtitle_lang: data.subtitle_lang,
  };
}

function to_patch(patch: Partial<ShowPlaybackPrefs>): ShowPreferencesPatch {
  const out: ShowPreferencesPatch = {};
  if (patch.speed !== undefined) out.playback_rate = patch.speed;
  if (patch.subtitle_offset !== undefined) out.subtitle_offset_ms = Math.round(clamp_subtitle_offset(patch.subtitle_offset) * 1000);
  if (patch.audio_lang !== undefined) out.audio_lang = patch.audio_lang;
  if (patch.subtitle_lang !== undefined) out.subtitle_lang = patch.subtitle_lang;
  return out;
}

export function use_show_prefs(scope_id: string, engine: Engine | null) {
  const [state, set_state] = useState<{ scope: string; prefs: ShowPlaybackPrefs }>(() => ({
    scope: scope_id,
    prefs: read_local_prefs(scope_id),
  }));
  const dirty_ref = useRef<{ scope: string; keys: Set<keyof ShowPlaybackPrefs> }>({
    scope: scope_id,
    keys: new Set(),
  });
  if (dirty_ref.current.scope !== scope_id) {
    dirty_ref.current = { scope: scope_id, keys: new Set() };
  }
  const prefs = state.scope === scope_id ? state.prefs : read_local_prefs(scope_id);

  useEffect(() => {
    const controller = new AbortController();
    void request<ShowPreferences>(`/api/profiles/show-prefs/${encodeURIComponent(scope_id)}`, { signal: controller.signal })
      .then(server => {
        if (controller.signal.aborted) return;
        const loaded = from_server(server);
        set_state(current => {
          const dirty = dirty_ref.current.scope === scope_id ? dirty_ref.current.keys : new Set<keyof ShowPlaybackPrefs>();
          const base = current.scope === scope_id ? current.prefs : read_local_prefs(scope_id);
          const merged: ShowPlaybackPrefs = {
            speed: dirty.has('speed') ? base.speed : loaded.speed,
            subtitle_offset: dirty.has('subtitle_offset') ? base.subtitle_offset : loaded.subtitle_offset,
            audio_lang: dirty.has('audio_lang') ? base.audio_lang : loaded.audio_lang,
            subtitle_lang: dirty.has('subtitle_lang') ? base.subtitle_lang : loaded.subtitle_lang,
          };
          write_local_prefs(scope_id, merged);
          return { scope: scope_id, prefs: merged };
        });
      })
      .catch(() => undefined);
    return () => controller.abort();
  }, [scope_id]);

  useEffect(() => {
    if (!engine) return;
    engine.set_speed(prefs.speed);
    engine.set_subtitle_offset(prefs.subtitle_offset);
  }, [engine, prefs.speed, prefs.subtitle_offset]);

  const update = useCallback((patch: Partial<ShowPlaybackPrefs>) => {
    if (dirty_ref.current.scope !== scope_id) {
      dirty_ref.current = { scope: scope_id, keys: new Set() };
    }
    for (const key of Object.keys(patch) as (keyof ShowPlaybackPrefs)[]) {
      if (patch[key] !== undefined) dirty_ref.current.keys.add(key);
    }
    set_state(current => {
      const base = current.scope === scope_id ? current.prefs : read_local_prefs(scope_id);
      const next: ShowPlaybackPrefs = {
        speed: patch.speed ?? base.speed,
        subtitle_offset: patch.subtitle_offset !== undefined ? clamp_subtitle_offset(patch.subtitle_offset) : base.subtitle_offset,
        audio_lang: patch.audio_lang !== undefined ? patch.audio_lang : base.audio_lang,
        subtitle_lang: patch.subtitle_lang !== undefined ? patch.subtitle_lang : base.subtitle_lang,
      };
      write_local_prefs(scope_id, next);
      return { scope: scope_id, prefs: next };
    });
    void send<ShowPreferences>(`/api/profiles/show-prefs/${encodeURIComponent(scope_id)}`, 'PATCH', to_patch(patch)).catch(() => undefined);
  }, [scope_id]);

  const set_speed = useCallback((speed: number) => update({ speed }), [update]);
  const nudge_subtitle_offset = useCallback((delta: number) => {
    if (dirty_ref.current.scope !== scope_id) {
      dirty_ref.current = { scope: scope_id, keys: new Set() };
    }
    dirty_ref.current.keys.add('subtitle_offset');
    let next_offset = 0;
    set_state(current => {
      const base = current.scope === scope_id ? current.prefs : read_local_prefs(scope_id);
      next_offset = clamp_subtitle_offset(base.subtitle_offset + delta);
      const next: ShowPlaybackPrefs = { ...base, subtitle_offset: next_offset };
      write_local_prefs(scope_id, next);
      return { scope: scope_id, prefs: next };
    });
    void send<ShowPreferences>(
      `/api/profiles/show-prefs/${encodeURIComponent(scope_id)}`,
      'PATCH',
      to_patch({ subtitle_offset: next_offset }),
    ).catch(() => undefined);
  }, [scope_id]);
  const reset_subtitle_offset = useCallback(() => update({ subtitle_offset: 0 }), [update]);
  const remember_audio_lang = useCallback((audio_lang: string | null) => update({ audio_lang }), [update]);
  const remember_subtitle_lang = useCallback((subtitle_lang: string | null) => update({ subtitle_lang }), [update]);

  return {
    speed: prefs.speed,
    subtitle_offset: prefs.subtitle_offset,
    audio_lang: prefs.audio_lang,
    subtitle_lang: prefs.subtitle_lang,
    set_speed,
    set_subtitle_offset: (offset: number) => update({ subtitle_offset: offset }),
    nudge_subtitle_offset,
    nudge_earlier: () => nudge_subtitle_offset(-SUBTITLE_OFFSET_STEP),
    nudge_later: () => nudge_subtitle_offset(SUBTITLE_OFFSET_STEP),
    reset_subtitle_offset,
    remember_audio_lang,
    remember_subtitle_lang,
  };
}
