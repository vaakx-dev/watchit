import type { Transfer } from '../torrents/types';
import { episode_ids } from './titles';

type DownloadsFilter = 'all' | 'downloading' | 'downloaded' | 'movies' | 'shows';
type DownloadsSort = 'recent' | 'name' | 'size';

function is_finished(transfer: Transfer): boolean {
  return transfer.state === 'seeding' || transfer.state === 'completed' || (transfer.progress >= 1 && transfer.state !== 'error');
}

function is_show_transfer(transfer: Transfer): boolean {
  return episode_ids(transfer).length > 0;
}

function filter_and_sort_transfers(
  transfers: readonly Transfer[],
  options: { query: string; filter: DownloadsFilter; sort: DownloadsSort },
): Transfer[] {
  const needle = options.query.trim().toLowerCase();
  const filtered = transfers.filter(transfer => {
    if (options.filter === 'downloading' && is_finished(transfer)) return false;
    if (options.filter === 'downloaded' && !is_finished(transfer)) return false;
    if (options.filter === 'movies' && is_show_transfer(transfer)) return false;
    if (options.filter === 'shows' && !is_show_transfer(transfer)) return false;
    if (!needle) return true;
    return transfer.name.toLowerCase().includes(needle) || transfer.title_id.toLowerCase().includes(needle);
  });

  return [...filtered].sort((a, b) => {
    if (options.sort === 'name') return a.name.localeCompare(b.name);
    if (options.sort === 'size') return b.size_bytes - a.size_bytes;
    return b.added_at - a.added_at;
  });
}

export {
  filter_and_sort_transfers,
  type DownloadsFilter,
  type DownloadsSort,
};
