import { duration_text } from '../../catalog/format';
import { bytes, percent, speed } from '../../torrents/format';
import type { Transfer } from '../../torrents/types';
import { open_blocked_budget_dialog } from '../budget/budget_dialog_store';
import { displayed_progress } from '../states';
import { readiness_text } from '../readiness/readiness_text';
import { present, type Part, type PartAction } from '../row/status_text';

function running(transfer: Transfer) {
  return transfer.state === 'downloading';
}

function time_left(transfer: Transfer) {
  return running(transfer) && transfer.eta_seconds !== null ? `${duration_text(transfer.eta_seconds)} left` : null;
}

function peers(count: number) {
  return count === 1 ? '1 peer' : `${count} peers`;
}

function connections({ peers: count, peer_stats, stall_reason }: Transfer) {
  if (count === null) return 'Peer count unavailable';
  switch (stall_reason) {
    case 'no_peers_seen': return 'No peers found';
    case 'no_connections': return peer_stats ? `${peers(peer_stats.seen)} seen, none connected` : 'No peers connected';
    case 'connecting': return peer_stats ? `Connecting to ${peers(peer_stats.connecting)}` : 'Connecting to peers';
    case 'no_progress': return `${peers(count)} connected, no progress`;
    default: return `${peers(count)} connected`;
  }
}

function active_peers(transfer: Transfer): Part | null {
  if (!running(transfer) || transfer.stalled_since !== undefined) return null;
  return { text: connections(transfer), tone: 'peers' };
}

function trackers({ tracker_stats, configured_trackers }: Transfer) {
  if (!tracker_stats) {
    if (configured_trackers === undefined) return null;
    return configured_trackers === 1 ? '1 tracker configured' : `${configured_trackers} trackers configured`;
  }
  const { with_peers, empty, failed, pending } = tracker_stats;
  const results = present([
    with_peers > 0 && `${with_peers} returned peers`,
    empty > 0 && `${empty} returned no peers`,
    failed > 0 && `${failed} failed`,
    pending > 0 && `${pending} pending`,
  ]);
  return results.length ? `Trackers: ${results.join(', ')}` : 'No active trackers';
}

export function transfer_detail(transfer: Transfer) {
  const { recovery_attempts, retry_at } = transfer;
  const stalled = running(transfer) && transfer.stalled_since !== undefined;
  const retry_label = transfer.state === 'queued' ? 'Eligible to retry at' : 'Retry due at';
  return present([
    stalled && connections(transfer),
    stalled && trackers(transfer),
    !!recovery_attempts && (recovery_attempts === 1 ? '1 recovery attempt' : `${recovery_attempts} recovery attempts`),
    retry_at !== undefined && `${retry_label} ${new Date(retry_at * 1000).toLocaleTimeString()}`,
  ]);
}

function waiting_action(transfer: Transfer, label?: string): PartAction | undefined {
  if (transfer.storage_block === 'disk_budget') {
    return {
      label: 'Raise budget',
      on_click: () => {
        void open_blocked_budget_dialog({ label: label ?? transfer.name, transfer_ids: [transfer.id] });
      },
    };
  }
  if (transfer.storage_block === 'disk_space') {
    return { label: 'Manage storage', href: '#/settings/downloads' };
  }
  return undefined;
}

function lead(transfer: Transfer, place: number | null, label?: string): Part | null {
  if (transfer.state === 'error') return { text: transfer.error ?? 'This download failed.', tone: 'failed' };
  if (transfer.state === 'verifying') return 'Checking files';
  if (transfer.state === 'metadata') return 'Fetching details';
  if (transfer.state === 'queued' && transfer.error) return { text: transfer.error, tone: 'waiting', action: waiting_action(transfer, label) };
  if (transfer.state === 'paused') return 'Paused';
  if (transfer.state === 'queued') return place === 1 ? 'Waiting · next in line' : 'Waiting';
  if (transfer.state === 'moving') return 'Moving';
  if (transfer.stalled_since !== undefined) return { text: 'Stalled', tone: 'waiting' };
  if (transfer.readiness.state === 'ready') return { text: 'Ready to watch', tone: 'ready' };
  if (running(transfer) && !transfer.download_bps) return 'Waiting for data';
  return readiness_text(transfer.readiness);
}

export function narrow_parts(transfer: Transfer, place: number | null, label?: string) {
  const first = lead(transfer, place, label);
  if (transfer.state === 'queued') return present([first, bytes(transfer.size_bytes)]);
  if (transfer.state === 'metadata' || transfer.state === 'error') return present([first]);
  const progress = percent(displayed_progress(transfer));
  if (!running(transfer) || transfer.stalled_since !== undefined) return present([first, progress]);
  return present([progress, speed(transfer.download_bps), active_peers(transfer)]);
}

export function wide_parts(transfer: Transfer, place: number | null, quality: string | null, label?: string) {
  const size = transfer.size_bytes ? bytes(transfer.size_bytes) : null;
  const amount = size && running(transfer) ? `${bytes(transfer.downloaded_bytes)} of ${size}` : size;
  return present([lead(transfer, place, label) ?? 'Downloading', quality, amount, active_peers(transfer)]);
}

export function meta_lines(transfer: Transfer) {
  if (transfer.state === 'queued') return ['Queued'];
  if (transfer.state === 'metadata' || transfer.state === 'error') return [];
  const progress = present([percent(displayed_progress(transfer)), time_left(transfer)]).join(' · ');
  return running(transfer) ? [progress, speed(transfer.download_bps)] : [progress];
}
