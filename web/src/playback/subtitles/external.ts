import { useEffect, useRef, useState } from 'react';
import { request } from '../../catalog/client';

export interface ExternalSubtitle {
  id: string;
  lang: string;
  label: string;
  url: string;
}

export function external_subtitle_vtt_url(url: string) {
  return `/api/playback/subtitles/external/fetch?url=${encodeURIComponent(url)}`;
}

export async function fetch_external_subtitles(title_id: string, signal?: AbortSignal): Promise<ExternalSubtitle[]> {
  const response = await request<{ subtitles: ExternalSubtitle[] }>(`/api/playback/subtitles/external/${encodeURIComponent(title_id)}`, { signal })
    .catch(() => ({ subtitles: [] }));
  return Array.isArray(response.subtitles) ? response.subtitles : [];
}

export function use_external_subtitles(title_id: string, enabled: boolean) {
  const [state, set_state] = useState<{ title_id: string; items: ExternalSubtitle[]; loading: boolean }>({
    title_id: '',
    items: [],
    loading: false,
  });
  const [selected_id, set_selected_id] = useState<string | null>(null);
  const loaded_title = useRef<string | null>(null);

  useEffect(() => {
    if (!enabled || loaded_title.current === title_id) return;
    const controller = new AbortController();
    set_state({ title_id, items: [], loading: true });
    void fetch_external_subtitles(title_id, controller.signal).then(items => {
      if (controller.signal.aborted) return;
      loaded_title.current = title_id;
      set_state({ title_id, items, loading: false });
    });
    return () => controller.abort();
  }, [title_id, enabled]);

  return {
    items: state.title_id === title_id ? state.items : [],
    loading: state.title_id === title_id && state.loading,
    selected_id,
    set_selected_id,
  };
}
