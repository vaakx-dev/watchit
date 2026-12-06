import { bytes } from './format';
import { language_name } from './filters/language_name';
import type { LocalFile, SourceHealth, TorrentResult } from './types';

export type SpeedTone = 'fast' | 'good' | 'slow' | 'unknown';

export type SpeedIndicator = {
  tone: SpeedTone;
  label: string;
};

export type SourcePill = {
  label: string;
  tone: 'ready' | 'hdr' | 'pack';
};

export type QuickSourceFilter = 'all' | '1080p' | '4k' | 'smallest';

export const QUICK_SOURCE_FILTERS: readonly { value: QuickSourceFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: '1080p', label: '1080p' },
  { value: '4k', label: '4K' },
  { value: 'smallest', label: 'Smallest' },
];

const QUALITY_TITLES: Record<string, string> = {
  '2160p': '4K UHD',
  '4K': '4K UHD',
  '1440p': '1440p QHD',
  '1080p': '1080p HD',
  '720p': '720p HD',
  '480p': '480p SD',
  SD: 'SD',
  Unknown: 'Standard',
};

const HEALTH_LABELS: Record<SourceHealth, { tone: SpeedTone; text: string }> = {
  fast: { tone: 'fast', text: 'Fast' },
  good: { tone: 'good', text: 'Good' },
  slow: { tone: 'slow', text: 'Slow' },
  poor: { tone: 'slow', text: 'Slow' },
};

const FAST_SEEDS = 50;
const GOOD_SEEDS = 10;

export function quality_title(resolution: string | null, quality_label?: string): string {
  if (quality_label) return QUALITY_TITLES[quality_label] ?? quality_label;
  if (!resolution) return 'Standard';
  return QUALITY_TITLES[resolution] ?? resolution;
}

function seeds_text(seeders: number | null): string | null {
  if (seeders === null) return null;
  if (seeders === 0) return 'No seeds';
  return `${seeders.toLocaleString()} ${seeders === 1 ? 'seed' : 'seeds'}`;
}

export function speed_indicator(seeders: number | null, health?: SourceHealth): SpeedIndicator {
  const count = seeds_text(seeders);
  if (health) {
    const mapped = HEALTH_LABELS[health];
    if (seeders === 0) return { tone: 'slow', label: 'No seeds' };
    return { tone: mapped.tone, label: count ? `${mapped.text} · ${count}` : mapped.text };
  }
  if (seeders === null) return { tone: 'unknown', label: 'Availability unknown' };
  if (seeders >= FAST_SEEDS) return { tone: 'fast', label: `Fast · ${count}` };
  if (seeders >= GOOD_SEEDS) return { tone: 'good', label: `Good · ${count}` };
  if (seeders > 0) return { tone: 'slow', label: `Slow · ${count}` };
  return { tone: 'slow', label: 'No seeds' };
}

function tag_tone(tag: string): SourcePill['tone'] {
  if (tag === 'Downloaded' || tag === 'Small file') return 'ready';
  if (tag === 'Season pack' || tag === 'Same season pack') return 'pack';
  return 'hdr';
}

export function source_pills(input: { hdr: readonly string[]; season_pack?: boolean; downloaded?: boolean; tags?: readonly string[] }): SourcePill[] {
  if (input.tags && input.tags.length > 0) {
    const seen = new Set<string>();
    const pills: SourcePill[] = [];
    for (const tag of input.tags) {
      if (seen.has(tag)) continue;
      seen.add(tag);
      pills.push({ label: tag, tone: tag_tone(tag) });
    }
    return pills;
  }
  const pills: SourcePill[] = [];
  if (input.downloaded) pills.push({ label: 'Downloaded', tone: 'ready' });
  const seen = new Set<string>();
  for (const format of input.hdr) {
    if (seen.has(format)) continue;
    seen.add(format);
    pills.push({ label: format, tone: 'hdr' });
  }
  if (input.season_pack) pills.push({ label: 'Season pack', tone: 'pack' });
  return pills;
}

export function recommended_reason(input: {
  recommended_reason?: string | null;
  local?: boolean;
  season_pack?: boolean;
  seeders?: number | null;
  resolution?: string | null;
}): string {
  if (input.recommended_reason) return input.recommended_reason;
  if (input.local) return 'Already downloaded';
  if (input.season_pack) return 'Same season pack';
  if ((input.seeders ?? 0) >= FAST_SEEDS && input.resolution === '1080p') return 'Best balance · Fast start';
  if ((input.seeders ?? 0) >= FAST_SEEDS) return 'Fast start';
  return 'Best match';
}

export function filter_quick_sources(results: readonly TorrentResult[], filter: QuickSourceFilter): TorrentResult[] {
  if (filter === '1080p') return results.filter(result => result.resolution === '1080p' || result.quality_label === '1080p');
  if (filter === '4k') return results.filter(result => result.resolution === '2160p' || result.quality_label === '4K');
  if (filter === 'smallest') {
    return [...results].sort((a, b) => (a.size_bytes ?? Number.MAX_SAFE_INTEGER) - (b.size_bytes ?? Number.MAX_SAFE_INTEGER));
  }
  return [...results];
}

export function technical_details(result: TorrentResult): string[] {
  const languages = result.languages.map(language_name).join(' / ');
  return [result.video_codec, result.audio, result.site, languages || null].filter((item): item is string => Boolean(item));
}

export function local_headline(file: LocalFile): { quality: string; size: string } {
  return { quality: quality_title(file.resolution, file.quality_label), size: bytes(file.size_bytes) };
}

export function torrent_headline(result: TorrentResult): { quality: string; size: string | null } {
  return {
    quality: quality_title(result.resolution, result.quality_label),
    size: result.size_bytes !== null ? bytes(result.size_bytes) : null,
  };
}
