import { read, request, send } from '../catalog/client';
import { normalize_server_url } from '../platform/platform';

export interface PairingInfo {
  code: string;
  qr_payload: string;
  device_name: string | null;
  lan_url: string | null;
  lan_urls: string[];
  tailscale_url: string | null;
  expires_at: string | null;
}

export interface PairedDevice {
  id: string;
  name: string;
  platform: string | null;
  paired_at: string | null;
  last_seen_at: string | null;
}

export type SyncConnection = 'lan' | 'tailscale' | 'offline';

export interface SyncStatus {
  paired: boolean;
  connection: SyncConnection;
  pc_name: string | null;
  lan_url: string | null;
  tailscale_url: string | null;
  active_url: string | null;
  last_synced_at: string | null;
  prefer_pc_on_lan: boolean;
  syncing: boolean;
  error: string | null;
}

export interface PairRequest {
  pairing_code: string;
  lan_urls?: string[];
  tailscale_url?: string;
}

export type PairInputResult =
  | { ok: true; payload: PairRequest }
  | { ok: false; error: string };

export interface PcMediaItem {
  id: string;
  title_id: string;
  name: string;
  resolution: string | null;
  size_bytes: number | null;
  ready: boolean;
  offline?: boolean;
  stream_url?: string;
}

export interface PcDownloadProgress {
  id: string;
  media_id: string;
  title_id: string | null;
  file_name: string;
  stream_url?: string;
  state: 'queued' | 'downloading' | 'paused' | 'completed' | 'failed';
  progress: number;
  downloaded_bytes: number;
  total_bytes: number;
  error: string | null;
}

type RawRecord = Record<string, unknown>;

function as_string(value: unknown): string | null {
  return typeof value === 'string' && value.trim().length > 0 ? value.trim() : null;
}

