import { describe, expect, it } from 'vitest';
import type { PcDownloadProgress } from '../sync/api';
import type { Transfer } from '../torrents/types';
import { library_items, show_group } from './downloaded/library_groups';
import { meta_lines, narrow_parts, transfer_detail, wide_parts } from './downloading/status_parts';
import { filter_and_sort_phone_downloads, filter_and_sort_transfers } from './filter';
import { moved } from './queue/queue_order';
import { readiness_text } from './readiness/readiness_text';
import { sections, waiting_places } from './states';

function transfer(overrides: Partial<Transfer> = {}): Transfer {
  return {
    id: 'tr-1',
    info_hash: 'hash-1',
    name: 'Movie 2025',
    title_id: 'tt1111111',
    kind: 'download',
    state: 'downloading',
    error: null,
    files: [],
    size_bytes: 2_000_000_000,
    downloaded_bytes: 1_000_000_000,
    progress: 0.5,
    download_bps: 5_000_000,
    upload_bps: 0,
    peers: 12,
    eta_seconds: 180,
    added_at: 100,
    notify_when_ready: false,
    pinned: false,
    readiness: { state: 'unknown', ready_in_seconds: null, bitrate_bps: null },
    queue_position: 0,
    ...overrides,
  };
}

describe('sections', () => {
  it('partitions downloads into downloading, downloaded, and cached streams and sorts queue order', () => {
    const list = [
      transfer({ id: 'q2', kind: 'download', state: 'queued', progress: 0, queue_position: 2, added_at: 10 }),
      transfer({ id: 'q1', kind: 'download', state: 'downloading', progress: 0.3, queue_position: 1, added_at: 20 }),
      transfer({ id: 'done', kind: 'download', state: 'completed', progress: 1, queue_position: null, added_at: 30 }),
      transfer({ id: 'seed', kind: 'download', state: 'seeding', progress: 1, queue_position: null, added_at: 40 }),
      transfer({ id: 'err100', kind: 'download', state: 'error', progress: 1, queue_position: 3, added_at: 50 }),
      transfer({ id: 'stream', kind: 'stream', state: 'downloading', progress: 0.2, queue_position: null, added_at: 60 }),
    ];

    const grouped = sections(list);
    expect(grouped.downloading.map(item => item.id)).toEqual(['q1', 'q2', 'err100']);
    expect(grouped.downloaded.map(item => item.id)).toEqual(['done', 'seed']);
    expect(grouped.cached.map(item => item.id)).toEqual(['stream']);
  });

  it('conserves every transfer into exactly one section across generated lists', () => {
    let seed = 7;
    const next_int = (max: number) => {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      return seed % max;
    };
    const states: Transfer['state'][] = ['metadata', 'queued', 'downloading', 'paused', 'seeding', 'completed', 'error'];

    for (let trial = 0; trial < 50; trial++) {
      const list = Array.from({ length: next_int(15) }, (_, index) => transfer({
        id: `t-${index}`,
        kind: next_int(3) === 0 ? 'stream' : 'download',
        state: states[next_int(states.length)]!,
        progress: next_int(2) === 0 ? 1 : next_int(100) / 100,
        queue_position: next_int(2) === 0 ? null : next_int(10),
        added_at: next_int(1000),
      }));
      const grouped = sections(list);
      const combined = [...grouped.downloading, ...grouped.downloaded, ...grouped.cached];
      expect(combined).toHaveLength(list.length);
      expect(new Set(combined.map(item => item.id)).size).toBe(list.length);

      for (let index = 1; index < grouped.downloading.length; index++) {
        const previous = grouped.downloading[index - 1]!;
        const current = grouped.downloading[index]!;
        const prev_pos = previous.queue_position ?? Number.MAX_SAFE_INTEGER;
        const curr_pos = current.queue_position ?? Number.MAX_SAFE_INTEGER;
        expect(prev_pos <= curr_pos).toBe(true);
      }
    }
  });
});

describe('library_items and show_group', () => {
  it('groups episodes and season packs by series, sorts seasons/episodes, and orders items by newest', () => {
    const movie = transfer({ id: 'm1', title_id: 'tt9999999', added_at: 200, size_bytes: 5_000_000_000 });
    const pack = transfer({
      id: 's1-pack',
      title_id: 'tt1234567',
      added_at: 300,
      size_bytes: 3_000_000_000,
      files: [
        { index: 0, name: 'S01E02.mkv', size_bytes: 1_500_000_000, progress: 1, title_id: 'tt1234567:1:2' },
        { index: 1, name: 'S01E01.mkv', size_bytes: 1_500_000_000, progress: 1, title_id: 'tt1234567:1:1' },
      ],
    });
    const single = transfer({
      id: 's2-ep1',
      title_id: 'tt1234567:2:1',
      added_at: 150,
      size_bytes: 1_200_000_000,
      files: [{ index: 0, name: 'S02E01.mkv', size_bytes: 1_200_000_000, progress: 1, title_id: 'tt1234567:2:1' }],
    });

    const items = library_items([movie, single, pack]);
    expect(items.map(item => item.kind)).toEqual(['show', 'movie']);
    const group = show_group('tt1234567', [single, pack]);
    expect(group.episodes).toBe(3);
    expect(group.size).toBe(4_200_000_000);
    expect(group.seasons.map(shelf => shelf.season)).toEqual([1, 2]);
    expect(group.seasons[0]!.episodes.map(ep => ep.episode)).toEqual([1, 2]);
    expect(group.seasons[0]!.episodes.every(ep => ep.pack)).toBe(true);
    expect(group.seasons[1]!.episodes[0]!.pack).toBe(false);
  });
});

