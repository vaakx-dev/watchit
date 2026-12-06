import { useMemo, useState } from 'react';
import { use_resource } from '../../catalog/api';
import { error_message, send } from '../../catalog/client';
import { TITLE_ID } from '../../catalog/identity';
import type { Title } from '../../catalog/types';
import type { PlaybackPreference } from '../../library/types';
import { use_pc_media } from '../../sync/use_pc_media';
import { delete_transfer, local_files_url, search_url } from '../../torrents/api';
import { current_transfers, remove_transfer } from '../../torrents/transfer_store';
import type { LocalFile, TorrentResult } from '../../torrents/types';
import { PROVIDERS } from '../providers';
import { local_sources, pc_sources, select_source, torrent_sources, type EmbedSource } from './selection';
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

export function cleanup_stalled_stream(source: PlaySource, transfers: readonly { id: string; info_hash: string; kind: string }[],
  remove: (id: string) => void = id => { remove_transfer(id); void delete_transfer(id, true).catch(() => undefined); }) {
  if (source.kind !== 'torrent') return false;
  const transfer = transfers.find(item => item.info_hash === source.result.info_hash && item.kind === 'stream');
  if (!transfer) return false;
  remove(transfer.id);
  return true;
}

export function use_sources(title: Title, remembered: string | null, initial_pc_id?: string) {
  const searchable = TITLE_ID.test(title.id);
  const files = use_resource<{ files: LocalFile[] }>(searchable ? local_files_url(title.id) : null, { cache: false });
  const search = use_resource<{ results: TorrentResult[] }>(searchable ? search_url(title.id) : null, { cache: false });
  const pc_media = use_pc_media(title.id);
  const [raw_state, set_state] = useState<SourceState>(() => empty_state(title.id, initial_pc_id));
  const state = raw_state.title_id === title.id ? raw_state : empty_state(title.id, initial_pc_id);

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

  function update_state(updater: (current: SourceState) => SourceState) {
    set_state(current => updater(current.title_id === title.id ? current : empty_state(title.id, initial_pc_id)));
  }

  function skip_stalled(source: PlaySource) {
    const key = source_key(source);
    cleanup_stalled_stream(source, current_transfers());
    update_state(current => ({
      ...current,
      stalled: current.stalled.includes(key) ? current.stalled : [...current.stalled, key],
      switched_from: source,
    }));
  }

  function choose(source: PlaySource) {
    update_state(current => ({ ...current, chosen: source_key(source), save_error: null }));
    send<PlaybackPreference>(`/api/library/${encodeURIComponent(title.id)}/playback`, 'PATCH', { source: preference(source) })
      .catch((cause: unknown) => update_state(current => ({ ...current, save_error: error_message(cause) })));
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
    retry: search.retry,
  };
}

export type Sources = ReturnType<typeof use_sources>;
