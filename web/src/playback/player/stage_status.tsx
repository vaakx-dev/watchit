import { percent, speed } from '../../torrents/format';
import type { Transfer } from '../../torrents/types';
import { ReadinessNote } from '../../downloads/readiness/readiness_note';

function TransferLine({ transfer }: { transfer: Transfer }) {
  if (transfer.state === 'metadata') return <p className="meta">Fetching torrent details · {transfer.peers} {transfer.peers === 1 ? 'peer' : 'peers'}</p>;
  if (transfer.state === 'completed' || transfer.state === 'seeding') return null;
  return <p className="meta">
    <span>{transfer.peers} {transfer.peers === 1 ? 'peer' : 'peers'}</span>
    <span>{speed(transfer.download_bps)}</span>
    <span>{percent(transfer.progress)}</span>
  </p>;
}

type Props = { message: string | null; error: string | null; transfer: Transfer | null; switched: string | null; starting: boolean; on_sources: () => void; on_retry?: () => void };

export function StageStatus({ message, error, transfer, switched, starting, on_sources, on_retry }: Props) {
  if (error) return <div className="stage-status" role="alert">
    <p>{error}</p>
    <div className="stage-status-actions">
      {on_retry && <button type="button" className="button primary small" onClick={on_retry}>Retry</button>}
      <button type="button" className="button secondary small" onClick={on_sources}>Switch source</button>
    </div>
  </div>;
  if (!message) return null;
  return <div className="stage-status" role="status">
    <span className="spinner" aria-hidden="true" />
    <p>{message}</p>
    {switched && <p className="meta">{switched}</p>}
    {transfer && <TransferLine transfer={transfer} />}
    {transfer && <ReadinessNote transfer={transfer} />}
    {starting && <button type="button" className="button ghost small" onClick={on_sources}>Choose another source</button>}
  </div>;
}
