import { useEffect, useRef } from 'react';
import type { Engine, SubtitleFile } from '../engine/types';
import type { PlaybackSession } from '../session/types';

function subtitle_files(session: PlaybackSession): SubtitleFile[] {
  return session.subtitle_tracks.flatMap(track => track.url ? [{ id: track.index, url: track.url, language: track.language, title: track.title }] : []);
}

interface StageMetadata {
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
  const latest = useRef({ start, subtitle, metadata });
  latest.current = { start, subtitle, metadata };

  useEffect(() => {
    if (!engine || !session) return;
    const { start: begin, subtitle: choice, metadata: info } = latest.current;
    engine.load({
      url: session.url,
      protocol: session.protocol,
      start: begin,
      subtitles: subtitle_files(session),
      subtitle: choice,
      title: info?.title,
      subtitle_text: info?.subtitle_text,
      artwork_url: info?.artwork_url,
    });
  }, [engine, session]);
}
