import { invoke, isTauri } from '@tauri-apps/api/core';

export type Platform = 'desktop' | 'android_tauri' | 'web';

export interface PlatformProbe {
  tauri: boolean;
  user_agent: string;
  hostname: string;
}

export type UrlResult =
  | { ok: true; url: string }
  | { ok: false; error: string };

export function is_android_ua(user_agent: string): boolean {
  return /android/i.test(user_agent);
}

export function is_bundled_tauri_origin(hostname: string): boolean {
  const lower = hostname.toLowerCase();
  return lower === 'tauri.localhost' || lower.endsWith('.tauri.localhost');
}

export function detect_platform(probe: PlatformProbe): Platform {
  if (!probe.tauri) return 'web';
  return is_android_ua(probe.user_agent) ? 'android_tauri' : 'desktop';
}

export function normalize_server_url(raw: string): UrlResult {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: false, error: 'Enter your Watchit server address.' };
  const candidate = /^[a-z][a-z0-9+.-]*:\/\//i.test(trimmed) ? trimmed : `http://${trimmed}`;
  let parsed: URL;
  try {
    parsed = new URL(candidate);
  } catch {
    return { ok: false, error: 'Enter a valid http:// or https:// address.' };
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return { ok: false, error: 'Only http:// and https:// server URLs are supported.' };
  }
  if (!parsed.hostname) return { ok: false, error: 'Server address is missing a host.' };
  const clean = `${parsed.origin}${parsed.pathname.replace(/\/+$/, '')}`;
  return { ok: true, url: clean };
}

const probe: PlatformProbe = typeof window === 'undefined'
  ? { tauri: false, user_agent: '', hostname: '' }
  : { tauri: isTauri(), user_agent: navigator.userAgent, hostname: window.location.hostname };

export const PLATFORM: Platform = detect_platform(probe);
export const IS_DESKTOP = PLATFORM === 'desktop';
export const IS_ANDROID_TAURI = PLATFORM === 'android_tauri';

export function needs_server_setup(): boolean {
  return IS_ANDROID_TAURI && is_bundled_tauri_origin(probe.hostname);
}

export function read_server_url(): Promise<string | null> {
  return invoke<string | null>('server_url');
}

export function set_server_url(url: string): Promise<void> {
  return invoke<void>('set_server_url', { url });
}

export function clear_server_url(): Promise<void> {
  return invoke<void>('clear_server_url');
}
