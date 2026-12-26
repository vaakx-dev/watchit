import { useEffect, useRef } from 'react';
import type { Engine, EngineState, EngineTrack } from '../engine/types';
import type { PlaybackSession } from '../session/types';
import { external_subtitle_vtt_url, use_external_subtitles } from '../subtitles/external';
import type { ExternalSubtitleMenu } from './settings_menu';
import type { TrackMenu } from './use_tracks';

interface SessionTrackRef {
  index: number;
  language: string | null;
  external?: boolean;
  url?: string | null;
}

interface PreferredTrackPrefs {
  audio_lang: string | null;
  subtitle_lang: string | null;
  remember_audio_lang: (lang: string | null) => void;
  remember_subtitle_lang: (lang: string | null) => void;
}

interface UseTrackMenusOptions {
  title_id: string;
  reset_key: string;
  subtitles_menu_open: boolean;
  engine: Engine | null;
  native_engine: boolean;
  session: PlaybackSession | null;
  state: EngineState;
  audio: TrackMenu;
  subtitles: TrackMenu;
  prefs: PreferredTrackPrefs;
}

function find_preferred_track_id(
  lang: string,
  native_engine: boolean,
  native_tracks: readonly EngineTrack[],
  session_tracks: readonly SessionTrackRef[],
): number | undefined {
  const target = lang.toLowerCase();
  if (native_engine) {
    return native_tracks.find(track => track.language?.toLowerCase() === target)?.id
      ?? session_tracks.find(track => track.external && Boolean(track.url) && track.language?.toLowerCase() === target)?.index;
  }
  return session_tracks.find(track => track.language?.toLowerCase() === target)?.index;
}

function use_track_menus(options: UseTrackMenusOptions) {
  const {
    title_id,
    reset_key,
    subtitles_menu_open,
    engine,
    native_engine,
    session,
    state,
    audio,
    subtitles,
    prefs,
  } = options;

  const applied_audio = useRef<string | null>(null);
  const applied_sub = useRef<string | null>(null);
  const external_subtitles = use_external_subtitles(title_id, subtitles_menu_open);

  useEffect(() => {
    applied_audio.current = null;
    applied_sub.current = null;
  }, [reset_key]);

  useEffect(() => {
    if (!engine || !session || !prefs.audio_lang || applied_audio.current === session.id) return;
    const match = find_preferred_track_id(prefs.audio_lang, native_engine, state.audio_tracks, session.audio_tracks);
    if (match === undefined) return;
    applied_audio.current = session.id;
    if (match !== audio.selected) audio.select(match);
  }, [audio, engine, native_engine, prefs.audio_lang, session, state.audio_tracks]);

  useEffect(() => {
    if (!engine || !session || !prefs.subtitle_lang || applied_sub.current === session.id) return;
    const match = find_preferred_track_id(prefs.subtitle_lang, native_engine, state.subtitle_tracks, session.subtitle_tracks);
    if (match === undefined) return;
    applied_sub.current = session.id;
    if (match !== subtitles.selected) subtitles.select(match);
  }, [engine, native_engine, prefs.subtitle_lang, session, state.subtitle_tracks, subtitles]);

  const audio_menu: TrackMenu = {
    ...audio,
    select: (id: number | null) => {
      if (session) applied_audio.current = session.id;
      audio.select(id);
      const chosen = state.audio_tracks.find(track => track.id === id)?.language
        ?? session?.audio_tracks.find(track => track.index === id)?.language
        ?? null;
      if (chosen) prefs.remember_audio_lang(chosen);
    },
  };

  const subtitle_menu: TrackMenu = {
    ...subtitles,
    selected: external_subtitles.selected_id !== null ? null : subtitles.selected,
    select: (id: number | null) => {
      if (session) applied_sub.current = session.id;
      external_subtitles.set_selected_id(null);
      subtitles.select(id);
      const chosen = id === null ? null : (
        state.subtitle_tracks.find(track => track.id === id)?.language
        ?? session?.subtitle_tracks.find(track => track.index === id)?.language
        ?? null
      );
      prefs.remember_subtitle_lang(chosen);
    },
  };

  const external_menu: ExternalSubtitleMenu = {
    items: external_subtitles.items,
    loading: external_subtitles.loading,
    selected_id: external_subtitles.selected_id,
    select: sub => {
      if (session) applied_sub.current = session.id;
      external_subtitles.set_selected_id(sub.id);
      engine?.load_external_subtitle({ label: sub.label, lang: sub.lang, url: external_subtitle_vtt_url(sub.url) });
      prefs.remember_subtitle_lang(sub.lang);
    },
  };

  const subtitles_active = subtitle_menu.selected !== null || external_menu.selected_id !== null;
  const toggle_subtitles = () => subtitle_menu.select(subtitles_active ? null : subtitles.options[0]?.id ?? null);

  return {
    audio_menu,
    subtitle_menu,
    external_menu,
    subtitles_active,
    toggle_subtitles,
  };
}

export { find_preferred_track_id, use_track_menus };