describe('moved', () => {
  it('reorders items without mutating the input array and preserves all elements', () => {
    const original = ['a', 'b', 'c', 'd', 'e'];
    for (let from = 0; from < original.length; from++) {
      for (let to = 0; to < original.length; to++) {
        const result = moved(original, from, to);
        expect(original).toEqual(['a', 'b', 'c', 'd', 'e']);
        expect(result).toHaveLength(original.length);
        expect(result[to]).toBe(original[from]);
        expect([...result].sort()).toEqual([...original].sort());
      }
    }
  });
});

describe('readiness_text and status_parts', () => {
  it('reserves positions for slot waits and keeps the server reason in both layouts', () => {
    const blocked = transfer({ id: 'blocked', state: 'queued', error: 'Disk full' });
    const first = transfer({ id: 'first', state: 'queued', queue_position: 1 });
    const second = transfer({ id: 'second', state: 'queued', queue_position: 2 });
    const queue = sections([second, blocked, first]).downloading;
    expect([...waiting_places(queue)]).toEqual([['first', 1], ['second', 2]]);
    for (const parts of [narrow_parts(blocked, 1), wide_parts(blocked, 1, null)]) {
      expect(parts[0]).toMatchObject({ text: blocked.error });
    }
  });

  it('distinguishes checked files from downloaded bytes', () => {
    const checking = transfer({ state: 'verifying', verification_progress: 0.75, progress: 0 });
    expect(narrow_parts(checking, null)).toContain('75%');
    expect(meta_lines(checking)).toEqual(['75%']);
    expect(sections([checking]).downloading).toEqual([checking]);
  });

  it('keeps progress and the individual rate visible before a playback estimate is available', () => {
    const active = transfer({ download_bps: 3 * 1024 * 1024, readiness: { state: 'waiting', ready_in_seconds: null, bitrate_bps: 250_000 } });
    expect(narrow_parts(active, null)).toEqual(['50%', '3.0 MB/s', { text: '12 peers connected', tone: 'peers' }]);
    expect(narrow_parts({ ...active, download_bps: 0 }, null)).toEqual(['50%', '0 B/s', { text: '12 peers connected', tone: 'peers' }]);
    const stalled = { ...active, download_bps: 0, stalled_since: 100 };
    expect(narrow_parts(stalled, null)).toEqual([{ text: 'Stalled', tone: 'waiting' }, '50%']);
    expect(wide_parts(stalled, null, null)[0]).toEqual(narrow_parts(stalled, null)[0]);
  });

  it('distinguishes peer discovery, live connections and recovery attempts during a stall', () => {
    const stalled = transfer({ stalled_since: 100, peers: null, download_bps: 0 });
    expect(transfer_detail(stalled)).toEqual(['Peer count unavailable']);
    const discovered = transfer({ ...stalled, peers: 0, stall_reason: 'no_connections',
      peer_stats: { seen: 38, connecting: 0, queued: 0, dead: 38 }, configured_trackers: 2 });
    expect(transfer_detail(discovered)).toEqual(['38 peers seen, none connected', '2 trackers configured']);
    const reported = transfer({ ...discovered, tracker_stats: { with_peers: 0, empty: 1, failed: 1, pending: 0 } });
    expect(transfer_detail(reported)).toEqual(['38 peers seen, none connected', 'Trackers: 1 returned no peers, 1 failed']);
    const connected = transfer({ ...discovered, peers: 1, stall_reason: 'no_progress', recovery_attempts: 1 });
    expect(transfer_detail(connected)).toEqual(['1 peer connected, no progress', '2 trackers configured', '1 recovery attempt']);
  });

  it('keeps zero-peer recovery attempts separate from queue eligibility', () => {
    const retry_at = 1_800_000_008;
    const time = new Date('2027-01-15T08:00:08Z').toLocaleTimeString();
    const stalled = transfer({ peers: 0, download_bps: 0, stalled_since: retry_at - 18, stall_reason: 'no_peers_seen', recovery_attempts: 2, retry_at });
    expect(transfer_detail(stalled)).toEqual(['No peers found', '2 recovery attempts', `Retry due at ${time}`]);
    const queued = transfer({ state: 'queued', peers: null, retry_at });
    expect(transfer_detail(queued)).toEqual([`Eligible to retry at ${time}`]);
  });

  it('formats readiness states across wait durations', () => {
    expect(readiness_text({ state: 'ready', ready_in_seconds: 0, bitrate_bps: 1000 })).toBe('Plays smoothly now');
    expect(readiness_text({ state: 'unknown', ready_in_seconds: null, bitrate_bps: null })).toBeNull();
    expect(readiness_text({ state: 'waiting', ready_in_seconds: null, bitrate_bps: null })).toBeNull();
    expect(readiness_text({ state: 'waiting', ready_in_seconds: 45, bitrate_bps: null })).toBe('Ready in under a minute');
    expect(readiness_text({ state: 'waiting', ready_in_seconds: 90_000, bitrate_bps: null })).toBe('Ready in over a day');
  });

  it('produces status parts for queued, error, ready, and downloading transfers', () => {
    expect(narrow_parts(transfer({ state: 'queued', size_bytes: 1024 }), 1)[0]).toBe('Waiting · next in line');
    expect(narrow_parts(transfer({ state: 'error', error: 'Disk full' }), null)).toEqual([{ text: 'Disk full', tone: 'failed' }]);
    expect(wide_parts(transfer({ readiness: { state: 'ready', ready_in_seconds: 0, bitrate_bps: 1 } }), null, '1080p')[0])
      .toEqual({ text: 'Ready to watch', tone: 'ready' });
    expect(meta_lines(transfer({ state: 'queued' }))).toEqual(['Queued']);
    expect(meta_lines(transfer({ state: 'downloading', progress: 0.5, eta_seconds: 120, download_bps: 1_048_576 }))).toHaveLength(2);
  });
});

