import { describe, expect, it } from 'vitest';
import { pc_sources, select_source } from '../playback/sources/selection';
import {
  build_code_pair_request,
  build_manual_pair_request,
  connection_pill,
  format_sync_timestamp,
  match_pc_media,
  normalize_paired_devices,
  normalize_pairing_info,
  normalize_pc_downloads,
  normalize_pc_media,
  normalize_sync_status,
  pc_media_stream_url,
} from './api';
import { download_status_label } from './pc_media_bar';
import { encode_qr, qr_svg_path } from './qr';

function has_finder_pattern(matrix: readonly (readonly boolean[])[], top: number, left: number): boolean {
  for (let row = 0; row < 7; row += 1) {
    for (let col = 0; col < 7; col += 1) {
      const border = row === 0 || row === 6 || col === 0 || col === 6;
      const center = row >= 2 && row <= 4 && col >= 2 && col <= 4;
      if (matrix[top + row]![left + col] !== (border || center)) return false;
    }
  }
  return true;
}

describe('inline QR encoder', () => {
  it('generates valid finder patterns and scales version for realistic pairing payloads', () => {
    const short_matrix = encode_qr('WATCHIT-PAIR-1');
    expect(short_matrix.length).toBe(21);
    expect(has_finder_pattern(short_matrix, 0, 0)).toBe(true);
    expect(has_finder_pattern(short_matrix, 0, short_matrix.length - 7)).toBe(true);
    expect(has_finder_pattern(short_matrix, short_matrix.length - 7, 0)).toBe(true);

    const long_payload = 'eyJ2IjoxLCJpZCI6ImRldmljZS0xMjM0NTY3ODkwIiwibmFtZSI6IkxpdmluZyBSb29tIFBDIiwidG9rZW4iOiJhYmNkZWZnaGlqa2xtbm9wcXJzdHV2d3h5ejAxMjM0NTY3ODkiLCJsYW4iOlsiaHR0cDovLzE5Mi4xNjguMS41MDozMDAwIl0sInRzIjoiaHR0cHM6Ly9teS1wYy50YWlsOTk5LnRzLm5ldCJ9';
    const long_matrix = encode_qr(long_payload);
    expect(long_matrix.length).toBeGreaterThan(short_matrix.length);
    expect(has_finder_pattern(long_matrix, 0, 0)).toBe(true);
    expect(has_finder_pattern(long_matrix, 0, long_matrix.length - 7)).toBe(true);
    expect(has_finder_pattern(long_matrix, long_matrix.length - 7, 0)).toBe(true);

    const path = qr_svg_path(short_matrix, 4);
    expect(path.startsWith('M4 4h1v1h-1z')).toBe(true);
  });
});

