import { DEFAULT_APPEARANCE } from './appearance';
import type { ControlGroup, ControlId, ControlItem, DeviceKind, PlayerLayout, PresetId } from './types';

const CONTROL_LABELS: Record<ControlId, string> = {
  back: 'Back',
  title: 'Title',
  sources: 'Sources',
  party: 'Watch Party',
  pin: 'Pin on top',
  lock: 'Lock screen',
  play: 'Play / Pause',
  skip_back: 'Skip back 10s',
  skip_forward: 'Skip forward 10s',
  next: 'Next episode',
  stop: 'Stop',
  volume: 'Volume',
  time: 'Time',
  sleep: 'Sleep timer',
  subtitles: 'Subtitles',
  episodes: 'Episodes',
  speed: 'Speed',
  pip: 'Mini player',
  settings: 'Settings',
  fullscreen: 'Fullscreen',
};

const ALL_CONTROL_IDS: readonly ControlId[] = [
  'back',
  'title',
  'sources',
  'party',
  'pin',
  'lock',
  'play',
  'skip_back',
  'skip_forward',
  'next',
  'stop',
  'volume',
  'time',
  'sleep',
  'subtitles',
  'episodes',
  'speed',
  'pip',
  'settings',
  'fullscreen',
];

const PRESET_LABELS: Record<PresetId, string> = {
  default: 'Default',
  youtube: 'Preset 1',
  netflix: 'Preset 2',
  vlc: 'Preset 3',
};

const PRESET_META: readonly { id: PresetId; label: string; summary: string }[] = [
  { id: 'default', label: PRESET_LABELS.default, summary: 'Compact Watchit V4 pills and full-width bottom timeline' },
  { id: 'youtube', label: PRESET_LABELS.youtube, summary: 'Rounded capsules, inline volume, and red timeline' },
  { id: 'netflix', label: PRESET_LABELS.netflix, summary: 'Borderless ghost controls with centered bottom title' },
  { id: 'vlc', label: PRESET_LABELS.vlc, summary: 'Centered floating dock with split timestamps' },
];

function item(id: ControlId, visible = true, extra: Partial<ControlItem> = {}): ControlItem {
  return { id, visible, scale: 1, ...extra };
}

function build_default_preset(device: DeviceKind): PlayerLayout {
  const mobile = device === 'mobile';
  const groups: ControlGroup[] = [
    {
      id: 'top_nav',
      label: 'Header',
      zone: 'top-left',
      pill: false,
      scale: 1,
      items: [item('back'), item('title')],
    },
    {
      id: 'top_utils',
      label: 'Top utilities',
      zone: 'top-right',
      pill: true,
      scale: 1,
      items: [
        item('sources'),
        item('party'),
        item('pin', device === 'desktop'),
        item('lock', mobile),
      ],
    },
    {
      id: 'transport',
      label: 'Playback',
      zone: 'bottom-left',
      pill: true,
      scale: 1,
      items: [
        item('play'),
        item('skip_back', false),
        item('skip_forward', false),
        item('next', false),
        item('stop', false),
      ],
    },
    {
      id: 'audio_time',
      label: 'Audio & Time',
      zone: 'bottom-left',
      pill: false,
      scale: 1,
      items: [
        item('volume', true, { expanded: false }),
        item('time', true, { time_format: 'elapsed_total' }),
        item('sleep', true),
      ],
    },
    {
      id: 'utilities',
      label: 'Utilities',
      zone: 'bottom-right',
      pill: true,
      scale: 1,
      items: [
        item('subtitles'),
        item('episodes'),
        item('speed', false),
        item('pip', false),
        item('settings'),
        item('fullscreen'),
      ],
    },
  ];

  return {
    version: 1,
    preset: 'default',
    device,
    groups,
    timeline: {
      placement: 'bottom-full',
      visible: true,
      scale: 1,
      time_format: 'elapsed_total',
    },
    appearance: {
      global: { ...DEFAULT_APPEARANCE },
      groups: {},
      items: {},
    },
  };
}

function build_youtube_preset(device: DeviceKind): PlayerLayout {
  const mobile = device === 'mobile';
  const groups: ControlGroup[] = [
    {
      id: 'top_nav',
      label: 'Header',
      zone: 'top-left',
      pill: false,
      scale: 1,
      items: [item('back'), item('title')],
    },
    {
      id: 'top_utils',
      label: 'Top utilities',
      zone: 'top-right',
      pill: true,
      scale: 1,
      items: [item('sources'), item('party'), item('pin', device === 'desktop'), item('lock', mobile)],
    },
    {
      id: 'transport',
      label: 'Playback',
      zone: 'bottom-left',
      pill: true,
      scale: 1.08,
      items: [
        item('play'),
        item('next'),
        item('skip_back', false),
        item('skip_forward', false),
        item('stop', false),
      ],
    },
    {
      id: 'audio_time',
      label: 'Audio & Time',
      zone: 'bottom-left',
      pill: false,
      scale: 1.04,
      items: [
        item('volume', true, { expanded: !mobile }),
        item('time', true, { time_format: 'elapsed_total' }),
        item('sleep', true),
      ],
    },
    {
      id: 'utilities',
      label: 'Utilities',
      zone: 'bottom-right',
      pill: true,
      scale: 1.06,
      items: [
        item('subtitles'),
        item('settings'),
        item('pip', !mobile),
        item('episodes'),
        item('speed', false),
        item('fullscreen'),
      ],
    },
  ];

  return {
    version: 1,
    preset: 'youtube',
    device,
    groups,
    timeline: {
      placement: 'bottom-full',
      visible: true,
      scale: 1.05,
      time_format: 'elapsed_total',
    },
    appearance: {
      global: {
        ...DEFAULT_APPEARANCE,
        surface: 'translucent',
        radius: 999,
        bg_opacity: 42,
        blur: 10,
        bg_color: '#181818',
        icon_color: '#ffffff',
        accent_color: '#ff0033',
        spacing: 8,
      },
      groups: {},
      items: {},
    },
  };
}