function phone_download(overrides: Partial<PcDownloadProgress> = {}): PcDownloadProgress {
  return {
    id: 'pc-1',
    media_id: 'media-1',
    title_id: 'tt1111111',
    file_name: 'Movie.mkv',
    state: 'downloading',
    progress: 0.4,
    downloaded_bytes: 400,
    total_bytes: 1000,
    error: null,
    ...overrides,
  };
}

describe('download filtering and sorting', () => {
  it('filters and sorts transfers by status, kind, query, and sort order', () => {
    const movie = transfer({ id: 'm', name: 'Bravo Movie', title_id: 'tt1000001', state: 'completed', size_bytes: 500, added_at: 10 });
    const show = transfer({ id: 's', name: 'Alpha Show', title_id: 'tt2000002:1:1', state: 'downloading', size_bytes: 900, added_at: 20 });
    const all = [movie, show];

    expect(filter_and_sort_transfers(all, { query: '', filter: 'downloaded', sort: 'recent' }).map(item => item.id)).toEqual(['m']);
    expect(filter_and_sort_transfers(all, { query: '', filter: 'downloading', sort: 'recent' }).map(item => item.id)).toEqual(['s']);
    expect(filter_and_sort_transfers(all, { query: '', filter: 'movies', sort: 'recent' }).map(item => item.id)).toEqual(['m']);
    expect(filter_and_sort_transfers(all, { query: '', filter: 'shows', sort: 'recent' }).map(item => item.id)).toEqual(['s']);
    expect(filter_and_sort_transfers(all, { query: 'tt2000002', filter: 'all', sort: 'recent' }).map(item => item.id)).toEqual(['s']);
    expect(filter_and_sort_transfers(all, { query: '', filter: 'all', sort: 'name' }).map(item => item.id)).toEqual(['s', 'm']);
    expect(filter_and_sort_transfers(all, { query: '', filter: 'all', sort: 'size' }).map(item => item.id)).toEqual(['s', 'm']);
    expect(all.map(item => item.id)).toEqual(['m', 's']);
  });

  it('filters and sorts phone downloads without mutating input', () => {
    const movie = phone_download({ id: 'p-m', media_id: 'm1', file_name: 'Zulu.mkv', title_id: 'tt1000001', state: 'completed', total_bytes: 300 });
    const episode = phone_download({ id: 'p-s', media_id: 'm2', file_name: 'Alpha.S01E01.mkv', title_id: 'tt2000002:1:1', state: 'downloading', total_bytes: 800 });
    const all = [movie, episode];

    expect(filter_and_sort_phone_downloads(all, { query: '', filter: 'downloaded', sort: 'recent' }).map(item => item.id)).toEqual(['p-m']);
    expect(filter_and_sort_phone_downloads(all, { query: '', filter: 'downloading', sort: 'recent' }).map(item => item.id)).toEqual(['p-s']);
    expect(filter_and_sort_phone_downloads(all, { query: '', filter: 'movies', sort: 'recent' }).map(item => item.id)).toEqual(['p-m']);
    expect(filter_and_sort_phone_downloads(all, { query: '', filter: 'shows', sort: 'recent' }).map(item => item.id)).toEqual(['p-s']);
    expect(filter_and_sort_phone_downloads(all, { query: 'zulu', filter: 'all', sort: 'recent' }).map(item => item.id)).toEqual(['p-m']);
    expect(filter_and_sort_phone_downloads(all, { query: '', filter: 'all', sort: 'name' }).map(item => item.id)).toEqual(['p-s', 'p-m']);
    expect(filter_and_sort_phone_downloads(all, { query: '', filter: 'all', sort: 'size' }).map(item => item.id)).toEqual(['p-s', 'p-m']);
    expect(all.map(item => item.id)).toEqual(['p-m', 'p-s']);
  });
});