describe('pairing, sync status, and PC media helpers', () => {
  it('normalizes pairing info and paired devices from server payloads', () => {
    const info = normalize_pairing_info({
      device_name: 'Living Room PC',
      lan_urls: ['http://192.168.1.40:3000'],
      tailscale_url: 'https://pc.tailnet.ts.net',
      pairing_code: 'eyJ2IjoxfQ',
      qr_payload: 'eyJ2IjoxfQ',
    });
    expect(info.code).toBe('eyJ2IjoxfQ');
    expect(info.lan_url).toBe('http://192.168.1.40:3000');
    expect(info.tailscale_url).toBe('https://pc.tailnet.ts.net');

    const devices = normalize_paired_devices({
      devices: [
        { id: 'dev-1', name: 'Pixel 9', created_at: 1_700_000_000_000, last_seen_at: 1_700_000_060_000 },
        { id: '', name: 'Ignored' },
      ],
    });
    expect(devices).toHaveLength(1);
    expect(devices[0]).toMatchObject({ id: 'dev-1', name: 'Pixel 9' });
    expect(devices[0]!.last_seen_at).toBe(new Date(1_700_000_060_000).toISOString());
  });

  it('validates code and manual pair requests', () => {
    expect(build_code_pair_request('   ')).toMatchObject({ ok: false });
    expect(build_code_pair_request('  ABC123  ')).toEqual({ ok: true, payload: { pairing_code: 'ABC123' } });

    expect(build_manual_pair_request({ lan_url: '', tailscale_url: '', pairing_code: 'tok' })).toMatchObject({ ok: false });
    expect(build_manual_pair_request({ lan_url: '192.168.1.50:3000', tailscale_url: '', pairing_code: '' })).toMatchObject({ ok: false });
    expect(build_manual_pair_request({ lan_url: 'ftp://192.168.1.50:3000', tailscale_url: '', pairing_code: 'tok' })).toMatchObject({ ok: false });

    expect(build_manual_pair_request({
      lan_url: '192.168.1.50:3000/',
      tailscale_url: 'https://home.tailnet.ts.net/',
      pairing_code: 'ABC123',
    })).toEqual({
      ok: true,
      payload: {
        lan_urls: ['http://192.168.1.50:3000'],
        tailscale_url: 'https://home.tailnet.ts.net',
        pairing_code: 'ABC123',
      },
    });
  });

  it('maps sync status transports to connection pills and formats timestamps', () => {
    const lan = normalize_sync_status({
      paired: true,
      peer_name: 'Home PC',
      transport: 'lan',
      active_url: 'http://192.168.1.50:3000',
      lan_urls: ['http://192.168.1.50:3000'],
      prefer_pc_on_lan: true,
      last_synced_at: 1_700_000_000_000,
    });
    expect(connection_pill(lan)).toEqual({ label: 'Home Wi-Fi', tone: 'lan' });
    expect(lan.pc_name).toBe('Home PC');

    const ts = normalize_sync_status({ paired: true, transport: 'tailscale' });
    expect(connection_pill(ts)).toEqual({ label: 'Tailscale', tone: 'tailscale' });

    const offline = normalize_sync_status({ paired: false, transport: 'lan' });
    expect(connection_pill(offline)).toEqual({ label: 'Offline (Standalone)', tone: 'offline' });

    expect(format_sync_timestamp(null)).toBe('Never synced');
    expect(format_sync_timestamp('2026-01-01T00:00:00.000Z', Date.parse('2026-01-01T00:00:20.000Z'))).toBe('Just now');
    expect(format_sync_timestamp('2026-01-01T00:00:00.000Z', Date.parse('2026-01-01T00:12:00.000Z'))).toBe('12m ago');
  });

  it('normalizes PC media availability, downloads, stream URLs, and source selection priority', () => {
    expect(normalize_pc_media({ available: false, items: [{ id: '1', title_id: 'tt1', file_name: 'a.mkv', ready: true }] })).toEqual([]);

    const media = normalize_pc_media({
      available: true,
      items: [
        { id: 'm1', title_id: 'tt0133093', file_name: 'Matrix.2160p.mkv', size_bytes: 5_000_000_000, ready: true },
        { id: 'm2', title_id: 'tt0133093', file_name: 'Matrix.part', size_bytes: 500, ready: false },
        { id: 'm3', title_id: 'tt9999999', file_name: 'Other.mkv', size_bytes: 1_000, ready: true },
      ],
    });
    expect(match_pc_media(media, 'tt0133093').map(item => item.id)).toEqual(['m1']);
    expect(pc_media_stream_url('abc/123')).toBe('/api/sync/pc-media/abc%2F123/stream');

    const downloads = normalize_pc_downloads({
      downloads: [
        { id: 'd1', media_id: 'm1', title_id: 'tt0133093', state: 'downloading', downloaded_bytes: 500, total_bytes: 1000, progress: 0.5 },
        { id: 'd2', media_id: 'm3', title_id: 'tt9999999', state: 'completed', downloaded_bytes: 1000, total_bytes: 1000, progress: 1 },
      ],
    });
    expect(download_status_label(downloads[0]!)).toBe('Downloading 50%');
    expect(download_status_label(downloads[1]!)).toBe('Saved to phone');
    const [paused] = normalize_pc_downloads([{ media_id: 'm2', state: 'paused', downloaded_bytes: 0, total_bytes: 500 }]);
    expect(paused?.state).toBe('paused');

    const pc = pc_sources(media.filter(item => item.title_id === 'tt0133093'));
    const preferred = select_source({
      local: [],
      pc,
      prefer_pc: true,
      torrents: [],
      embeds: [],
      stalled: [],
      remembered: null,
      chosen: null,
      files_loading: true,
      search_loading: true,
    });
    expect(preferred.selected?.kind).toBe('pc');

    const explicit = select_source({
      local: [],
      pc,
      prefer_pc: false,
      torrents: [],
      embeds: [],
      stalled: [],
      remembered: null,
      chosen: 'pc:m1',
      files_loading: true,
      search_loading: true,
    });
    expect(explicit.selected).toEqual({ kind: 'pc', item: media[0] });
  });
});
