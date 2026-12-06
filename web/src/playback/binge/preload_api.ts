import { request, send } from '../../catalog/client';
import type { QualityProfile } from '../../settings/quality/api';

export const PREBUFFER_URL = '/api/transfers/prebuffer';

export type PrebufferState = 'idle' | 'searching' | 'buffering' | 'ready' | 'failed';

export interface PrebufferSource {
  info_hash: string;
  file_index: number | null;
  quality_label: string;
  size_bytes: number | null;
  same_season_pack: boolean;
  name: string;
}

export interface PrebufferStatus {
  title_id: string;
  state: PrebufferState;
  progress: number;
  buffered_bytes: number;
  total_bytes: number;
  ready_for_instant_play: boolean;
  source: PrebufferSource | null;
  error: string | null;
}

export function prebuffer_url(title_id: string) {
  return `${PREBUFFER_URL}/${encodeURIComponent(title_id)}`;
}

export function start_prebuffer(title_id: string, profile?: QualityProfile): Promise<PrebufferStatus> {
  const body = profile ? { title_id, profile } : { title_id };
  return send<PrebufferStatus>(PREBUFFER_URL, 'POST', body);
}

export function read_prebuffer(title_id: string, signal?: AbortSignal): Promise<PrebufferStatus> {
  return request<PrebufferStatus>(prebuffer_url(title_id), { signal });
}

export function cancel_prebuffer(title_id: string) {
  return send<unknown>(prebuffer_url(title_id), 'DELETE').catch(() => undefined);
}
