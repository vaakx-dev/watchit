import { useState } from 'react';
import { Pin } from 'lucide-react';
import { set_transfer_pin } from '../../torrents/api';
import { upsert_transfer } from '../../torrents/transfer_store';
import type { Transfer } from '../../torrents/types';

export function PinButton({ transfer }: { transfer: Transfer }) {
  const [busy, set_busy] = useState(false);
  const pinned = transfer.pinned;
  const label = pinned ? 'Pinned (keep forever). Click to unpin' : 'Pin to keep forever';

  async function toggle() {
    set_busy(true);
    try {
      const next = await set_transfer_pin(transfer.info_hash, !pinned);
      upsert_transfer({ ...transfer, pinned: next.pinned });
    } finally {
      set_busy(false);
    }
  }

  return <button type="button" className="icon-button small ghost download-pin" aria-pressed={pinned}
    aria-label={label} title={pinned ? 'Pinned (keep forever)' : 'Keep forever'} disabled={busy}
    onClick={() => void toggle()}>
    <Pin fill={pinned ? 'currentColor' : 'none'} />
  </button>;
}
