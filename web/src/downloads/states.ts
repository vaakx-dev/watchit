import type { Transfer } from '../torrents/types';

export function displayed_progress(transfer: Transfer) {
  return transfer.state === 'verifying' ? transfer.verification_progress ?? 0 : transfer.progress;
}

export function waiting_places(queue: readonly Transfer[]) {
  const places = new Map<string, number>();
  for (const transfer of queue) {
    if (transfer.state === 'queued' && !transfer.error) places.set(transfer.id, places.size + 1);
  }
  return places;
}

export function finished(transfer: Transfer) {
  return transfer.state === 'seeding' || transfer.state === 'completed' || (transfer.progress >= 1 && transfer.state !== 'error' && transfer.state !== 'verifying');
}

function queue_order(a: Transfer, b: Transfer) {
  return (a.queue_position ?? Number.MAX_SAFE_INTEGER) - (b.queue_position ?? Number.MAX_SAFE_INTEGER) || a.added_at - b.added_at;
}

export function sections(transfers: readonly Transfer[]) {
  const downloads = transfers.filter(transfer => transfer.kind === 'download');
  return {
    downloading: downloads.filter(transfer => !finished(transfer)).sort(queue_order),
    downloaded: downloads.filter(finished),
    cached: transfers.filter(transfer => transfer.kind === 'stream'),
  };
}
