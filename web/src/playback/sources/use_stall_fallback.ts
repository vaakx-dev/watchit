import { useEffect, useRef } from 'react';
import { HttpError } from '../../catalog/client';
import type { Transfer } from '../../torrents/types';

export const STALL_SECONDS = 15;
export const ERROR_FALLBACK_DELAY_MS = 2000;
export const MIN_STREAM_BPS = 64 * 1024;

const TRANSIENT_ERROR_PATTERN = /\b(429|500|502|503|504)\b|network|offline|failed to fetch|timed out|aborted|service unavailable|bad gateway|too many requests/i;

export function is_transient_server_error(cause: unknown): boolean {
  if (typeof navigator !== 'undefined' && navigator.onLine === false) return true;
  if (cause instanceof HttpError) return cause.status === 429 || cause.status >= 500;
  if (cause instanceof DOMException && cause.name === 'AbortError') return true;
  if (cause instanceof TypeError) return true;
  if (typeof cause === 'string') return TRANSIENT_ERROR_PATTERN.test(cause);
  if (cause instanceof Error) return TRANSIENT_ERROR_PATTERN.test(cause.message);
  return false;
}

export function is_stalled(transfer: Transfer | null): boolean {
  if (!transfer) return true;
  if (transfer.state === 'completed' || transfer.state === 'seeding' || transfer.readiness.state === 'ready') return false;
  if (transfer.state === 'error' || transfer.state === 'metadata' || transfer.state === 'paused') return true;
  if (transfer.peers === 0 && transfer.downloaded_bytes === 0) return true;
  return transfer.download_bps < MIN_STREAM_BPS;
}

export function stall_delay_ms(transfer: Transfer | null): number | null {
  if (!is_stalled(transfer)) return null;
  if (transfer?.state === 'error') {
    if (transfer.error && is_transient_server_error(transfer.error)) return null;
    return ERROR_FALLBACK_DELAY_MS;
  }
  return STALL_SECONDS * 1000;
}

export function error_fallback_delay_ms(error: string | null, transient = false): number | null {
  if (error === null) return null;
  if (transient || is_transient_server_error(error)) return null;
  return ERROR_FALLBACK_DELAY_MS;
}

export function use_stall_fallback(
  source: string | null,
  transfer: Transfer | null,
  on_stall: () => void,
  error: string | null,
  error_transient = false,
) {
  const callback = useRef(on_stall);
  callback.current = on_stall;
  const delay_ms = error !== null ? error_fallback_delay_ms(error, error_transient) : stall_delay_ms(transfer);

  useEffect(() => {
    if (source === null || delay_ms === null) return;
    const timer = window.setTimeout(() => callback.current(), delay_ms);
    return () => window.clearTimeout(timer);
  }, [source, delay_ms]);
}
