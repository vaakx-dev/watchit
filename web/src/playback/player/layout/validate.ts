import { DEFAULT_APPEARANCE, sanitize_appearance_override } from './appearance';
import { clamp_floating_dock_width, clamp_free_position, clamp_scale } from './operations';
import { ALL_CONTROL_IDS, build_preset_layout } from './presets';
import type {
  AppearanceOverride,
  ControlGroup,
  ControlId,
  ControlItem,
  DeviceKind,
  DockZone,
  ExportBundle,
  PlayerLayout,
  PresetId,
  TimeFormat,
  TimelinePlacement,
} from './types';

const VALID_DEVICES = new Set<DeviceKind>(['desktop', 'mobile', 'tv']);
const VALID_PRESETS = new Set<PresetId>(['default', 'youtube', 'netflix', 'vlc']);
const VALID_ZONES = new Set<DockZone>([
  'top-left',
  'top-center',
  'top-right',
  'left-rail',
  'right-rail',
  'bottom-left',
  'bottom-center',
  'bottom-right',
  'floating-dock',
]);
const VALID_PLACEMENTS = new Set<TimelinePlacement>([
  'bottom-full',
  'bottom-inline',
  'top-full',
  'left-vertical',
  'right-vertical',
  'free',
]);
const VALID_TIME_FORMATS = new Set<TimeFormat>(['elapsed_total', 'remaining', 'split']);
const VALID_CONTROL_IDS = new Set<ControlId>(ALL_CONTROL_IDS);

type ValidationResult =
  | { ok: true; layout: PlayerLayout; name?: string }
  | { ok: false; error: string };

function is_record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function validate_free(raw: unknown): { x: number; y: number } | undefined {
  if (!is_record(raw)) return undefined;
  if (typeof raw.x !== 'number' || typeof raw.y !== 'number') return undefined;
  if (!Number.isFinite(raw.x) || !Number.isFinite(raw.y)) return undefined;
  return clamp_free_position({ x: raw.x, y: raw.y });
}

