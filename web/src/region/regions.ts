import { responses } from '../cache/responses';
import { clear_all_caches } from '../catalog/client';

export interface RegionOption {
  readonly code: RegionCode;
  readonly label: string;
}

export const REGIONS = [
  { code: 'AU', label: 'Australia' },
  { code: 'BR', label: 'Brazil' },
  { code: 'CA', label: 'Canada' },
  { code: 'DE', label: 'Germany' },
  { code: 'ES', label: 'Spain' },
  { code: 'FR', label: 'France' },
  { code: 'GB', label: 'United Kingdom' },
  { code: 'IE', label: 'Ireland' },
  { code: 'IN', label: 'India' },
  { code: 'IT', label: 'Italy' },
  { code: 'JP', label: 'Japan' },
  { code: 'KR', label: 'South Korea' },
  { code: 'MX', label: 'Mexico' },
  { code: 'NL', label: 'Netherlands' },
  { code: 'NZ', label: 'New Zealand' },
  { code: 'PL', label: 'Poland' },
  { code: 'PT', label: 'Portugal' },
  { code: 'SE', label: 'Sweden' },
  { code: 'SG', label: 'Singapore' },
  { code: 'US', label: 'United States' },
  { code: 'ZA', label: 'South Africa' },
] as const;

export type RegionCode = (typeof REGIONS)[number]['code'];

const VALID_CODES = new Set<string>(REGIONS.map(region => region.code));

const LANGUAGE_DEFAULTS: Record<string, RegionCode> = {
  de: 'DE',
  es: 'ES',
  fr: 'FR',
  it: 'IT',
  ja: 'JP',
  ko: 'KR',
  nl: 'NL',
  pl: 'PL',
  pt: 'PT',
  sv: 'SE',
};

export function parse_region(value: string | null | undefined): RegionCode | null {
  if (!value) return null;
  const upper = value.trim().toUpperCase();
  return VALID_CODES.has(upper) ? (upper as RegionCode) : null;
}

export function region_from_locale(tag: string | null | undefined): RegionCode | null {
  if (!tag) return null;
  const parts = tag.trim().split(/[-_]/).filter(Boolean);
  const first = parts[0];
  if (!first) return null;
  for (let index = 1; index < parts.length; index++) {
    const part = parts[index];
    if (!part) continue;
    if (part.length === 1) break;
    if (part.length === 2) {
      const parsed = parse_region(part);
      if (parsed) return parsed;
    }
  }
  const language = first.toLowerCase();
  return LANGUAGE_DEFAULTS[language] ?? null;
}

function browser_locales(): string[] {
  const locales: string[] = [];
  if (typeof navigator !== 'undefined') {
    if (Array.isArray(navigator.languages)) {
      for (const locale of navigator.languages) {
        if (locale) locales.push(locale);
      }
    }
    if (navigator.language) locales.push(navigator.language);
  }
  try {
    const resolved = Intl.DateTimeFormat().resolvedOptions().locale;
    if (resolved) locales.push(resolved);
  } catch {
    undefined;
  }
  return locales;
}

export function detect_region(locales: readonly string[] = browser_locales()): RegionCode {
  for (const locale of locales) {
    const detected = region_from_locale(locale);
    if (detected) return detected;
  }
  return 'US';
}

export function effective_region(
  profile_region: string | null | undefined,
  locales?: readonly string[],
): RegionCode {
  return parse_region(profile_region) ?? detect_region(locales);
}

export function region_label(code: RegionCode): string {
  return REGIONS.find(region => region.code === code)?.label ?? code;
}

let revision = 0;
const listeners = new Set<() => void>();

export function get_region_revision(): number {
  return revision;
}

export function subscribe_region_changed(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function notify_region_changed(): void {
  responses.clear();
  clear_all_caches();
  revision += 1;
  for (const listener of listeners) listener();
}
