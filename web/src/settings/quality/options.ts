import type { Resolution } from '../../torrents/types';
import type { Stance } from '../../generated/torrents/Stance';
import type { QualityPreferences, QualityProfile } from './api';

export type QualityPreset = QualityProfile;

export interface QualityPresetOption {
  value: QualityPreset;
  label: string;
  description: string;
  recommended?: boolean;
}

export const BYTES_PER_GB = 1_000_000_000;

export const QUALITY_PRESETS: readonly QualityPresetOption[] = [
  { value: 'compact', label: 'Compact', description: 'Smaller files & faster starts' },
  { value: 'balanced', label: 'Balanced', description: 'Smart 1080p', recommended: true },
  { value: 'best', label: 'Best', description: '4K & HDR' },
];

export const RESOLUTIONS: { value: Resolution; label: string }[] = [
  { value: '2160p', label: '4K' },
  { value: '1080p', label: '1080p' },
  { value: '720p', label: '720p' },
  { value: '480p', label: '480p' },
];

export const STANCES: { value: Stance; label: string }[] = [
  { value: 'prefer', label: 'Prefer' },
  { value: 'allow', label: 'Allow' },
  { value: 'avoid', label: 'Avoid' },
];

export const LANGUAGES: { value: string; label: string }[] = [
  { value: 'en', label: 'English' },
  { value: 'es', label: 'Spanish' },
  { value: 'fr', label: 'French' },
  { value: 'de', label: 'German' },
  { value: 'it', label: 'Italian' },
  { value: 'pt', label: 'Portuguese' },
  { value: 'ja', label: 'Japanese' },
  { value: 'ko', label: 'Korean' },
  { value: 'zh', label: 'Chinese' },
  { value: 'hi', label: 'Hindi' },
  { value: 'ru', label: 'Russian' },
];

const COMPACT_MAX_BYTES = 2 * BYTES_PER_GB;
const BALANCED_MAX_BYTES = 6 * BYTES_PER_GB;

export function apply_quality_preset(current: QualityPreferences, preset: QualityPreset): QualityPreferences {
  if (preset === 'compact') {
    return { ...current, profile: 'compact', resolution: '1080p', max_size_bytes: COMPACT_MAX_BYTES, hdr: 'avoid', dolby_vision: 'avoid' };
  }
  if (preset === 'best') {
    return { ...current, profile: 'best', resolution: '2160p', max_size_bytes: null, hdr: 'prefer', dolby_vision: 'prefer' };
  }
  return { ...current, profile: 'balanced', resolution: '1080p', max_size_bytes: BALANCED_MAX_BYTES, hdr: 'allow', dolby_vision: 'allow' };
}

export function quality_preset_of(quality: QualityPreferences): QualityPreset | null {
  if (quality.profile === 'compact' || quality.profile === 'balanced' || quality.profile === 'best') {
    return quality.profile;
  }
  if (quality.resolution === '2160p' && quality.hdr === 'prefer' && quality.max_size_bytes === null) return 'best';
  if (quality.resolution === '1080p' && quality.max_size_bytes === COMPACT_MAX_BYTES && quality.hdr === 'avoid') return 'compact';
  if (quality.resolution === '1080p' && quality.max_size_bytes === BALANCED_MAX_BYTES && quality.hdr === 'allow') return 'balanced';
  return null;
}
