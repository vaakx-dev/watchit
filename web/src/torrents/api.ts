import { request, send } from '../catalog/client';
import type { NewTransfer } from '../generated/torrents/NewTransfer';
import type {
  BudgetCheck,
  BudgetCheckRequest,
  FollowedShow,
  FollowedShows,
  FollowPatch,
  PinStatus,
  SeasonDownload,
  StorageCleanResult,
  StorageSummary,
  TorrentSettings,
  Transfer,
  TransferList,
  TransferPatch,
} from './types';

const id_path = (id: string) => encodeURIComponent(id);

export function search_url(title_id: string, { season, unfiltered = false }: { season?: number; unfiltered?: boolean } = {}) {
  const query = new URLSearchParams({ title: title_id });
  if (season !== undefined) query.set('season', String(season));
  if (unfiltered) query.set('unfiltered', 'true');
  return `/api/torrents/search?${query}`;
}

export const local_files_url = (title_id: string) => `/api/titles/${id_path(title_id)}/files`;

export function list_transfers(signal?: AbortSignal) {
  return request<TransferList>('/api/transfers', { signal });
}

export function add_transfer(request: NewTransfer) {
  return send<Transfer>('/api/transfers', 'POST', request);
}

export function hold_stream(info_hash: string, stream_lease: string) {
  return send<void>(`/api/transfers/${id_path(info_hash)}/lease`, 'PUT', { stream_lease }, { signal: AbortSignal.timeout(15_000) });
}

export function release_stream(info_hash: string, stream_lease: string) {
  const query = new URLSearchParams({ stream_lease });
  return send<void>(`/api/transfers/${id_path(info_hash)}?${query}`, 'DELETE', undefined, { keepalive: true });
}

export function add_season(series_id: string, season: number, choice: Omit<SeasonDownload, 'series_id' | 'season'>) {
  return send<Transfer[]>('/api/transfers/season', 'POST', { series_id, season, ...choice });
}

export function update_transfer(id: string, patch: TransferPatch) {
  return send<unknown>(`/api/transfers/${id_path(id)}`, 'PATCH', patch);
}

export function delete_transfer(id: string, delete_files: boolean, options?: { keepalive?: boolean }) {
  return send<unknown>(`/api/transfers/${id_path(id)}?delete_files=${delete_files}`, 'DELETE', undefined, options);
}

export function read_settings(signal?: AbortSignal) {
  return request<TorrentSettings>('/api/torrents/settings', { signal });
}

export function save_settings(settings: Partial<TorrentSettings>) {
  return send<TorrentSettings>('/api/torrents/settings', 'PATCH', settings);
}

export function list_followed(signal?: AbortSignal) {
  return request<FollowedShows>('/api/torrents/followed', { signal });
}

export function follow_show(series_id: string, patch: FollowPatch) {
  return send<FollowedShow>(`/api/torrents/followed/${id_path(series_id)}`, 'PUT', patch);
}

export function unfollow_show(series_id: string) {
  return send<unknown>(`/api/torrents/followed/${id_path(series_id)}`, 'DELETE');
}

export function read_storage(signal?: AbortSignal) {
  return request<StorageSummary>('/api/torrents/storage', { signal });
}

export function clean_storage() {
  return send<StorageCleanResult>('/api/torrents/storage/clean', 'POST', {});
}

export function check_storage_budget(body: BudgetCheckRequest) {
  return send<BudgetCheck>('/api/torrents/storage/check', 'POST', body);
}

export function set_transfer_pin(info_hash: string, pinned: boolean) {
  return send<PinStatus>(`/api/torrents/transfers/${id_path(info_hash)}/pin`, pinned ? 'PUT' : 'DELETE');
}
