import { useEffect, useRef, useState } from 'react';
import { use_binge_preferences } from '../binge/preferences';
import { active_skip_segment, fetch_segments, type PlaybackSegment } from './segments';

export function use_segments(title_id: string, session_id: string | null, time: number, on_seek: (seconds: number) => void) {
  const { auto_skip_intros } = use_binge_preferences();
  const [state, set_state] = useState<{ key: string; segments: PlaybackSegment[] }>({ key: '', segments: [] });
  const auto_skipped = useRef<string | null>(null);
  const seek_ref = useRef(on_seek);
  seek_ref.current = on_seek;
  const key = session_id ? `${title_id}:${session_id}` : '';
  const segments = state.key === key ? state.segments : [];

  useEffect(() => {
    if (!session_id) return;
    const controller = new AbortController();
    void fetch_segments(title_id, session_id, controller.signal).then(loaded => {
      if (!controller.signal.aborted) set_state({ key, segments: loaded });
    });
    return () => controller.abort();
  }, [title_id, session_id, key]);

  const skip = active_skip_segment(segments, time);

  useEffect(() => {
    if (!auto_skip_intros || skip?.kind !== 'intro') return;
    const skip_id = `${title_id}:${skip.start_secs}`;
    if (auto_skipped.current === skip_id) return;
    auto_skipped.current = skip_id;
    seek_ref.current(skip.end_secs);
  }, [auto_skip_intros, skip, title_id]);

  return { segments, skip };
}
