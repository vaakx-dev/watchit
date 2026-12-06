import { useEffect, useState } from 'react';
import type { LibraryItem } from '../../library/types';
import { use_binge_preferences } from '../../playback/binge/preferences';
import { read_prebuffer, start_prebuffer, type PrebufferStatus } from '../../playback/binge/preload_api';
import { transfers_for, use_transfers } from '../../torrents/transfer_store';

export const PREWARM_DELAY_MS = 2000;
const PREWARM_POLL_MS = 2500;

const requested_targets = new Set<string>();

export interface PrewarmCheck {
  enabled: boolean;
  target_id: string | null;
  already_downloaded: boolean;
  already_requested: boolean;
}

export function top_prewarm_target(items: readonly LibraryItem[]): string | null {
  const top = items[0];
  if (!top) return null;
  if (top.progress?.next) return top.progress.next.id;
  if (top.title.kind === 'movie') return top.title.id;
  return null;
}

export function should_prewarm(input: PrewarmCheck): boolean {
  return input.enabled && input.target_id !== null && !input.already_downloaded && !input.already_requested;
}

export function reset_prewarm_history() {
  requested_targets.clear();
}

export function use_home_prewarm(items: readonly LibraryItem[]): string | null {
  const { pre_download_next } = use_binge_preferences();
  const { transfers } = use_transfers();
  const target_id = top_prewarm_target(items);
  const existing = target_id ? (transfers_for(transfers, target_id)[0] ?? null) : null;
  const already_downloaded = Boolean(
    existing && (existing.state === 'completed' || existing.state === 'seeding' || existing.progress >= 1 || existing.readiness.state === 'ready'),
  );
  const [status, set_status] = useState<PrebufferStatus | null>(null);

  useEffect(() => {
    if (!target_id) return;
    if (!should_prewarm({
      enabled: pre_download_next,
      target_id,
      already_downloaded,
      already_requested: requested_targets.has(target_id),
    })) return;

    let active = true;
    const timer = window.setTimeout(() => {
      if (!active || requested_targets.has(target_id)) return;
      requested_targets.add(target_id);
      void start_prebuffer(target_id)
        .then(next => { if (active) set_status(next); })
        .catch(() => undefined);
    }, PREWARM_DELAY_MS);

    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [pre_download_next, target_id, already_downloaded]);

  const active_status = status?.title_id === target_id ? status : null;
  const polling = Boolean(
    target_id && active_status && !active_status.ready_for_instant_play
    && (active_status.state === 'searching' || active_status.state === 'buffering'),
  );

  useEffect(() => {
    if (!target_id || !polling) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      void read_prebuffer(target_id, controller.signal)
        .then(next => { if (!controller.signal.aborted) set_status(next); })
        .catch(() => undefined);
    }, PREWARM_POLL_MS);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [target_id, polling, active_status]);

  if (!target_id) return null;
  if (already_downloaded || active_status?.ready_for_instant_play || active_status?.state === 'ready') return target_id;
  return null;
}