function validate_layout(raw: unknown, fallback_device: DeviceKind = 'desktop'): ValidationResult {
  if (!is_record(raw)) return { ok: false, error: 'Layout must be a JSON object.' };
  if (raw.version !== 1) return { ok: false, error: 'Unsupported layout version.' };

  const device: DeviceKind = typeof raw.device === 'string' && VALID_DEVICES.has(raw.device as DeviceKind)
    ? raw.device as DeviceKind
    : fallback_device;
  const preset: PresetId = typeof raw.preset === 'string' && VALID_PRESETS.has(raw.preset as PresetId)
    ? raw.preset as PresetId
    : 'default';

  if (!Array.isArray(raw.groups) || raw.groups.length === 0) {
    return { ok: false, error: 'Layout must include at least one control group.' };
  }

  const seen_controls = new Set<ControlId>();
  const seen_group_ids = new Set<string>();
  const active_group_ids = new Set<string>();
  const groups: ControlGroup[] = [];

  for (const entry of raw.groups) {
    if (!is_record(entry)) return { ok: false, error: 'Each control group must be an object.' };
    if (typeof entry.id !== 'string' || !entry.id.trim()) return { ok: false, error: 'Each control group requires a non-empty id.' };
    const normalized_id = entry.id.trim().slice(0, 48);
    if (seen_group_ids.has(normalized_id)) return { ok: false, error: `Duplicate control group id "${normalized_id}".` };
    seen_group_ids.add(normalized_id);

    if (typeof entry.zone !== 'string' || !VALID_ZONES.has(entry.zone as DockZone)) {
      return { ok: false, error: `Invalid dock zone "${String(entry.zone)}".` };
    }
    if (!Array.isArray(entry.items)) {
      return { ok: false, error: `Group "${normalized_id}" must contain an items array.` };
    }

    const items: ControlItem[] = [];
    for (const raw_item of entry.items) {
      if (!is_record(raw_item)) return { ok: false, error: 'Each control item must be an object.' };
      if (typeof raw_item.id !== 'string' || !VALID_CONTROL_IDS.has(raw_item.id as ControlId)) {
        return { ok: false, error: `Unknown control id "${String(raw_item.id)}".` };
      }
      const id = raw_item.id as ControlId;
      if (seen_controls.has(id)) return { ok: false, error: `Duplicate control "${id}" in layout.` };
      seen_controls.add(id);

      const scale = typeof raw_item.scale === 'number' ? clamp_scale(raw_item.scale) : 1;
      const item: ControlItem = {
        id,
        visible: typeof raw_item.visible === 'boolean' ? raw_item.visible : true,
        scale,
      };
      if (typeof raw_item.expanded === 'boolean') item.expanded = raw_item.expanded;
      if (typeof raw_item.time_format === 'string' && VALID_TIME_FORMATS.has(raw_item.time_format as TimeFormat)) {
        item.time_format = raw_item.time_format as TimeFormat;
      }
      items.push(item);
    }

    if (items.length === 0) continue;
    active_group_ids.add(normalized_id);
    const free = validate_free(entry.free);
    groups.push({
      id: normalized_id,
      label: typeof entry.label === 'string' && entry.label.trim() ? entry.label.trim().slice(0, 48) : normalized_id,
      zone: entry.zone as DockZone,
      items,
      scale: typeof entry.scale === 'number' ? clamp_scale(entry.scale) : 1,
      pill: typeof entry.pill === 'boolean' ? entry.pill : true,
      ...(free ? { free } : {}),
    });
  }

  if (groups.length === 0) {
    return { ok: false, error: 'Layout contains no valid controls.' };
  }

  const baseline = build_preset_layout(preset, device);
  const missing = ALL_CONTROL_IDS.filter(id => !seen_controls.has(id));
  const utilities = groups.find(group => group.id === 'utilities') ?? groups[groups.length - 1];
  if (missing.length > 0 && utilities) {
    for (const id of missing) {
      const baseline_group = baseline.groups.find(group => group.items.some(item => item.id === id));
      const baseline_item = baseline_group?.items.find(item => item.id === id);
      const target_group = baseline_group ? (groups.find(group => group.id === baseline_group.id) ?? utilities) : utilities;
      const visible = id === 'pin' ? Boolean(baseline_item?.visible) : false;
      target_group.items.push({ id, visible, scale: 1 });
    }
  }

  if (!is_record(raw.timeline)) {
    return { ok: false, error: 'Layout must include a timeline configuration.' };
  }
  const placement = typeof raw.timeline.placement === 'string' && VALID_PLACEMENTS.has(raw.timeline.placement as TimelinePlacement)
    ? raw.timeline.placement as TimelinePlacement
    : null;
  if (!placement) {
    return { ok: false, error: `Invalid timeline placement "${String(raw.timeline.placement)}".` };
  }
  const time_format = typeof raw.timeline.time_format === 'string' && VALID_TIME_FORMATS.has(raw.timeline.time_format as TimeFormat)
    ? raw.timeline.time_format as TimeFormat
    : baseline.timeline.time_format;
  const timeline_free = placement === 'free' ? (validate_free(raw.timeline.free) ?? { x: 0.5, y: 0.84 }) : undefined;

  const raw_appearance = is_record(raw.appearance) ? raw.appearance : {};
  const global_appearance = {
    ...DEFAULT_APPEARANCE,
    ...sanitize_appearance_override(raw_appearance.global),
  };

  const group_overrides: Record<string, AppearanceOverride> = {};
  if (is_record(raw_appearance.groups)) {
    for (const [key, value] of Object.entries(raw_appearance.groups)) {
      const normalized_key = key.trim().slice(0, 48);
      if (!active_group_ids.has(normalized_key)) continue;
      const sanitized = sanitize_appearance_override(value);
      if (Object.keys(sanitized).length > 0) group_overrides[normalized_key] = sanitized;
    }
  }

  const item_overrides: Partial<Record<ControlId, AppearanceOverride>> = {};
  if (is_record(raw_appearance.items)) {
    for (const [key, value] of Object.entries(raw_appearance.items)) {
      if (!VALID_CONTROL_IDS.has(key as ControlId)) continue;
      const sanitized = sanitize_appearance_override(value);
      if (Object.keys(sanitized).length > 0) item_overrides[key as ControlId] = sanitized;
    }
  }

  const timeline_override = sanitize_appearance_override(raw_appearance.timeline);
  const appearance: PlayerLayout['appearance'] & { timeline?: AppearanceOverride } = {
    global: global_appearance,
    groups: group_overrides,
    items: item_overrides,
    ...(Object.keys(timeline_override).length > 0 ? { timeline: timeline_override } : {}),
  };

  const layout: PlayerLayout = {
    version: 1,
    preset,
    device,
    groups,
    timeline: {
      placement,
      visible: typeof raw.timeline.visible === 'boolean' ? raw.timeline.visible : true,
      scale: typeof raw.timeline.scale === 'number' ? clamp_scale(raw.timeline.scale) : 1,
      time_format,
      ...(timeline_free ? { free: timeline_free } : {}),
      ...(placement === 'free' && (raw.timeline.free_orientation === 'vertical' || raw.timeline.free_orientation === 'horizontal')
        ? { free_orientation: raw.timeline.free_orientation }
        : {}),
    },
    appearance,
    ...(typeof raw.floating_dock_width === 'number' && Number.isFinite(raw.floating_dock_width)
      ? { floating_dock_width: clamp_floating_dock_width(raw.floating_dock_width) }
      : {}),
  };

  return { ok: true, layout };
}

function serialize_layout_export(layout: PlayerLayout, name?: string): string {
  const bundle: ExportBundle = {
    schema: 'watchit.player_layout',
    version: 1,
    ...(name?.trim() ? { name: name.trim() } : {}),
    layout,
  };
  return JSON.stringify(bundle, null, 2);
}

function parse_layout_import(raw_json: string, fallback_device: DeviceKind = 'desktop'): ValidationResult {
  if (!raw_json.trim()) return { ok: false, error: 'Paste or select a JSON layout file.' };
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw_json);
  } catch {
    return { ok: false, error: 'Invalid JSON syntax.' };
  }
  if (!is_record(parsed)) return { ok: false, error: 'Imported data must be a JSON object.' };

  if (parsed.schema === 'watchit.player_layout') {
    if (parsed.version !== 1) return { ok: false, error: 'Unsupported export bundle version.' };
    const result = validate_layout(parsed.layout, fallback_device);
    if (!result.ok) return result;
    const name = typeof parsed.name === 'string' && parsed.name.trim() ? parsed.name.trim().slice(0, 48) : undefined;
    return { ok: true, layout: result.layout, name };
  }

  return validate_layout(parsed, fallback_device);
}

export {
  parse_layout_import,
  serialize_layout_export,
  validate_layout,
  type ValidationResult,
};
