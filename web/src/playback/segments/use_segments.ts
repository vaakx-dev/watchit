import { useCallback, useEffect, useRef, useState } from 'react';
import { use_binge_preferences } from '../binge/preferences';
import {
  active_skip_segment,
  create_auto_skip_session,
  fetch_segments,
  should_auto_skip,
  type PlaybackSegment,
} from './segments';

export interface UseSegmentsOptions {
  auto_skip_disabled?: boolean;
}

export function use_segments(
  title_id: string,
  session_id: string | null,
  time: number,
  on_seek: (seconds: number) => void,
  options?: UseSegmentsOptions,
) {
  const auto_skip_disabled = Boolean(options?.auto_skip_disabled);
  const prefs = use_binge_preferences();
  const [state, set_state] = useState<{ key: string; segments: PlaybackSegment[] }>({ key: '', segments: [] });
  const [undo_skip, set_undo_skip] = useState(false);
  const auto_skip = useRef(create_auto_skip_session());
  const time_ref = useRef(time);
  time_ref.current = time;
  const seek_ref = useRef(on_seek);
  seek_ref.current = on_seek;
  const key = session_id ? `${title_id}:${session_id}` : '';
  const segments = state.key === key ? state.segments : [];

  useEffect(() => {
    auto_skip.current.reset();
    set_undo_skip(false);
  }, [key]);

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
    if (auto_skip_disabled) return;
    const trigger = auto_skip.current.evaluate(title_id, skip, time_ref.current, prefs);
    if (!trigger) return;
    seek_ref.current(trigger.seek_to);
    set_undo_skip(true);
  }, [auto_skip_disabled, prefs.auto_skip_intros, prefs.auto_skip_recaps, skip, title_id]);

  const undo_auto_skip = useCallback(() => {
    const target = auto_skip.current.undo();
    if (target !== null) seek_ref.current(target);
    set_undo_skip(false);
  }, []);

  const will_auto_skip = !auto_skip_disabled
    && should_auto_skip(skip, prefs)
    && !auto_skip.current.has_skipped(title_id, skip);

  return { segments, skip: will_auto_skip ? null : skip, undo_skip, undo_auto_skip };
}
