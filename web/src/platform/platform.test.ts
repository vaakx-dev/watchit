import { describe, expect, it } from 'vitest';
import { classify_surface_zone } from '../playback/player/use_surface_clicks';
import { detect_platform, is_bundled_tauri_origin, normalize_server_url } from './platform';

describe('platform detection and server URL validation', () => {
  it('distinguishes desktop Tauri, Android Tauri, and web browsers', () => {
    expect(detect_platform({ tauri: false, user_agent: 'Mozilla/5.0 (Android 14; Mobile)', hostname: '192.168.1.50' })).toBe('web');
    expect(detect_platform({ tauri: true, user_agent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)', hostname: 'tauri.localhost' })).toBe('desktop');
    expect(detect_platform({ tauri: true, user_agent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8)', hostname: 'tauri.localhost' })).toBe('android_tauri');
  });

  it('recognizes bundled Tauri origins vs remote servers', () => {
    expect(is_bundled_tauri_origin('tauri.localhost')).toBe(true);
    expect(is_bundled_tauri_origin('app.tauri.localhost')).toBe(true);
    expect(is_bundled_tauri_origin('192.168.1.50')).toBe(false);
    expect(is_bundled_tauri_origin('watchit.tail1234.ts.net')).toBe(false);
  });

  it('normalizes LAN and Tailscale server URLs and rejects invalid ones', () => {
    expect(normalize_server_url('192.168.1.50:3000')).toEqual({ ok: true, url: 'http://192.168.1.50:3000' });
    expect(normalize_server_url('https://my-pc.tail999.ts.net/')).toEqual({ ok: true, url: 'https://my-pc.tail999.ts.net' });
    expect(normalize_server_url('  http://10.0.0.8:8080///  ')).toEqual({ ok: true, url: 'http://10.0.0.8:8080' });
    expect(normalize_server_url('')).toMatchObject({ ok: false });
    expect(normalize_server_url('ftp://192.168.1.50:3000')).toMatchObject({ ok: false });
    expect(normalize_server_url('not a url ://')).toMatchObject({ ok: false });
  });

  it('classifies touch double-tap zones into left, center, and right thirds', () => {
    const rect = { left: 100, width: 300 };
    expect(classify_surface_zone(150, rect)).toBe('left');
    expect(classify_surface_zone(250, rect)).toBe('center');
    expect(classify_surface_zone(350, rect)).toBe('right');
  });
});