function build_netflix_preset(device: DeviceKind): PlayerLayout {
  const mobile = device === 'mobile';
  const groups: ControlGroup[] = [
    {
      id: 'top_nav',
      label: 'Back',
      zone: 'top-left',
      pill: false,
      scale: 1.1,
      items: [item('back')],
    },
    {
      id: 'top_utils',
      label: 'Top utilities',
      zone: 'top-right',
      pill: false,
      scale: 1,
      items: [item('sources'), item('party'), item('pin', device === 'desktop'), item('lock', mobile)],
    },
    {
      id: 'transport',
      label: 'Playback',
      zone: 'bottom-left',
      pill: false,
      scale: 1.12,
      items: [
        item('play'),
        item('skip_back'),
        item('skip_forward'),
        item('volume', true, { expanded: false }),
        item('next', false),
        item('stop', false),
        item('time', false, { time_format: 'remaining' }),
        item('sleep', true),
      ],
    },
    {
      id: 'bottom_title',
      label: 'Title',
      zone: 'bottom-center',
      pill: false,
      scale: 1,
      items: [item('title')],
    },
    {
      id: 'utilities',
      label: 'Utilities',
      zone: 'bottom-right',
      pill: false,
      scale: 1.08,
      items: [
        item('episodes'),
        item('subtitles'),
        item('speed'),
        item('pip', false),
        item('settings'),
        item('fullscreen'),
      ],
    },
  ];

  return {
    version: 1,
    preset: 'netflix',
    device,
    groups,
    timeline: {
      placement: 'bottom-full',
      visible: true,
      scale: 1.05,
      time_format: 'remaining',
    },
    appearance: {
      global: {
        ...DEFAULT_APPEARANCE,
        surface: 'clear',
        radius: 8,
        bg_opacity: 0,
        blur: 0,
        bg_color: '#141414',
        icon_color: '#ffffff',
        accent_color: '#e50914',
        border_width: 0,
        spacing: 10,
      },
      groups: {},
      items: {},
    },
  };
}

function build_vlc_preset(device: DeviceKind): PlayerLayout {
  const mobile = device === 'mobile';
  const groups: ControlGroup[] = [
    {
      id: 'top_nav',
      label: 'Header',
      zone: 'top-left',
      pill: false,
      scale: 1,
      items: [item('back'), item('title')],
    },
    {
      id: 'top_utils',
      label: 'Top utilities',
      zone: 'top-right',
      pill: true,
      scale: 1,
      items: [item('sources'), item('party'), item('pin', device === 'desktop'), item('lock', mobile)],
    },
    {
      id: 'dock_transport',
      label: 'Transport',
      zone: 'floating-dock',
      pill: false,
      scale: 1.06,
      items: [
        item('play', true, { scale: 1.18 }),
        item('skip_back'),
        item('stop'),
        item('skip_forward'),
        item('next', false),
      ],
    },
    {
      id: 'dock_utilities',
      label: 'Dock utilities',
      zone: 'floating-dock',
      pill: false,
      scale: 1,
      items: [
        item('volume', true, { expanded: !mobile }),
        item('subtitles'),
        item('episodes'),
        item('speed', false),
        item('pip', false),
        item('sleep', true),
        item('settings'),
        item('fullscreen'),
        item('time', false, { time_format: 'split' }),
      ],
    },
  ];

  return {
    version: 1,
    preset: 'vlc',
    device,
    groups,
    timeline: {
      placement: 'bottom-full',
      visible: true,
      scale: 1,
      time_format: 'split',
    },
    appearance: {
      global: {
        ...DEFAULT_APPEARANCE,
        surface: 'frosted',
        radius: 12,
        bg_opacity: 52,
        blur: 18,
        bg_color: '#1b1b1e',
        icon_color: '#f5f5f7',
        accent_color: '#ff8800',
        border_width: 1,
        border_color: '#ffffff',
        border_opacity: 14,
        spacing: 6,
      },
      groups: {},
      items: {},
    },
    floating_dock_width: 688,
  };
}

function build_preset_layout(preset: PresetId, device: DeviceKind): PlayerLayout {
  switch (preset) {
    case 'youtube':
      return build_youtube_preset(device);
    case 'netflix':
      return build_netflix_preset(device);
    case 'vlc':
      return build_vlc_preset(device);
    case 'default':
    default:
      return build_default_preset(device);
  }
}

export {
  ALL_CONTROL_IDS,
  build_preset_layout,
  CONTROL_LABELS,
  PRESET_LABELS,
  PRESET_META,
};
