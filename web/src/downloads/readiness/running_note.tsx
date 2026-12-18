import { use_transfer_selector } from '../../torrents/transfer_store';
import { ReadinessNote } from './readiness_note';

export function RunningNote({ info_hash }: { info_hash: string }) {
  const transfer = use_transfer_selector(state => state.transfers.find(item => item.info_hash === info_hash) ?? null);
  return transfer ? <ReadinessNote transfer={transfer} /> : null;
}
