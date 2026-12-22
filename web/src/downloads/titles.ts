import { use_resource } from '../catalog/api';
import { episode_code } from '../catalog/episodes';
import { parse_episode_id, series_id_of } from '../catalog/identity';
import type { TitleResult } from '../catalog/types';
import { local_files_url } from '../torrents/api';
import type { LocalFile, Transfer } from '../torrents/types';

export function series_id(title_id: string) {
  return series_id_of(title_id);
}

export function episode_ids(transfer: Transfer) {
  const ids = transfer.files.map(file => file.title_id ?? '').filter(id => id.includes(':'));
  if (ids.length) return [...new Set(ids)];
  return transfer.title_id.includes(':') ? [transfer.title_id] : [];
}

export function episode_number(id: string) {
  const parsed = parse_episode_id(id);
  return parsed ? { season: parsed.season, episode: parsed.episode } : { season: Number.NaN, episode: Number.NaN };
}

function episode_label(transfer: Transfer) {
  const ids = episode_ids(transfer);
  const [only] = ids;
  if (!only) return null;
  const seasons = new Set(ids.map(id => episode_number(id).season));
  const [season] = seasons;
  if (ids.length === 1) return episode_code(episode_number(only));
  return seasons.size === 1 ? `S${season} · ${ids.length} episodes` : `${ids.length} episodes`;
}

export function use_title_details(id: string) {
  const { resource } = use_resource<TitleResult>(`/api/titles/${encodeURIComponent(id)}`);
  return resource.status === 'ready' ? resource.data.title : null;
}

export function use_transfer_title(transfer: Transfer) {
  const id = series_id(transfer.title_id);
  const title = use_title_details(id);
  return { id, title, name: title?.title ?? transfer.name, episode: episode_label(transfer) };
}

export function use_quality(transfer: Transfer) {
  const { resource } = use_resource<{ files: LocalFile[] }>(local_files_url(transfer.title_id));
  const file = resource.status === 'ready' ? resource.data.files.find(item => item.info_hash === transfer.info_hash) : undefined;
  if (!file?.resolution) return null;
  return file.hdr.length ? `${file.resolution} HDR` : file.resolution;
}
