import { useEffect, useRef } from 'react';
import { update_transfer } from '../torrents/api';
import { use_transfers } from '../torrents/transfer_store';
import type { Transfer } from '../torrents/types';
import { listen_background_pause_toggle, set_background_activity } from './android_player';
import { IS_ANDROID_TAURI } from './platform';

const ACTIVE_STATES = new Set(['downloading', 'metadata', 'checking']);

function format_speed(bps: number): string {
  if (bps < 1024) return `${Math.round(bps)} B/s`;
  const kbps = bps / 1024;
  if (kbps < 1024) return `${kbps.toFixed(0)} KB/s`;
  return `${(kbps / 1024).toFixed(1)} MB/s`;
}

function format_eta(seconds: number): string {
  if (seconds < 60) return `${Math.ceil(seconds)}s left`;
  const minutes = Math.ceil(seconds / 60);
  if (minutes < 60) return `${minutes}m left`;
  const hours = Math.floor(minutes / 60);
  const rem = minutes % 60;
  return rem > 0 ? `${hours}h ${rem}m left` : `${hours}h left`;
}

function aggregate_progress(transfers: readonly Transfer[]): number {
  let total_size = 0;
  let total_done = 0;
  for (const transfer of transfers) {
    if (transfer.size_bytes > 0) {
      total_size += transfer.size_bytes;
      total_done += Math.min(transfer.downloaded_bytes, transfer.size_bytes);
    }
  }
  if (total_size > 0) {
    return Math.min(100, Math.max(0, Math.round((total_done / total_size) * 100)));
  }
  const sum = transfers.reduce((acc, transfer) => acc + transfer.progress, 0);
  return Math.min(100, Math.max(0, Math.round((sum / transfers.length) * 100)));
}

function format_notification_subtitle(transfers: readonly Transfer[], progress: number): string {
  const total_bps = transfers.reduce((acc, transfer) => acc + Math.max(0, transfer.download_bps), 0);
  const etas = transfers
    .map(transfer => transfer.eta_seconds)
    .filter((eta): eta is number => eta !== null && Number.isFinite(eta) && eta > 0);
  const max_eta = etas.length > 0 ? Math.max(...etas) : null;
  const parts: string[] = [`${progress}%`];
  if (total_bps > 0) parts.push(format_speed(total_bps));
  if (max_eta !== null) parts.push(format_eta(max_eta));
  const metrics = parts.join(' • ');
  if (transfers.length === 1 && transfers[0]?.name) {
    return `${transfers[0].name} • ${metrics}`;
  }
  return `${transfers.length} active • ${metrics}`;
}

function use_android_background_downloads(watching: boolean) {
  const { transfers } = use_transfers();
  const was_active = useRef(false);
  const transfers_ref = useRef(transfers);
  transfers_ref.current = transfers;

  const active = transfers.filter(transfer => ACTIVE_STATES.has(transfer.state));
  const paused = transfers.filter(transfer => transfer.state === 'paused');
  const count = active.length;
  const progress = count > 0 ? aggregate_progress(active) : 0;
  const subtitle = count > 0 ? format_notification_subtitle(active, progress) : '';

  useEffect(() => {
    if (!IS_ANDROID_TAURI) return;
    return listen_background_pause_toggle(() => {
      const current = transfers_ref.current;
      const running = current.filter(transfer => ACTIVE_STATES.has(transfer.state));
      if (running.length > 0) {
        for (const transfer of running) {
          void update_transfer(transfer.id, { paused: true }).catch(() => undefined);
        }
        return;
      }
      const stopped = current.filter(transfer => transfer.state === 'paused');
      for (const transfer of stopped) {
        void update_transfer(transfer.id, { paused: false }).catch(() => undefined);
      }
    });
  }, []);

  useEffect(() => {
    if (!IS_ANDROID_TAURI || watching) return;
    if (count > 0) {
      was_active.current = true;
      void set_background_activity({
        active: true,
        title: 'Watchit Downloads',
        subtitle,
        progress,
        paused: false,
      }).catch(() => undefined);
      return;
    }
    if (was_active.current && paused.length > 0) {
      void set_background_activity({
        active: true,
        title: 'Watchit Downloads',
        subtitle: paused.length === 1 ? `${paused[0]?.name ?? 'Download'} • Paused` : `${paused.length} downloads paused`,
        progress: aggregate_progress(paused),
        paused: true,
      }).catch(() => undefined);
      return;
    }
    if (was_active.current) {
      was_active.current = false;
      void set_background_activity({ active: false }).catch(() => undefined);
    }
  }, [count, paused, progress, subtitle, watching]);
}

export { use_android_background_downloads };
