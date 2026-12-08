import { useEffect, useRef } from 'react';
import type { Engine, SubtitleFile } from '../engine/types';
import type { PlaybackSession } from '../session/types';

function subtitle_files(session: PlaybackSession): SubtitleFile[] {
  return session.subtitle_tracks.flatMap(track => track.url ? [{ id: track.index, url: track.url, language: track.language, title: track.title }] : []);
}

export interface StageMetadata {
  title?: string;
  subtitle_text?: string;
  artwork_url?: string;
}

export function use_stage_load(
  engine: Engine | null,
  session: PlaybackSession | null,
  start: number,
  subtitle: number | null,
  metadata?: StageMetadata,
) {
  const choice = useRef(subtitle);
  choice.current = subtitle;
  const title = metadata?.title;
  const subtitle_text = metadata?.subtitle_text;
  const artwork_url = metadata?.artwork_url;

  useEffect(() => {
    if (!engine || !session) return;
    engine.load({
      url: session.url,
      protocol: session.protocol,
      start,
      subtitles: subtitle_files(session),
      subtitle: choice.current,
      title,
      subtitle_text,
      artwork_url,
    });
  }, [artwork_url, engine, session, subtitle_text, title]);
}