function as_number(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

function as_bool(value: unknown): boolean | null {
  return typeof value === 'boolean' ? value : null;
}

function as_string_list(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value.map(as_string).filter((item): item is string => item !== null);
}

function as_first_string(value: unknown): string | null {
  return as_string_list(value)[0] ?? null;
}

function as_timestamp(value: unknown): string | null {
  const str = as_string(value);
  if (str) return str;
  const num = as_number(value);
  if (num !== null && num > 0) return new Date(num).toISOString();
  return null;
}

export function normalize_pairing_info(raw: RawRecord): PairingInfo {
  const code = as_string(raw.pairing_code) ?? as_string(raw.code) ?? as_string(raw.qr_payload) ?? '';
  const qr_payload = as_string(raw.qr_payload) ?? code;
  const lan_urls = as_string_list(raw.lan_urls);
  const lan_url = as_string(raw.lan_url) ?? lan_urls[0] ?? null;
  return {
    code,
    qr_payload,
    device_name: as_string(raw.device_name) ?? as_string(raw.name) ?? as_string(raw.hostname),
    lan_url,
    lan_urls: lan_urls.length > 0 ? lan_urls : (lan_url ? [lan_url] : []),
    tailscale_url: as_string(raw.tailscale_url),
    expires_at: as_timestamp(raw.expires_at),
  };
}

export function normalize_paired_devices(raw: unknown): PairedDevice[] {
  const list = Array.isArray(raw)
    ? raw
    : (raw && typeof raw === 'object' && Array.isArray((raw as RawRecord).devices))
      ? (raw as RawRecord).devices as unknown[]
      : [];
  return list
    .filter((entry): entry is RawRecord => Boolean(entry && typeof entry === 'object'))
    .map(entry => ({
      id: as_string(entry.id) ?? as_string(entry.device_id) ?? '',
      name: as_string(entry.name) ?? as_string(entry.device_name) ?? 'Android device',
      platform: as_string(entry.platform),
      paired_at: as_timestamp(entry.paired_at) ?? as_timestamp(entry.created_at),
      last_seen_at: as_timestamp(entry.last_seen_at) ?? as_timestamp(entry.last_synced_at),
    }))
    .filter(device => device.id.length > 0);
}

function normalize_connection(raw: unknown, paired: boolean): SyncConnection {
  if (!paired) return 'offline';
  const value = typeof raw === 'string' ? raw.toLowerCase() : '';
  if (value === 'lan' || value === 'home_wifi' || value === 'wifi' || value === 'local') return 'lan';
  if (value === 'tailscale' || value === 'remote') return 'tailscale';
  return 'offline';
}

export function normalize_sync_status(raw: RawRecord): SyncStatus {
  const lan_url = as_string(raw.lan_url) ?? as_first_string(raw.lan_urls);
  const tailscale_url = as_string(raw.tailscale_url);
  const pc_name = as_string(raw.peer_name) ?? as_string(raw.pc_name) ?? as_string(raw.server_name) ?? as_string(raw.device_name) ?? as_string(raw.name);
  const paired = as_bool(raw.paired) ?? Boolean(lan_url || tailscale_url || pc_name);
  const transport = raw.transport ?? raw.connection ?? raw.active_transport ?? raw.mode ?? raw.state;
  return {
    paired,
    connection: normalize_connection(transport, paired),
    pc_name,
    lan_url,
    tailscale_url,
    active_url: as_string(raw.active_url),
    last_synced_at: as_timestamp(raw.last_synced_at) ?? as_timestamp(raw.last_sync_at),
    prefer_pc_on_lan: as_bool(raw.prefer_pc_on_lan) ?? true,
    syncing: as_bool(raw.syncing) ?? false,
    error: as_string(raw.last_error) ?? as_string(raw.error),
  };
}

export function normalize_pc_media(raw: unknown): PcMediaItem[] {
  if (raw && typeof raw === 'object' && !Array.isArray(raw) && (raw as RawRecord).available === false) {
    return [];
  }
  const list = Array.isArray(raw)
    ? raw
    : (raw && typeof raw === 'object' && Array.isArray((raw as RawRecord).items))
      ? (raw as RawRecord).items as unknown[]
      : (raw && typeof raw === 'object' && Array.isArray((raw as RawRecord).media))
        ? (raw as RawRecord).media as unknown[]
        : [];
  return list
    .filter((entry): entry is RawRecord => Boolean(entry && typeof entry === 'object'))
    .map(entry => ({
      id: as_string(entry.id) ?? as_string(entry.media_id) ?? '',
      title_id: as_string(entry.title_id) ?? '',
      name: as_string(entry.file_name) ?? as_string(entry.name) ?? as_string(entry.title) ?? 'PC file',
      resolution: as_string(entry.resolution) ?? as_string(entry.quality),
      size_bytes: as_number(entry.size_bytes),
      ready: as_bool(entry.ready) ?? true,
      stream_url: as_string(entry.stream_url) ?? undefined,
    }))
    .filter(item => item.id.length > 0 && item.title_id.length > 0);
}

export function normalize_pc_downloads(raw: unknown): PcDownloadProgress[] {
  const list = Array.isArray(raw)
    ? raw
    : (raw && typeof raw === 'object' && Array.isArray((raw as RawRecord).downloads))
      ? (raw as RawRecord).downloads as unknown[]
      : [];
  return list
    .filter((entry): entry is RawRecord => Boolean(entry && typeof entry === 'object'))
    .map(entry => {
      const raw_state = (as_string(entry.state) ?? as_string(entry.status) ?? 'downloading').toLowerCase();
      const state: PcDownloadProgress['state'] =
        raw_state === 'paused' ? 'paused'
          : raw_state === 'queued' || raw_state === 'pending' ? 'queued'
          : raw_state === 'completed' || raw_state === 'done' || raw_state === 'ready' ? 'completed'
            : raw_state === 'failed' || raw_state === 'error' ? 'failed'
              : 'downloading';
      const downloaded = as_number(entry.downloaded_bytes) ?? 0;
      const total = as_number(entry.total_bytes) ?? 0;
      const raw_progress = as_number(entry.progress);
      const progress = raw_progress !== null
        ? Math.min(Math.max(raw_progress, 0), 1)
        : total > 0 ? Math.min(Math.max(downloaded / total, 0), 1) : state === 'completed' ? 1 : 0;
      return {
        id: as_string(entry.id) ?? as_string(entry.media_id) ?? '',
        media_id: as_string(entry.media_id) ?? as_string(entry.id) ?? '',
        title_id: as_string(entry.title_id),
        file_name: as_string(entry.file_name) ?? 'Video',
        stream_url: as_string(entry.stream_url) ?? undefined,
        state,
        progress,
        downloaded_bytes: downloaded,
        total_bytes: total,
        error: as_string(entry.error),
      };
    })
    .filter(item => item.media_id.length > 0);
}

export function build_code_pair_request(raw_code: string): PairInputResult {
  const pairing_code = raw_code.trim();
  if (!pairing_code) return { ok: false, error: 'Paste the pairing code from your PC.' };
  return { ok: true, payload: { pairing_code } };
}

export function build_manual_pair_request(input: { lan_url: string; tailscale_url: string; pairing_code: string }): PairInputResult {
  const lan_raw = input.lan_url.trim();
  const tailscale_raw = input.tailscale_url.trim();
  const code = build_code_pair_request(input.pairing_code);
  if (!code.ok) return code;

  if (!lan_raw && !tailscale_raw) {
    return { ok: false, error: 'Enter at least a Home Wi-Fi or Tailscale URL.' };
  }

  const lan_urls: string[] = [];
  if (lan_raw) {
    const check = normalize_server_url(lan_raw);
    if (!check.ok) return { ok: false, error: `Home Wi-Fi URL: ${check.error}` };
    lan_urls.push(check.url);
  }

  let tailscale_url: string | undefined;
  if (tailscale_raw) {
    const check = normalize_server_url(tailscale_raw);
    if (!check.ok) return { ok: false, error: `Tailscale URL: ${check.error}` };
    tailscale_url = check.url;
  }

  return { ok: true, payload: { ...code.payload, lan_urls, tailscale_url } };
}

export function connection_pill(status: SyncStatus): { label: string; tone: 'lan' | 'tailscale' | 'offline' } {
  if (!status.paired || status.connection === 'offline') return { label: 'Offline (Standalone)', tone: 'offline' };
  if (status.connection === 'lan') return { label: 'Home Wi-Fi', tone: 'lan' };
  return { label: 'Tailscale', tone: 'tailscale' };
}

export function format_sync_timestamp(iso: string | null, now_ms = Date.now()): string {
  if (!iso) return 'Never synced';
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return iso;
  const diff_sec = Math.max(0, Math.round((now_ms - parsed) / 1000));
  if (diff_sec < 45) return 'Just now';
  if (diff_sec < 3600) return `${Math.round(diff_sec / 60)}m ago`;
  if (diff_sec < 86400) return `${Math.round(diff_sec / 3600)}h ago`;
  return new Date(parsed).toLocaleDateString();
}

export function match_pc_media(items: readonly PcMediaItem[], title_id: string): PcMediaItem[] {
  return items.filter(item => item.ready && item.title_id === title_id);
}

export function pc_media_stream_url(id: string): string {
  return `/api/sync/pc-media/${encodeURIComponent(id)}/stream`;
}

export async function fetch_pairing_info(signal?: AbortSignal): Promise<PairingInfo> {
  return normalize_pairing_info(await request<RawRecord>('/api/pairing/info', { signal, cache: 'no-store' }));
}

export async function fetch_paired_devices(signal?: AbortSignal): Promise<PairedDevice[]> {
  return normalize_paired_devices(await request<RawRecord>('/api/pairing/devices', { signal, cache: 'no-store' }));
}

export function unpair_device(id: string): Promise<unknown> {
  return send(`/api/pairing/devices/${encodeURIComponent(id)}`, 'DELETE');
}

export async function fetch_sync_status(signal?: AbortSignal): Promise<SyncStatus> {
  return normalize_sync_status(await request<RawRecord>('/api/sync/status', { signal, cache: 'no-store' }));
}

export async function pair_with_pc(payload: PairRequest): Promise<SyncStatus> {
  return normalize_sync_status(await send<RawRecord>('/api/sync/pair', 'POST', payload));
}

export async function trigger_sync_now(): Promise<SyncStatus> {
  return normalize_sync_status(await send<RawRecord>('/api/sync/now', 'POST'));
}

export async function update_sync_config(patch: { prefer_pc_on_lan: boolean }): Promise<SyncStatus> {
  return normalize_sync_status(await send<RawRecord>('/api/sync/config', 'PATCH', patch));
}

export function unpair_pc(): Promise<unknown> {
  return send('/api/sync/pair', 'DELETE');
}

export async function fetch_pc_media(signal?: AbortSignal): Promise<PcMediaItem[]> {
  return normalize_pc_media(await read<RawRecord>('/api/sync/pc-media', signal));
}

export function delete_pc_media_download(id: string): Promise<unknown> {
  return send(`/api/sync/pc-media/${encodeURIComponent(id)}/download`, 'DELETE');
}

export function start_pc_media_download(id: string): Promise<unknown> {
  return send(`/api/sync/pc-media/${encodeURIComponent(id)}/download`, 'POST');
}

export async function fetch_pc_media_downloads(signal?: AbortSignal): Promise<PcDownloadProgress[]> {
  return normalize_pc_downloads(await request<RawRecord>('/api/sync/pc-media/downloads', { signal }));
}
