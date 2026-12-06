import { isTauri } from '@tauri-apps/api/core';

type Platform = 'desktop' | 'android_tauri' | 'web';

interface PlatformProbe {
  tauri: boolean;
  user_agent: string;
}

type UrlResult =
  | { ok: true; url: string }
  | { ok: false; error: string };

function is_android_ua(user_agent: string): boolean {
  return /android/i.test(user_agent);
}

function detect_platform(probe: PlatformProbe): Platform {
  if (!probe.tauri) return 'web';
  return is_android_ua(probe.user_agent) ? 'android_tauri' : 'desktop';
}

function normalize_server_url(raw: string): UrlResult {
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
  ? { tauri: false, user_agent: '' }
  : { tauri: isTauri(), user_agent: navigator.userAgent };

const PLATFORM: Platform = detect_platform(probe);
const IS_DESKTOP = PLATFORM === 'desktop';
const IS_ANDROID_TAURI = PLATFORM === 'android_tauri';

export {
  detect_platform,
  is_android_ua,
  IS_ANDROID_TAURI,
  IS_DESKTOP,
  normalize_server_url,
  PLATFORM,
  type Platform,
  type PlatformProbe,
  type UrlResult,
};
