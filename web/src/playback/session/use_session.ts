import { useCallback, useEffect, useState } from 'react';
import { error_message } from '../../catalog/client';
import { client_profile } from '../engine/client_profile';
import { close_session, open_session } from './api';
import type { FileSource, PlaybackSession, SessionTracks } from './types';

const EMPTY_TRACKS: SessionTracks = {};

interface RequestOverride {
  key: string;
  attempt: number;
  start: number;
  tracks: SessionTracks;
}

interface Opened {
  request_id: string;
  session: PlaybackSession | null;
  error: string | null;
}

export function use_session(title_id: string, source: FileSource | null, start: number) {
  const info_hash = source?.info_hash ?? null;
  const file_index = source?.file_index ?? null;
  const source_key = info_hash !== null && file_index !== null ? `${info_hash}/${file_index}` : null;
  const session_key = `${title_id}:${source_key ?? ''}`;
  const [override, set_override] = useState<RequestOverride | null>(null);
  const [opened, set_opened] = useState<Opened | null>(null);

  const active_override = override?.key === session_key ? override : null;
  const attempt = active_override?.attempt ?? 0;
  const request_start = active_override?.start ?? start;
  const tracks = active_override?.tracks ?? EMPTY_TRACKS;
  const request_id = `${session_key}#${attempt}`;

  useEffect(() => {
    set_override(current => current && current.key !== session_key ? null : current);
  }, [session_key]);

  useEffect(() => {
    if (info_hash === null || file_index === null) return;
    const controller = new AbortController();
    let id: string | null = null;
    const file: FileSource = { info_hash, file_index };
    client_profile()
      .then(client => open_session(title_id, file, client, request_start, tracks, controller.signal))
      .then(session => {
        id = session.id;
        if (controller.signal.aborted) close_session(session.id);
        else set_opened({ request_id, session, error: null });
      })
      .catch((cause: unknown) => {
        if (!controller.signal.aborted) set_opened({ request_id, session: null, error: error_message(cause) });
      });
    return () => {
      controller.abort();
      if (id) close_session(id);
      set_opened(current => current?.request_id === request_id ? null : current);
    };
  }, [title_id, info_hash, file_index, request_id]);

  const restart = useCallback((at: number, next_tracks: SessionTracks) => {
    set_override(previous => {
      const same = previous?.key === session_key;
      const base = same ? previous.tracks : EMPTY_TRACKS;
      return {
        key: session_key,
        attempt: (same ? previous.attempt : 0) + 1,
        start: at,
        tracks: { ...base, ...next_tracks },
      };
    });
  }, [session_key]);

  const current = opened?.request_id === request_id ? opened : null;
  return {
    session: current?.session ?? null,
    error: current?.error ?? null,
    start: request_start,
    tracks,
    restart,
  };
}
