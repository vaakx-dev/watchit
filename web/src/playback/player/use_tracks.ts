import { useState } from 'react';
import type { Engine, EngineState } from '../engine/types';
import type { PlaybackSession, SessionTracks } from '../session/types';
import { track_option, type TrackOption } from './tracks';

export type TrackMenu = { options: TrackOption[]; selected: number | null; select: (id: number | null) => void };

type Session = { session: PlaybackSession | null; tracks: SessionTracks; restart: (tracks: SessionTracks) => void };

export function build_android_subtitle_menu(
  engine: Engine,
  state: EngineState,
  session: PlaybackSession | null,
  selected_sidecar: number | null,
  set_selected_sidecar: (id: number | null) => void,
): TrackMenu {
  const embedded = state.subtitle_tracks.map((track, index) => track_option(track.id, track, index));
  const sidecars = (session?.subtitle_tracks ?? []).filter(track => track.external && Boolean(track.url));
  const external_options = sidecars.map((track, index) =>
    track_option(track.index, { ...track, channels: null }, embedded.length + index));
  return {
    options: [...embedded, ...external_options],
    selected: selected_sidecar ?? state.subtitle,
    select: id => {
      const sidecar = id === null ? undefined : sidecars.find(track => track.index === id);
      if (sidecar && sidecar.url) {
        set_selected_sidecar(sidecar.index);
        engine.load_external_subtitle({
          label: sidecar.title ?? sidecar.language ?? 'Subtitle',
          lang: sidecar.language ?? '',
          url: sidecar.url,
        });
        return;
      }
      set_selected_sidecar(null);
      engine.select_subtitle(id);
    },
  };
}

function native_menus(engine: Engine, state: EngineState): { audio: TrackMenu; subtitles: TrackMenu } {
  return {
    audio: { options: state.audio_tracks.map((track, index) => track_option(track.id, track, index)), selected: state.audio, select: id => { if (id !== null) engine.select_audio(id); } },
    subtitles: { options: state.subtitle_tracks.map((track, index) => track_option(track.id, track, index)), selected: state.subtitle, select: engine.select_subtitle },
  };
}

export function use_tracks(engine: Engine | null, state: EngineState, { session, tracks, restart }: Session) {
  const [text_subtitle, set_text_subtitle] = useState<number | null>(null);
  const [android_sidecar, set_android_sidecar] = useState<{ session_id: string | null; id: number | null }>({
    session_id: null,
    id: null,
  });

  if (engine?.kind === 'mpv') return { ...native_menus(engine, state), text_subtitle: null };
  if (engine?.kind === 'android') {
    const session_id = session?.id ?? null;
    const selected_sidecar = android_sidecar.session_id === session_id ? android_sidecar.id : null;
    const menus = native_menus(engine, state);
    return {
      audio: menus.audio,
      subtitles: build_android_subtitle_menu(
        engine,
        state,
        session,
        selected_sidecar,
        id => set_android_sidecar({ session_id, id }),
      ),
      text_subtitle: null,
    };
  }

  const audio_tracks = session?.audio_tracks ?? [];
  const subtitle_tracks = session?.subtitle_tracks ?? [];
  const burned = tracks.subtitle_track ?? null;

  function select_subtitle(id: number | null) {
    const track = subtitle_tracks.find(item => item.index === id);
    if (track && !track.url) {
      set_text_subtitle(null);
      restart({ subtitle_track: track.index });
      return;
    }
    set_text_subtitle(id);
    if (burned !== null) restart({ subtitle_track: null });
    else engine?.select_subtitle(id);
  }

  const selected_audio = tracks.audio_track ?? audio_tracks.find(track => track.default)?.index ?? audio_tracks[0]?.index ?? null;

  return {
    audio: {
      options: audio_tracks.map((track, index) => track_option(track.index, track, index)),
      selected: selected_audio,
      select: (id: number | null) => { if (id !== null && id !== selected_audio) restart({ audio_track: id }); },
    },
    subtitles: {
      options: subtitle_tracks.map((track, index) => track_option(track.index, { ...track, channels: null }, index)),
      selected: burned ?? state.subtitle,
      select: select_subtitle,
    },
    text_subtitle,
  };
}
