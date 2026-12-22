import type { AppearanceOverride, AppearanceStyle, ControlId, PlayerLayout, SurfaceKind } from './types';

const APPEARANCE_LIMITS = {
  radius: { min: 0, max: 48, pill: 999 },
  bg_opacity: { min: 0, max: 100 },
  blur: { min: 0, max: 28 },
  border_width: { min: 0, max: 4 },
  border_opacity: { min: 0, max: 100 },
  spacing: { min: 0, max: 20 },
} as const;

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
  const alpha = clamp_number(opacity_percent, APPEARANCE_LIMITS.bg_opacity.min, APPEARANCE_LIMITS.bg_opacity.max) / 100;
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

function resolve_timeline_appearance(layout: PlayerLayout): AppearanceStyle {
  return {
    ...layout.appearance.global,
    ...layout.appearance.timeline,
  };
}

function has_override(override: AppearanceOverride | undefined): boolean {
  return override !== undefined && Object.keys(override).length > 0;
}

function appearances_equal(left: AppearanceStyle, right: AppearanceStyle): boolean {
  return left.surface === right.surface
    && left.radius === right.radius
    && left.bg_opacity === right.bg_opacity
    && left.blur === right.blur
    && left.bg_color.toLowerCase() === right.bg_color.toLowerCase()
    && left.icon_color.toLowerCase() === right.icon_color.toLowerCase()
    && left.accent_color.toLowerCase() === right.accent_color.toLowerCase()
    && left.border_width === right.border_width
    && left.border_color.toLowerCase() === right.border_color.toLowerCase()
    && left.border_opacity === right.border_opacity
    && left.spacing === right.spacing;
}

function appearance_css_vars(style: AppearanceStyle): Record<string, string> {
  const bg = style.surface === 'clear' && style.bg_opacity === 0
    ? 'transparent'
    : rgba_string(style.bg_color, style.bg_opacity);
  const blur_px = clamp_number(style.blur, APPEARANCE_LIMITS.blur.min, APPEARANCE_LIMITS.blur.max);
  const blur = blur_px > 0
    ? (style.surface === 'frosted'
      ? `blur(${blur_px}px) brightness(1.18) saturate(1.45)`
      : `blur(${blur_px}px) brightness(1.16) saturate(1.25)`)
    : 'none';
  const clamped_radius = clamp_number(style.radius, APPEARANCE_LIMITS.radius.min, APPEARANCE_LIMITS.radius.max);
  const pill_radius = `${APPEARANCE_LIMITS.radius.pill}px`;
  const radius = style.radius >= APPEARANCE_LIMITS.radius.pill ? pill_radius : `${clamped_radius}px`;
  const inner_radius = style.radius >= APPEARANCE_LIMITS.radius.pill ? pill_radius : `${Math.max(0, clamped_radius - 2)}px`;
  const border_px = clamp_number(style.border_width, APPEARANCE_LIMITS.border_width.min, APPEARANCE_LIMITS.border_width.max);
  const border = border_px > 0 && style.border_opacity > 0
    ? `${border_px}px solid ${rgba_string(style.border_color, style.border_opacity)}`
    : 'none';
  const shadow = style.surface === 'clear' && style.bg_opacity === 0 && border_px === 0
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
    '--pl-gap': `${clamp_number(style.spacing, APPEARANCE_LIMITS.spacing.min, APPEARANCE_LIMITS.spacing.max)}px`,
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
    result.radius = input.radius >= APPEARANCE_LIMITS.radius.pill
      ? APPEARANCE_LIMITS.radius.pill
      : Math.round(clamp_number(input.radius, APPEARANCE_LIMITS.radius.min, APPEARANCE_LIMITS.radius.max));
  }
  if (typeof input.bg_opacity === 'number' && Number.isFinite(input.bg_opacity)) {
    result.bg_opacity = Math.round(clamp_number(input.bg_opacity, APPEARANCE_LIMITS.bg_opacity.min, APPEARANCE_LIMITS.bg_opacity.max));
  }
  if (typeof input.blur === 'number' && Number.isFinite(input.blur)) {
    result.blur = Math.round(clamp_number(input.blur, APPEARANCE_LIMITS.blur.min, APPEARANCE_LIMITS.blur.max));
  }
  if (is_hex_color(input.bg_color)) result.bg_color = input.bg_color;
  if (is_hex_color(input.icon_color)) result.icon_color = input.icon_color;
  if (is_hex_color(input.accent_color)) result.accent_color = input.accent_color;
  if (typeof input.border_width === 'number' && Number.isFinite(input.border_width)) {
    result.border_width = Math.round(clamp_number(input.border_width, APPEARANCE_LIMITS.border_width.min, APPEARANCE_LIMITS.border_width.max));
  }
  if (is_hex_color(input.border_color)) result.border_color = input.border_color;
  if (typeof input.border_opacity === 'number' && Number.isFinite(input.border_opacity)) {
    result.border_opacity = Math.round(clamp_number(input.border_opacity, APPEARANCE_LIMITS.border_opacity.min, APPEARANCE_LIMITS.border_opacity.max));
  }
  if (typeof input.spacing === 'number' && Number.isFinite(input.spacing)) {
    result.spacing = Math.round(clamp_number(input.spacing, APPEARANCE_LIMITS.spacing.min, APPEARANCE_LIMITS.spacing.max));
  }
  return result;
}

export {
  appearance_css_vars,
  APPEARANCE_LIMITS,
  appearances_equal,
  apply_surface_preset,
  clamp_number,
  DEFAULT_APPEARANCE,
  has_override,
  is_hex_color,
  resolve_group_appearance,
  resolve_item_appearance,
  resolve_timeline_appearance,
  rgba_string,
  sanitize_appearance_override,
  SURFACE_DEFAULTS,
};
