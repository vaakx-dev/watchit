import { useEffect, useRef } from 'react';
import type { Transfer } from '../../torrents/types';

export const STALL_SECONDS = 15;
export const MIN_STREAM_BPS = 64 * 1024;

export function is_stalled(transfer: Transfer | null): boolean {
  if (!transfer) return true;
  if (transfer.state === 'completed' || transfer.state === 'seeding' || transfer.readiness.state === 'ready') return false;
  if (transfer.state === 'error' || transfer.state === 'metadata' || transfer.state === 'paused') return true;
  if (transfer.peers === 0 && transfer.downloaded_bytes === 0) return true;
  return transfer.download_bps < MIN_STREAM_BPS;
}

export function stall_delay_ms(transfer: Transfer | null): number | null {
  if (!is_stalled(transfer)) return null;
  if (transfer?.state === 'error') return 0;
  return STALL_SECONDS * 1000;
}

export function use_stall_fallback(source: string | null, transfer: Transfer | null, on_stall: () => void, error: string | null) {
  const callback = useRef(on_stall);
  callback.current = on_stall;
  const delay_ms = error ? 0 : stall_delay_ms(transfer);

  useEffect(() => {
    if (source === null || delay_ms === null) return;
    const timer = window.setTimeout(() => callback.current(), delay_ms);
    return () => window.clearTimeout(timer);
  }, [source, delay_ms]);
}
