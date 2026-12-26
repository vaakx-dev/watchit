import { useMemo, useRef, useState } from 'react';
import { remember, responses } from '../../cache/responses';
import { use_resource } from '../../catalog/api';
import { error_message, send } from '../../catalog/client';
import { TITLE_ID } from '../../catalog/identity';
import type { Title, TitleResult } from '../../catalog/types';
import type { PlaybackPreference } from '../../library/types';
import { use_pc_media } from '../../sync/use_pc_media';
import { local_files_url, search_url } from '../../torrents/api';
import type { LocalFile, TorrentResult } from '../../torrents/types';
import { PROVIDERS } from '../providers';
import { local_sources, MAX_AUTO_SKIPS, pc_sources, select_source, torrent_sources, type EmbedSource } from './selection';
import { preference, source_key, type PlaySource } from './types';

const NO_RESULTS: TorrentResult[] = [];

type SourceState = {
  title_id: string;
  chosen: string | null;
  save_error: string | null;
  stalled: string[];
  switched_from: PlaySource | null;
};

function empty_state(title_id: string, initial_pc_id?: string): SourceState {
  return { title_id, chosen: initial_pc_id ? `pc:${initial_pc_id}` : null, save_error: null, stalled: [], switched_from: null };
}

function failure(...resources: ({ status: string } & { error?: string })[]) {
  return resources.find(resource => resource.status === 'error')?.error ?? null;
}

export function use_sources(title: Title, remembered: string | null, initial_pc_id?: string) {
  const saving = useRef(Promise.resolve());
  const searchable = TITLE_ID.test(title.id);
  const files = use_resource<{ files: LocalFile[] }>(searchable ? local_files_url(title.id) : null, { cache: false });
  const search = use_resource<{ results: TorrentResult[] }>(searchable ? search_url(title.id) : null, { cache: false });
  const pc_media = use_pc_media(title.id);
  const [raw_state, set_state] = useState<SourceState>(() => empty_state(title.id, initial_pc_id));
  const state = raw_state.title_id === title.id ? raw_state : empty_state(title.id, initial_pc_id);
  if (raw_state !== state) set_state(state);

  const local = useMemo(
    () => (files.resource.status === 'ready' ? local_sources(files.resource.data.files) : []),
    [files.resource],
  );
  const pc = useMemo(() => pc_sources(pc_media.items), [pc_media.items]);
  const results = search.resource.status === 'ready' ? search.resource.data.results : NO_RESULTS;
  const torrents = useMemo(() => torrent_sources(results), [results]);
  const embeds: EmbedSource[] = useMemo(
    () => PROVIDERS.filter(provider => provider.url(title)).map(provider => ({ kind: 'embed', provider })),
    [title],
  );
  const files_loading = searchable && files.resource.status === 'loading';
  const search_loading = searchable && search.resource.status === 'loading';
  const { selected, automatic_pick } = select_source({
    local,
    pc,
    prefer_pc: pc_media.prefer_pc_now,
    torrents,
    embeds,
    stalled: state.stalled,
    remembered,
    chosen: state.chosen,
    files_loading,
    search_loading,
  });

  function skip_stalled(source: PlaySource) {
    const key = source_key(source);
    set_state(current => {
      if (current.title_id !== title.id || current.chosen !== state.chosen) return current;
      if (current.stalled.includes(key) || current.stalled.length >= MAX_AUTO_SKIPS) return current;
      return {
        ...current,
        stalled: [...current.stalled, key],
        switched_from: source,
      };
    });
  }

  function choose(source: PlaySource) {
    const chosen = source_key(source);
    set_state(current => ({ ...current, chosen, switched_from: null, save_error: null }));
    saving.current = saving.current.then(async () => {
      const saved = await send<PlaybackPreference>(`/api/library/${encodeURIComponent(title.id)}/playback`, 'PATCH', { source: preference(source) }, { keepalive: true });
      const url = `/api/titles/${encodeURIComponent(title.id)}`;
      const cached = responses.get<TitleResult>(url);
      if (cached) remember(url, { ...cached, playback_source: saved.source });
    }).catch((cause: unknown) => {
      set_state(current => current.title_id === title.id && current.chosen === chosen
        ? { ...current, save_error: error_message(cause) } : current);
    });
  }

  return {
    local,
    pc,
    pc_progress_for: pc_media.progress_for,
    download_from_pc: pc_media.download,
    torrents,
    results,
    embeds,
    selected,
    automatic_pick,
    switched_from: state.switched_from,
    searching: search_loading || (files_loading && local.length === 0),
    skip_stalled,
    search_error: failure(search.resource),
    save_error: state.save_error,
    choose,
    retry() {
      set_state(empty_state(title.id, initial_pc_id));
      files.retry();
      search.retry();
    },
  };
}

export type Sources = ReturnType<typeof use_sources>;
