import type { ReactNode } from 'react';
import { Download, Gauge, HardDrive, Info, MonitorPlay, Palette, Smartphone, Sparkles, Trophy, Users, type LucideIcon } from 'lucide-react';
import type { Profile } from '../profiles/types';
import { binge_preferences } from '../playback/binge/preferences';
import { effective_region, region_label } from '../region/regions';
import { ACCENT_PRESETS, accent_color } from '../styles/theme';
import { AboutSection } from './about/about_section';
import { AppearanceSection } from './appearance/appearance_section';
import { DevicesSection } from './devices/devices_section';
import { DownloadsSection } from './downloads/downloads_section';
import { PlaybackSection } from './playback/playback_section';
import { ProfilesSection } from './profiles/profiles_section';
import { QualitySection } from './quality/quality_section';
import { RankingsSection } from './rankings/rankings_section';
import { SpeedSection } from './speed/speed_section';
import { StorageSection } from './storage/storage_section';

export type SettingsContext = { profile: Profile; profiles: Profile[]; on_profiles_changed: () => void };

export type Section = {
  id: string;
  label: string;
  icon: LucideIcon;
  keywords: string;
  summary: (context: SettingsContext) => string;
  render: (context: SettingsContext) => ReactNode;
};

type SectionGroup = { label: string; sections: Section[] };

function appearance_summary(context: SettingsContext): string {
  const current = accent_color();
  const preset = ACCENT_PRESETS.find(item => item.hex.toLowerCase() === current.toLowerCase());
  const theme = preset ? `Dark · ${preset.label}` : `Dark · ${current}`;
  return `${theme} · ${region_label(effective_region(context.profile.region))}`;
}

function playback_summary(): string {
  const prefs = binge_preferences();
  const active: string[] = [];
  if (prefs.auto_skip_intros) active.push('Auto-skip intros');
  if (prefs.auto_play_next) active.push('Auto-play next');
  return active.length > 0 ? active.join(' · ') : 'Manual playback';
}

export const GROUPS: SectionGroup[] = [
  { label: 'Watching', sections: [
    {
      id: 'appearance',
      label: 'Appearance',
      icon: Palette,
      keywords: 'theme accent color density compact comfortable layout display region country locale titles',
      summary: appearance_summary,
      render: context => <AppearanceSection profile={context.profile} on_profile_changed={context.on_profiles_changed} />,
    },
    {
      id: 'quality',
      label: 'Quality',
      icon: Sparkles,
      keywords: 'resolution 4k 1080p hdr audio language codec subtitles torrent preferences',
      summary: () => 'Resolution, HDR & audio',
      render: () => <QualitySection />,
    },
    {
      id: 'playback',
      label: 'Playback',
      icon: MonitorPlay,
      keywords: 'skip intro recap credits auto play next countdown subtitles binge player layout preset customize controls',
      summary: playback_summary,
      render: () => <PlaybackSection />,
    },
    {
      id: 'rankings',
      label: 'Rankings',
      icon: Trophy,
      keywords: 'stars tiers duels rating system score',
      summary: () => 'Rating style & duels',
      render: () => <RankingsSection />,
    },
  ] },
  { label: 'Downloads', sections: [
    {
      id: 'downloads',
      label: 'Downloads',
      icon: Download,
      keywords: 'folder storage location cache clean notifications ready auto delete',
      summary: () => 'Folder, storage & alerts',
      render: () => <DownloadsSection />,
    },
    {
      id: 'speed',
      label: 'Speed',
      icon: Gauge,
      keywords: 'bandwidth limit upload download schedule connections peers while watching',
      summary: () => 'Bandwidth & schedule',
      render: () => <SpeedSection />,
    },
  ] },
  { label: 'This server', sections: [
    {
      id: 'devices',
      label: 'Sync & Devices',
      icon: Smartphone,
      keywords: 'remote sharing tailscale android pc server connection pair qr',
      summary: () => 'Remote access & pairing',
      render: () => <DevicesSection />,
    },
    {
      id: 'profiles',
      label: 'Profiles',
      icon: Users,
      keywords: 'profile avatar pin admin account switch delete',
      summary: context => `${context.profile.name} · ${context.profiles.length} ${context.profiles.length === 1 ? 'profile' : 'profiles'}`,
      render: context => <ProfilesSection profile={context.profile} profiles={context.profiles} on_changed={context.on_profiles_changed} />,
    },
    {
      id: 'storage',
      label: 'Storage & Data',
      icon: HardDrive,
      keywords: 'cache clear posters metadata backup export import reset defaults',
      summary: () => 'Cache, backup & reset',
      render: () => <StorageSection />,
    },
    {
      id: 'about',
      label: 'About',
      icon: Info,
      keywords: 'version updates channel stable nightly release notes diagnostics report problem shake permissions',
      summary: () => 'Version, updates & diagnostics',
      render: () => <AboutSection />,
    },
  ] },
];

export const SECTIONS = GROUPS.flatMap(group => group.sections);
