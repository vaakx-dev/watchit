import { useEffect, useRef, useState } from 'react';
import { error_message, request } from '../../catalog/client';

export interface ExternalSubtitle {
  id: string;
  lang: string;
  label: string;
  url: string;
}

const EXTERNAL_FETCH_PREFIX = '/api/playback/subtitles/external/fetch?';

export function external_subtitle_vtt_url(url: string) {
  if (url.startsWith(EXTERNAL_FETCH_PREFIX)) return url;
  return `${EXTERNAL_FETCH_PREFIX}url=${encodeURIComponent(url)}`;
}

async function fetch_external_subtitles(title_id: string, signal?: AbortSignal): Promise<ExternalSubtitle[]> {
  const response = await request<{ subtitles: ExternalSubtitle[] }>(`/api/playback/subtitles/external/${encodeURIComponent(title_id)}`, { signal });
  return Array.isArray(response.subtitles) ? response.subtitles : [];
}

export function use_external_subtitles(title_id: string, enabled: boolean) {
  const [state, set_state] = useState<{ title_id: string; items: ExternalSubtitle[]; loading: boolean; error: string | null }>({
    title_id: '',
    items: [],
    loading: false,
    error: null,
  });
  const [selected_id, set_selected_id] = useState<string | null>(null);
  const loaded_title = useRef<string | null>(null);

  useEffect(() => {
    if (!enabled || loaded_title.current === title_id) return;
    const controller = new AbortController();
    set_state({ title_id, items: [], loading: true, error: null });
    void fetch_external_subtitles(title_id, controller.signal).then(items => {
      if (controller.signal.aborted) return;
      loaded_title.current = title_id;
      set_state({ title_id, items, loading: false, error: null });
    }, (cause: unknown) => {
      if (controller.signal.aborted) return;
      set_state({ title_id, items: [], loading: false, error: error_message(cause) });
    });
    return () => controller.abort();
  }, [title_id, enabled]);

  return {
    items: state.title_id === title_id ? state.items : [],
    loading: state.title_id === title_id && state.loading,
    error: state.title_id === title_id ? state.error : null,
    selected_id,
    set_selected_id,
  };
}
