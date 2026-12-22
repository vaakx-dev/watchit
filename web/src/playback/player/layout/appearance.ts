import type { AppearanceOverride, AppearanceStyle, ControlId, PlayerLayout, SurfaceKind } from './types';

const DEFAULT_APPEARANCE: AppearanceStyle = {
  surface: 'translucent',
  radius: 6,
  bg_opacity: 32,
  blur: 8,
  bg_color: '#202020',
  icon_color: '#f2f2f2',
  accent_color: '#f2f2f2',
  border_width: 0,
  border_color: '#ffffff',
  border_opacity: 16,
  spacing: 6,
};

const SURFACE_DEFAULTS: Record<SurfaceKind, Pick<AppearanceStyle, 'surface' | 'bg_opacity' | 'blur'>> = {
  clear: { surface: 'clear', bg_opacity: 0, blur: 0 },
  translucent: { surface: 'translucent', bg_opacity: 32, blur: 8 },
  frosted: { surface: 'frosted', bg_opacity: 44, blur: 18 },
  opaque: { surface: 'opaque', bg_opacity: 94, blur: 0 },
};

const HEX_COLOR_RE = /^#[0-9a-fA-F]{6}$/;

function clamp_number(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  return Math.min(Math.max(value, min), max);
}

function is_hex_color(value: unknown): value is string {
  return typeof value === 'string' && HEX_COLOR_RE.test(value);
}

function hex_to_rgb(hex: string): [number, number, number] {
  const clean = is_hex_color(hex) ? hex : '#202020';
  return [
    parseInt(clean.slice(1, 3), 16),
    parseInt(clean.slice(3, 5), 16),
    parseInt(clean.slice(5, 7), 16),
  ];
}

function rgba_string(hex: string, opacity_percent: number): string {
  const [r, g, b] = hex_to_rgb(hex);
  const alpha = clamp_number(opacity_percent, 0, 100) / 100;
  return `rgb(${r} ${g} ${b} / ${Number(alpha.toFixed(3))})`;
}

function apply_surface_preset(surface: SurfaceKind): Partial<AppearanceStyle> {
  return { ...SURFACE_DEFAULTS[surface] };
}

function resolve_group_appearance(layout: PlayerLayout, group_id: string): AppearanceStyle {
  return {
    ...layout.appearance.global,
    ...layout.appearance.groups[group_id],
  };
}

function resolve_item_appearance(layout: PlayerLayout, group_id: string, item_id: ControlId): AppearanceStyle {
  return {
    ...layout.appearance.global,
    ...layout.appearance.groups[group_id],
    ...layout.appearance.items[item_id],
  };
}

function has_override(override: AppearanceOverride | undefined): boolean {
  return override !== undefined && Object.keys(override).length > 0;
}

function appearance_css_vars(style: AppearanceStyle): Record<string, string> {
  const bg = style.surface === 'clear' && style.bg_opacity === 0
    ? 'transparent'
    : rgba_string(style.bg_color, style.bg_opacity);
  const blur = style.blur > 0
    ? (style.surface === 'frosted'
      ? `blur(${style.blur}px) brightness(1.18) saturate(1.45)`
      : `blur(${style.blur}px) brightness(1.16) saturate(1.25)`)
    : 'none';
  const radius = style.radius >= 999 ? '999px' : `${clamp_number(style.radius, 0, 48)}px`;
  const inner_radius = style.radius >= 999 ? '999px' : `${Math.max(0, clamp_number(style.radius, 0, 48) - 2)}px`;
  const border = style.border_width > 0 && style.border_opacity > 0
    ? `${clamp_number(style.border_width, 0, 4)}px solid ${rgba_string(style.border_color, style.border_opacity)}`
    : 'none';
  const shadow = style.surface === 'clear' && style.bg_opacity === 0 && style.border_width === 0
    ? 'none'
    : '0 8px 24px rgb(0 0 0 / .24)';

  return {
    '--pl-bg': bg,
    '--pl-blur': blur,
    '--pl-radius': radius,
    '--pl-inner-radius': inner_radius,
    '--pl-ink': style.icon_color,
    '--pl-accent': style.accent_color,
    '--pl-border': border,
    '--pl-shadow': shadow,
    '--pl-gap': `${clamp_number(style.spacing, 0, 20)}px`,
  };
}

function sanitize_appearance_override(raw: unknown): AppearanceOverride {
  if (!raw || typeof raw !== 'object') return {};
  const input = raw as Record<string, unknown>;
  const result: AppearanceOverride = {};

  if (input.surface === 'clear' || input.surface === 'translucent' || input.surface === 'frosted' || input.surface === 'opaque') {
    result.surface = input.surface;
  }
  if (typeof input.radius === 'number' && Number.isFinite(input.radius)) {
    result.radius = input.radius >= 999 ? 999 : Math.round(clamp_number(input.radius, 0, 48));
  }
  if (typeof input.bg_opacity === 'number' && Number.isFinite(input.bg_opacity)) {
    result.bg_opacity = Math.round(clamp_number(input.bg_opacity, 0, 100));
  }
  if (typeof input.blur === 'number' && Number.isFinite(input.blur)) {
    result.blur = Math.round(clamp_number(input.blur, 0, 28));
  }
  if (is_hex_color(input.bg_color)) result.bg_color = input.bg_color;
  if (is_hex_color(input.icon_color)) result.icon_color = input.icon_color;
  if (is_hex_color(input.accent_color)) result.accent_color = input.accent_color;
  if (typeof input.border_width === 'number' && Number.isFinite(input.border_width)) {
    result.border_width = Math.round(clamp_number(input.border_width, 0, 4));
  }
  if (is_hex_color(input.border_color)) result.border_color = input.border_color;
  if (typeof input.border_opacity === 'number' && Number.isFinite(input.border_opacity)) {
    result.border_opacity = Math.round(clamp_number(input.border_opacity, 0, 100));
  }
  if (typeof input.spacing === 'number' && Number.isFinite(input.spacing)) {
    result.spacing = Math.round(clamp_number(input.spacing, 0, 20));
  }
  return result;
}

export {
  appearance_css_vars,
  apply_surface_preset,
  clamp_number,
  DEFAULT_APPEARANCE,
  has_override,
  is_hex_color,
  resolve_group_appearance,
  resolve_item_appearance,
  rgba_string,
  sanitize_appearance_override,
  SURFACE_DEFAULTS,
};
