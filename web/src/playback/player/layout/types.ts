type DeviceKind = 'desktop' | 'mobile' | 'tv';

type PresetId = 'default' | 'youtube' | 'netflix' | 'vlc';

type SurfaceKind = 'clear' | 'translucent' | 'frosted' | 'opaque';

type DockZone =
  | 'top-left'
  | 'top-center'
  | 'top-right'
  | 'left-rail'
  | 'right-rail'
  | 'bottom-left'
  | 'bottom-center'
  | 'bottom-right'
  | 'floating-dock';

type TimelinePlacement =
  | 'bottom-full'
  | 'bottom-inline'
  | 'top-full'
  | 'left-vertical'
  | 'right-vertical'
  | 'free';

type TimeFormat = 'elapsed_total' | 'remaining' | 'split';

type ControlId =
  | 'back'
  | 'title'
  | 'sources'
  | 'party'
  | 'pin'
  | 'lock'
  | 'play'
  | 'skip_back'
  | 'skip_forward'
  | 'next'
  | 'stop'
  | 'volume'
  | 'time'
  | 'sleep'
  | 'subtitles'
  | 'episodes'
  | 'speed'
  | 'pip'
  | 'settings'
  | 'fullscreen';

interface FreePosition {
  x: number;
  y: number;
}

interface AppearanceStyle {
  surface: SurfaceKind;
  radius: number;
  bg_opacity: number;
  blur: number;
  bg_color: string;
  icon_color: string;
  accent_color: string;
  border_width: number;
  border_color: string;
  border_opacity: number;
  spacing: number;
}

type AppearanceOverride = Partial<AppearanceStyle>;

interface ControlItem {
  id: ControlId;
  visible: boolean;
  scale: number;
  expanded?: boolean;
  time_format?: TimeFormat;
}

interface ControlGroup {
  id: string;
  label: string;
  zone: DockZone;
  items: ControlItem[];
  scale: number;
  free?: FreePosition;
  pill: boolean;
}

interface TimelineConfig {
  placement: TimelinePlacement;
  visible: boolean;
  scale: number;
  time_format: TimeFormat;
  free?: FreePosition;
  free_orientation?: 'horizontal' | 'vertical';
}

interface PlayerLayout {
  version: 1;
  preset: PresetId;
  device: DeviceKind;
  groups: ControlGroup[];
  timeline: TimelineConfig;
  appearance: {
    global: AppearanceStyle;
    groups: Record<string, AppearanceOverride>;
    items: Partial<Record<ControlId, AppearanceOverride>>;
    timeline?: AppearanceOverride;
  };
  floating_dock_width?: number;
}

interface SavedLayout {
  id: string;
  name: string;
  device: DeviceKind;
  updated_at: number;
  layout: PlayerLayout;
}

interface DeviceLayoutState {
  active: PlayerLayout;
  saved: SavedLayout[];
}

type LayoutStoreState = Record<DeviceKind, DeviceLayoutState>;

interface ExportBundle {
  schema: 'watchit.player_layout';
  version: 1;
  name?: string;
  layout: PlayerLayout;
}

export type {
  AppearanceOverride,
  AppearanceStyle,
  ControlGroup,
  ControlId,
  ControlItem,
  DeviceKind,
  DeviceLayoutState,
  DockZone,
  ExportBundle,
  FreePosition,
  LayoutStoreState,
  PlayerLayout,
  PresetId,
  SavedLayout,
  SurfaceKind,
  TimeFormat,
  TimelineConfig,
  TimelinePlacement,
};
