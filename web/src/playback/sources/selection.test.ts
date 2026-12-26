import { describe, expect, it } from 'vitest';
import type { LocalFile, TorrentResult } from '../../torrents/types';
import { PROVIDERS } from '../providers';
import { local_sources, MAX_AUTO_SKIPS, select_source, torrent_sources, type EmbedSource } from './selection';
import { preference, source_key } from './types';

const TORRENT_PREFERENCE = 'torrent';

function local_file(info_hash: string, progress: number, file_index = 0): LocalFile {
  return {
    info_hash,
    file_index,
    name: `${info_hash}.mkv`,
    size_bytes: 1_000_000,
    progress,
    resolution: '1080p',
    hdr: [],
    quality_label: '1080p',
    summary: '1080p · Ready on this server',
    tags: progress >= 1 ? ['Downloaded'] : [],
  };
}

function torrent_result(info_hash: string, file_index: number | null = 0): TorrentResult {
  return {
    info_hash,
    file_index,
    filename: `${info_hash}.mkv`,
    name: info_hash,
    size_bytes: 2_000_000,
    seeders: 20,
    resolution: '1080p',
    hdr: [],
    video_codec: 'h265',
    audio: 'aac',
    languages: ['en'],
    site: null,
    season_pack: false,
    quality_label: '1080p',
    health: 'good',
    summary: '1080p · Good',
    recommended_reason: null,
    tags: [],
  };
}

function embeds_list(): EmbedSource[] {
  return PROVIDERS.map(provider => ({ kind: 'embed', provider }));
}

