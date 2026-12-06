import type { Transfer } from '../../torrents/types';
import type { PrebufferState, PrebufferStatus } from './preload_api';

export type PreloadState = PrebufferState;

export interface PreloadStatus {
  state: PreloadState;
  progress: number;
  ready_for_instant_play: boolean;
}

export interface PreloadTriggerInput {
  enabled: boolean;
  next_id: string | null;
  time: number;
  duration: number | null;
  ready: boolean;
  paused: boolean;
}

export interface PreloadStatusInput {
  prebuffer: PrebufferStatus | null;
  transfer: Pick<Transfer, 'id' | 'progress' | 'state' | 'readiness'> | null;
  failed: boolean;
}

export const PRELOAD_FRACTION = 0.5;
export const PRELOAD_REMAINING_SECONDS = 480;

function clamp_progress(value: number): number {
  return Math.max(0, Math.min(1, Number.isFinite(value) ? value : 0));
}

export function should_trigger_preload(input: PreloadTriggerInput): boolean {
  if (!input.enabled || !input.next_id || !input.ready || input.paused) return false;
  if (input.duration === null || input.duration <= 0) return false;
  const fraction = input.time / input.duration;
  const remaining = input.duration - input.time;
  return fraction >= PRELOAD_FRACTION || remaining <= PRELOAD_REMAINING_SECONDS;
}

export function derive_preload_status(input: PreloadStatusInput): PreloadStatus {
  const { prebuffer, transfer, failed } = input;
  if (prebuffer) {
    if (prebuffer.ready_for_instant_play || prebuffer.state === 'ready') {
      return { state: 'ready', progress: 1, ready_for_instant_play: true };
    }
    if (prebuffer.state === 'searching') {
      return { state: 'searching', progress: 0, ready_for_instant_play: false };
    }
    if (prebuffer.state === 'buffering') {
      return { state: 'buffering', progress: clamp_progress(prebuffer.progress), ready_for_instant_play: false };
    }
    if (prebuffer.state === 'failed') {
      return { state: 'failed', progress: 0, ready_for_instant_play: false };
    }
  }
  if (transfer) {
    if (transfer.state === 'error') return { state: 'failed', progress: 0, ready_for_instant_play: false };
    if (transfer.state === 'completed' || transfer.state === 'seeding' || transfer.progress >= 1 || transfer.readiness.state === 'ready') {
      return { state: 'ready', progress: 1, ready_for_instant_play: true };
    }
    return { state: 'buffering', progress: clamp_progress(transfer.progress), ready_for_instant_play: false };
  }
  if (failed) return { state: 'failed', progress: 0, ready_for_instant_play: false };
  return { state: 'idle', progress: 0, ready_for_instant_play: false };
}

export function preload_badge_text(status: PreloadStatus): string | null {
  if (status.ready_for_instant_play || status.state === 'ready') return 'Ready for instant play';
  if (status.state === 'searching') return 'Finding next episode...';
  if (status.state === 'buffering') return `Preloading ${Math.round(status.progress * 100)}%`;
  return null;
}
