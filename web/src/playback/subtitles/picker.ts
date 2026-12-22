import type { ExternalSubtitle } from './external';

export interface OnlineSubtitleVersion {
  subtitle: ExternalSubtitle;
  index: number;
  label: string;
  accessible_label: string;
}

export interface OnlineLanguageGroup {
  code: string;
  label: string;
  versions: readonly OnlineSubtitleVersion[];
}

export interface GroupOnlineOptions {
  preferred_languages?: readonly string[];
  active_id?: string | null;
}

const LANG_ALIASES: Record<string, string> = {
  alb: 'sqi',
  arm: 'hye',
  baq: 'eus',
  bur: 'mya',
  chi: 'zho',
  cze: 'ces',
  dut: 'nld',
  fre: 'fra',
  geo: 'kat',
  ger: 'deu',
  gre: 'ell',
  ice: 'isl',
  mac: 'mkd',
  may: 'msa',
  per: 'fas',
  pob: 'pt-BR',
  rum: 'ron',
  scc: 'srp',
  scr: 'hrv',
  slo: 'slk',
  tib: 'bod',
  wel: 'cym',
};

const ISO1_TO_CANONICAL: Record<string, string> = {
  ar: 'ara',
  bg: 'bul',
  bs: 'bos',
  cs: 'ces',
  da: 'dan',
  de: 'deu',
  el: 'ell',
  en: 'eng',
  es: 'spa',
  et: 'est',
  fa: 'fas',
  fi: 'fin',
  fr: 'fra',
  he: 'heb',
  hi: 'hin',
  hr: 'hrv',
  hu: 'hun',
  id: 'ind',
  is: 'isl',
  it: 'ita',
  ja: 'jpn',
  ko: 'kor',
  lt: 'lit',
  lv: 'lav',
  mk: 'mkd',
  ms: 'msa',
  nb: 'nor',
  nl: 'nld',
  no: 'nor',
  pl: 'pol',
  pt: 'por',
  ro: 'ron',
  ru: 'rus',
  sk: 'slk',
  sl: 'slv',
  sq: 'sqi',
  sr: 'srp',
  sv: 'swe',
  th: 'tha',
  tr: 'tur',
  uk: 'ukr',
  vi: 'vie',
  zh: 'zho',
};

const DISPLAY_NAMES = typeof Intl !== 'undefined' && typeof Intl.DisplayNames === 'function'
  ? new Intl.DisplayNames(undefined, { type: 'language' })
  : null;

function strip_number_suffix(label: string) {
  return label.replace(/\s*\(\d+\)\s*$/, '').trim();
}

function normalize_subtitle_lang(raw: string): string {
  const cleaned = raw.trim().toLowerCase().replace(/_/g, '-');
  if (!cleaned || cleaned === 'und') return 'und';
  if (cleaned === 'pt-br') return 'pt-BR';
  const aliased = LANG_ALIASES[cleaned];
  if (aliased) return aliased;
  const primary = cleaned.split('-')[0] ?? cleaned;
  return ISO1_TO_CANONICAL[primary] ?? LANG_ALIASES[primary] ?? primary;
}

function subtitle_language_name(code: string, fallback_label?: string): string {
  if (code === 'und') return 'Unknown';
  if (code === 'pt-BR') return 'Portuguese (Brazil)';
  if (DISPLAY_NAMES) {
    try {
      const resolved = DISPLAY_NAMES.of(code);
      if (resolved && resolved.toLowerCase() !== code.toLowerCase()) {
        return resolved.charAt(0).toUpperCase() + resolved.slice(1);
      }
    } catch {
      return fallback_label ? strip_number_suffix(fallback_label) || code.toUpperCase() : code.toUpperCase();
    }
  }
  const stripped = fallback_label ? strip_number_suffix(fallback_label) : '';
  if (stripped && stripped.toLowerCase() !== code.toLowerCase()) return stripped;
  return code.toUpperCase();
}

function preferred_rank(code: string, preferred: readonly string[]): number {
  const index = preferred.indexOf(code);
  return index === -1 ? Number.MAX_SAFE_INTEGER : index;
}

function group_online_subtitles(
  items: readonly ExternalSubtitle[],
  options: GroupOnlineOptions = {},
): OnlineLanguageGroup[] {
  const grouped = new Map<string, { label: string; subtitles: ExternalSubtitle[] }>();

  for (const item of items) {
    const code = normalize_subtitle_lang(item.lang);
    const existing = grouped.get(code);
    if (existing) {
      existing.subtitles.push(item);
      continue;
    }
    grouped.set(code, {
      label: subtitle_language_name(code, item.label),
      subtitles: [item],
    });
  }

  const preferred = (options.preferred_languages ?? []).map(normalize_subtitle_lang);
  const active_id = options.active_id ?? null;

  const groups: OnlineLanguageGroup[] = [...grouped.entries()].map(([code, entry]) => ({
    code,
    label: entry.label,
    versions: entry.subtitles.map((subtitle, idx) => ({
      subtitle,
      index: idx + 1,
      label: String(idx + 1),
      accessible_label: `${entry.label} version ${idx + 1}`,
    })),
  }));

  groups.sort((left, right) => {
    const left_pref = preferred_rank(left.code, preferred);
    const right_pref = preferred_rank(right.code, preferred);
    if (left_pref !== right_pref) return left_pref - right_pref;

    if (active_id) {
      const left_active = left.versions.some(version => version.subtitle.id === active_id);
      const right_active = right.versions.some(version => version.subtitle.id === active_id);
      if (left_active !== right_active) return left_active ? -1 : 1;
    }

    if (left.code === 'und' && right.code !== 'und') return 1;
    if (right.code === 'und' && left.code !== 'und') return -1;
    return left.label.localeCompare(right.label);
  });

  return groups;
}

function find_online_selection(
  groups: readonly OnlineLanguageGroup[],
  selected_id: string | null,
): { group: OnlineLanguageGroup; version: OnlineSubtitleVersion } | null {
  if (!selected_id) return null;
  for (const group of groups) {
    const version = group.versions.find(item => item.subtitle.id === selected_id);
    if (version) return { group, version };
  }
  return null;
}

function default_preferred_languages(): string[] {
  if (typeof navigator === 'undefined') return ['eng'];
  const langs = navigator.languages?.length ? [...navigator.languages] : [navigator.language];
  return langs.filter(Boolean);
}

export {
  default_preferred_languages,
  find_online_selection,
  group_online_subtitles,
  normalize_subtitle_lang,
  subtitle_language_name,
};