describe('select_source', () => {
  it('selects a ready local file immediately even while torrent search is still loading', () => {
    const local = local_sources([local_file('partial', 0.4), local_file('complete', 1)]);
    const { selected, automatic_pick } = select_source({
      local,
      torrents: [],
      embeds: embeds_list(),
      stalled: [],
      remembered: null,
      chosen: null,
      files_loading: false,
      search_loading: true,
    });
    expect(selected).toEqual(local[0]);
    expect(selected?.kind === 'local' && selected.file.info_hash).toBe('complete');
    expect(automatic_pick).toBe(false);
  });

  it('waits while loading when no local file is available', () => {
    const { selected, automatic_pick } = select_source({
      local: [],
      torrents: [],
      embeds: embeds_list(),
      stalled: [],
      remembered: null,
      chosen: null,
      files_loading: false,
      search_loading: true,
    });
    expect(selected).toBeUndefined();
    expect(automatic_pick).toBe(false);
  });

  it('respects a remembered embed provider immediately without waiting on search', () => {
    const embeds = embeds_list();
    const preferred = embeds[1]!;
    const { selected, automatic_pick } = select_source({
      local: local_sources([local_file('complete', 1)]),
      torrents: [],
      embeds,
      stalled: [],
      remembered: preferred.provider.id,
      chosen: null,
      files_loading: true,
      search_loading: true,
    });
    expect(selected).toBe(preferred);
    expect(automatic_pick).toBe(false);
  });

  it('prefers local and torrents when remembered preference is torrent', () => {
    const torrents = torrent_sources([torrent_result('t1'), torrent_result('t2')]);
    const { selected, automatic_pick } = select_source({
      local: [],
      torrents,
      embeds: embeds_list(),
      stalled: [],
      remembered: TORRENT_PREFERENCE,
      chosen: null,
      files_loading: false,
      search_loading: false,
    });
    expect(selected).toBe(torrents[0]);
    expect(automatic_pick).toBe(true);
  });

  it('reopens the chosen file within a pack and falls back if that file disappears or stalls', () => {
    const local = local_sources([local_file('local', 1), local_file('local', 1, 2)]);
    const torrents = torrent_sources([torrent_result('pack', 1), torrent_result('pack', 2)]);
    const input = {
      local, torrents, embeds: embeds_list(), chosen: null, stalled: [], files_loading: false, search_loading: false,
      remembered: preference(torrents[1]!),
    };
    expect(select_source({ ...input, torrents: [], search_loading: true }).selected).toBeUndefined();
    expect(select_source(input).selected).toBe(torrents[1]);
    expect(select_source({ ...input, stalled: [source_key(torrents[1]!)] }).selected).toBe(local[0]);
    expect(select_source({ ...input, torrents: [] }).selected).toBe(local[0]);
    expect(select_source({ ...input, remembered: preference(local[1]!) }).selected).toBe(local[1]);
  });

  it('skips stalled torrents and falls back to embed when all torrents stall', () => {
    const torrents = torrent_sources([torrent_result('t1'), torrent_result('t2')]);
    const embeds = embeds_list();

    const second = select_source({
      local: [],
      torrents,
      embeds,
      stalled: [source_key(torrents[0]!)],
      remembered: null,
      chosen: null,
      files_loading: false,
      search_loading: false,
    });
    expect(second.selected).toBe(torrents[1]);
    expect(second.automatic_pick).toBe(true);

    const fallback = select_source({
      local: [],
      torrents,
      embeds,
      stalled: torrents.map(source_key),
      remembered: null,
      chosen: null,
      files_loading: false,
      search_loading: false,
    });
    expect(fallback.selected).toEqual({ kind: 'embed', provider: embeds.find(embed => embed.provider.id === 'one-anime')!.provider });
    expect(fallback.automatic_pick).toBe(false);
  });

  it('gives explicit user selection highest priority and disables automatic_pick', () => {
    const local = local_sources([local_file('complete', 1)]);
    const torrents = torrent_sources([torrent_result('t1')]);
    const { selected, automatic_pick } = select_source({
      local,
      torrents,
      embeds: embeds_list(),
      stalled: [source_key(torrents[0]!)],
      remembered: null,
      chosen: source_key(torrents[0]!),
      files_loading: false,
      search_loading: false,
    });
    expect(selected).toBe(torrents[0]);
    expect(automatic_pick).toBe(false);
  });

  it('stops automatic_pick once MAX_AUTO_SKIPS has been reached', () => {
    const torrents = torrent_sources(Array.from({ length: MAX_AUTO_SKIPS + 2 }, (_, index) => torrent_result(`t${index}`)));
    const stalled = torrents.slice(0, MAX_AUTO_SKIPS).map(source_key);
    const { selected, automatic_pick } = select_source({
      local: [],
      torrents,
      embeds: embeds_list(),
      stalled,
      remembered: null,
      chosen: null,
      files_loading: false,
      search_loading: false,
    });
    expect(selected).toBe(torrents[MAX_AUTO_SKIPS]);
    expect(automatic_pick).toBe(false);
  });

  it('preserves source priority invariants across generated states', () => {
    let seed = 42;
    const next_int = (max: number) => {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      return seed % max;
    };
    const embeds = embeds_list();

    for (let trial = 0; trial < 100; trial++) {
      const local_count = next_int(4);
      const torrent_count = next_int(5);
      const local = local_sources(Array.from({ length: local_count }, (_, index) => local_file(`l${index}`, next_int(101) / 100, index)));
      const torrents = torrent_sources(Array.from({ length: torrent_count }, (_, index) => torrent_result(`t${index}`, index)));
      const stalled = torrents.filter(() => next_int(2) === 0).map(source_key);
      const files_loading = next_int(2) === 0;
      const search_loading = next_int(2) === 0;
      const remembered = next_int(3) === 0 ? TORRENT_PREFERENCE : null;

      const result = select_source({
        local,
        torrents,
        embeds,
        stalled,
        remembered,
        chosen: null,
        files_loading,
        search_loading,
      });

      if (local.length > 0) {
        expect(result.selected).toBe(local[0]);
        expect(result.automatic_pick).toBe(false);
      }
      if (result.automatic_pick) {
        expect(result.selected?.kind).toBe('torrent');
        expect(stalled).not.toContain(source_key(result.selected!));
      }
      for (let index = 1; index < local.length; index++) {
        const previous = local[index - 1]!;
        const current = local[index]!;
        if (previous.kind === 'local' && current.kind === 'local') {
          expect(previous.file.progress).toBeGreaterThanOrEqual(current.file.progress);
        }
      }
    }
  });
});
