import type { PcDownloadProgress } from '../sync/api';
import type { Transfer } from '../torrents/types';
import { finished as is_finished } from './states';
import { episode_ids } from './titles';

type DownloadsFilter = 'all' | 'downloading' | 'downloaded' | 'movies' | 'shows';
type DownloadsSort = 'recent' | 'name' | 'size';

interface DownloadsFilterOptions {
  query: string;
  filter: DownloadsFilter;
  sort: DownloadsSort;
}

function is_show_transfer(transfer: Transfer): boolean {
  return episode_ids(transfer).length > 0;
}

function is_ready_phone_download(copy: PcDownloadProgress): boolean {
  return copy.state === 'completed';
}

function is_show_phone_download(copy: PcDownloadProgress): boolean {
  return Boolean(copy.title_id?.includes(':'));
}

function matches_download_filter<T>(
  item: T,
  filter: DownloadsFilter,
  needle: string,
  is_ready: (item: T) => boolean,
  is_show: (item: T) => boolean,
  name: string,
  title_id: string | null,
): boolean {
  if (filter === 'downloading' && is_ready(item)) return false;
  if (filter === 'downloaded' && !is_ready(item)) return false;
  if (filter === 'movies' && is_show(item)) return false;
  if (filter === 'shows' && !is_show(item)) return false;
  if (!needle) return true;
  return name.toLowerCase().includes(needle) || (title_id?.toLowerCase().includes(needle) ?? false);
}

function filter_and_sort_transfers(
  transfers: readonly Transfer[],
  options: DownloadsFilterOptions,
): Transfer[] {
  const needle = options.query.trim().toLowerCase();
  const filtered = transfers.filter(transfer => matches_download_filter(
    transfer,
    options.filter,
    needle,
    is_finished,
    is_show_transfer,
    transfer.name,
    transfer.title_id,
  ));

  return filtered.sort((a, b) => {
    if (options.sort === 'name') return a.name.localeCompare(b.name);
    if (options.sort === 'size') return b.size_bytes - a.size_bytes;
    return b.added_at - a.added_at;
  });
}

function filter_and_sort_phone_downloads(
  downloads: readonly PcDownloadProgress[],
  options: DownloadsFilterOptions,
): PcDownloadProgress[] {
  const needle = options.query.trim().toLowerCase();
  const filtered = downloads.filter(copy => matches_download_filter(
    copy,
    options.filter,
    needle,
    is_ready_phone_download,
    is_show_phone_download,
    copy.file_name,
    copy.title_id,
  ));

  if (options.sort === 'name') return filtered.sort((left, right) => left.file_name.localeCompare(right.file_name));
  if (options.sort === 'size') return filtered.sort((left, right) => right.total_bytes - left.total_bytes);
  return filtered;
}

export {
  filter_and_sort_phone_downloads,
  filter_and_sort_transfers,
  type DownloadsFilter,
  type DownloadsFilterOptions,
  type DownloadsSort,
};
