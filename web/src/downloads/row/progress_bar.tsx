import type { CSSProperties } from 'react';
import type { Transfer } from '../../torrents/types';
import { displayed_progress } from '../states';

export function ProgressBar({ transfer }: { transfer: Transfer }) {
  return <div className="download-progress" data-state={transfer.state} role="progressbar" aria-label={`${transfer.name} progress`}
    aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.floor(displayed_progress(transfer) * 100)}>
    <span style={{ '--progress': `${displayed_progress(transfer) * 100}%` } as CSSProperties} />
  </div>;
}
