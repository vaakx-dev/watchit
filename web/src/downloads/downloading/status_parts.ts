import { duration_text } from '../../catalog/format';
import { bytes, percent, speed } from '../../torrents/format';
import type { Transfer } from '../../torrents/types';
import { displayed_progress } from '../states';
import { readiness_text } from '../readiness/readiness_text';
import { present, type Part } from '../row/status_text';

function running(transfer: Transfer) {
  return transfer.state === 'downloading';
}

function time_left(transfer: Transfer) {
  return running(transfer) && transfer.eta_seconds !== null ? `${duration_text(transfer.eta_seconds)} left` : null;
}

function lead(transfer: Transfer, place: number | null): Part | null {
  if (transfer.state === 'error') return { text: transfer.error ?? 'This download failed.', tone: 'failed' };
  if (transfer.state === 'verifying') return 'Checking files';
  if (transfer.state === 'metadata') return 'Fetching details';
  if (transfer.state === 'queued' && transfer.error) return { text: transfer.error, tone: 'waiting' };
  if (transfer.state === 'paused') return 'Paused';
  if (transfer.state === 'queued') return place === 1 ? 'Waiting · next in line' : 'Waiting';
  if (transfer.state === 'moving') return 'Moving';
  if (transfer.stalled_since !== undefined) return { text: 'Stalled', tone: 'waiting' };
  if (transfer.readiness.state === 'ready') return { text: 'Ready to watch', tone: 'ready' };
  if (running(transfer) && !transfer.download_bps) {
    if (!transfer.peers) return 'Finding peers';
    return transfer.peers === 1 ? '1 peer connected' : `${transfer.peers} peers connected`;
  }
  return readiness_text(transfer.readiness);
}

export function narrow_parts(transfer: Transfer, place: number | null) {
  const first = lead(transfer, place);
  if (transfer.state === 'queued') return present([first, bytes(transfer.size_bytes)]);
  if (transfer.state === 'metadata' || transfer.state === 'error') return present([first]);
  const progress = percent(displayed_progress(transfer));
  if (!running(transfer) || transfer.stalled_since !== undefined) return present([first, progress]);
  return [progress, speed(transfer.download_bps)];
}

export function wide_parts(transfer: Transfer, place: number | null, quality: string | null) {
  const size = transfer.size_bytes ? bytes(transfer.size_bytes) : null;
  const amount = size && running(transfer) ? `${bytes(transfer.downloaded_bytes)} of ${size}` : size;
  return present([lead(transfer, place) ?? 'Downloading', quality, amount]);
}

export function meta_lines(transfer: Transfer) {
  if (transfer.state === 'queued') return ['Queued'];
  if (transfer.state === 'metadata' || transfer.state === 'error') return [];
  const progress = present([percent(displayed_progress(transfer)), time_left(transfer)]).join(' · ');
  return running(transfer) ? [progress, speed(transfer.download_bps)] : [progress];
}
