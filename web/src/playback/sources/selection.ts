import type { PcMediaItem } from '../../sync/api';
import type { LocalFile, TorrentResult } from '../../torrents/types';
import { pick_provider } from '../providers';
import { preference, source_key, type PlaySource } from './types';

export type EmbedSource = Extract<PlaySource, { kind: 'embed' }>;
export type PcSource = Extract<PlaySource, { kind: 'pc' }>;

export const MAX_AUTO_SKIPS = 5;

export interface SourceSelectionInput {
  local: readonly PlaySource[];
  pc?: readonly PcSource[];
  prefer_pc?: boolean;
  torrents: readonly PlaySource[];
  embeds: readonly EmbedSource[];
  stalled: readonly string[];
  remembered: string | null;
  chosen: string | null;
  files_loading: boolean;
  search_loading: boolean;
  max_auto_skips?: number;
}

export interface SourceSelection {
  selected: PlaySource | undefined;
  automatic_pick: boolean;
}

export function local_sources(files: readonly LocalFile[]): PlaySource[] {
  return [...files].sort((a, b) => b.progress - a.progress).map(file => ({ kind: 'local', file }));
}

export function pc_sources(items: readonly PcMediaItem[]): PcSource[] {
  return items.filter(item => item.ready).map(item => ({ kind: 'pc', item }));
}

export function torrent_sources(results: readonly TorrentResult[]): PlaySource[] {
  return results.map(result => ({ kind: 'torrent', result }));
}

function pick_embed(embeds: readonly EmbedSource[], remembered: string | null) {
  const provider = pick_provider(embeds.map(embed => embed.provider), remembered);
  return embeds.find(embed => embed.provider === provider);
}

export function select_source(input: SourceSelectionInput): SourceSelection {
  const { local, torrents, embeds, stalled, remembered, chosen, files_loading, search_loading } = input;
  const max_auto_skips = input.max_auto_skips ?? MAX_AUTO_SKIPS;
  const can_auto_skip = stalled.length < max_auto_skips;
  const pc = input.pc ?? [];
  const all = [...local, ...pc, ...torrents, ...embeds];
  const explicit = chosen !== null ? all.find(source => source_key(source) === chosen) : undefined;
  if (explicit) return { selected: explicit, automatic_pick: false };

  const preferred = all.find(source => preference(source) === remembered);
  if (preferred && !stalled.includes(source_key(preferred))) {
    return { selected: preferred, automatic_pick: preferred.kind === 'torrent' && can_auto_skip };
  }
  if (remembered?.startsWith('torrent:') && search_loading) return { selected: undefined, automatic_pick: false };
  if (remembered?.startsWith('local:') && files_loading) return { selected: undefined, automatic_pick: false };

  if (local[0]) return { selected: local[0], automatic_pick: false };
  if (input.prefer_pc && pc[0]) return { selected: pc[0], automatic_pick: false };

  if (files_loading || search_loading) return { selected: undefined, automatic_pick: false };

  const live_torrent = torrents.find(source => !stalled.includes(source_key(source)));
  if (live_torrent) return { selected: live_torrent, automatic_pick: can_auto_skip };

  if (pc[0]) return { selected: pc[0], automatic_pick: false };

  return { selected: pick_embed(embeds, null), automatic_pick: false };
}
