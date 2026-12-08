import { useEffect, useState } from 'react';
import { error_message } from '../../catalog/client';
import { client_profile } from '../engine/client_profile';
import { close_session, open_session } from './api';
import type { FileSource, PlaybackSession, SessionTracks } from './types';

type Request = { key: string; start: number; tracks: SessionTracks };
type Opened = { key: string; request: Request; session: PlaybackSession | null; error: string | null };

export function use_session(title_id: string, source: FileSource | null, start: number) {
  const source_key = source ? `${source.info_hash}/${source.file_index}` : null;
  const session_key = `${title_id}:${source_key ?? ''}`;
  const [raw_request, set_request] = useState<Request>({ key: session_key, start, tracks: {} });
  const request = raw_request.key === session_key ? raw_request : { key: session_key, start, tracks: {} };
  const [opened, set_opened] = useState<Opened | null>(null);

  useEffect(() => {
    if (!source) return;
    const controller = new AbortController();
    let id: string | null = null;
    client_profile()
      .then(client => open_session(title_id, source, client, request.start, request.tracks, controller.signal))
      .then(session => {
        id = session.id;
        if (controller.signal.aborted) close_session(session.id);
        else set_opened({ key: session_key, request, session, error: null });
      })
      .catch((cause: unknown) => {
        if (!controller.signal.aborted) set_opened({ key: session_key, request, session: null, error: error_message(cause) });
      });
    return () => {
      controller.abort();
      if (id) close_session(id);
    };
  }, [title_id, source_key, session_key, request]);

  const current = opened && opened.key === session_key && opened.request === request ? opened : null;
  return {
    session: current?.session ?? null,
    error: current?.error ?? null,
    start: request.start,
    tracks: request.tracks,
    restart: (at: number, tracks: SessionTracks) => set_request(previous => {
      const base = previous.key === session_key ? previous.tracks : {};
      return { key: session_key, start: at, tracks: { ...base, ...tracks } };
    }),
  };
}
