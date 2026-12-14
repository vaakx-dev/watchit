import { useCallback, useState } from 'react';
import type { NativeSubtitleStyle } from '../../platform/android_player';
import { read_storage, write_storage } from '../../platform/storage';

type SubtitleSize = 'small' | 'normal' | 'large' | 'xl';
type SubtitleOpacity = 'none' | 'dim' | 'solid';
type SubtitlePosition = 'bottom' | 'raised' | 'high';

interface SubtitleStyle {
  size: SubtitleSize;
  opacity: SubtitleOpacity;
  position: SubtitlePosition;
}

const STORAGE_KEY = 'watchit.subtitle_style';

const DEFAULT_SUBTITLE_STYLE: SubtitleStyle = {
  size: 'normal',
  opacity: 'dim',
  position: 'bottom',
};

const SUBTITLE_SIZES: readonly { value: SubtitleSize; label: string }[] = [
  { value: 'small', label: 'Small' },
  { value: 'normal', label: 'Normal' },
  { value: 'large', label: 'Large' },
  { value: 'xl', label: 'XL' },
];

const SUBTITLE_OPACITIES: readonly { value: SubtitleOpacity; label: string }[] = [
  { value: 'none', label: 'None' },
  { value: 'dim', label: 'Dim' },
  { value: 'solid', label: 'Solid' },
];

const SUBTITLE_POSITIONS: readonly { value: SubtitlePosition; label: string }[] = [
  { value: 'bottom', label: 'Bottom' },
  { value: 'raised', label: 'Raised' },
  { value: 'high', label: 'High' },
];

const CSS_SIZES: Record<SubtitleSize, string> = {
  small: 'clamp(14px, 2.4vh, 24px)',
  normal: 'clamp(18px, 3.2vh, 34px)',
  large: 'clamp(22px, 4.0vh, 44px)',
  xl: 'clamp(26px, 4.8vh, 54px)',
};

const CSS_OPACITIES: Record<SubtitleOpacity, string> = {
  none: 'transparent',
  dim: 'rgb(8 8 8 / .75)',
  solid: 'rgb(0 0 0 / .95)',
};

const CSS_POSITIONS: Record<SubtitlePosition, string> = {
  bottom: '0px',
  raised: '-36px',
  high: '-76px',
};

const MPV_SCALES: Record<SubtitleSize, number> = {
  small: 0.8,
  normal: 1.0,
  large: 1.25,
  xl: 1.5,
};

const MPV_BACK_COLORS: Record<SubtitleOpacity, string> = {
  none: '0/0/0/0',
  dim: '0/0/0/0.65',
  solid: '0/0/0/0.95',
};

const MPV_POSITIONS: Record<SubtitlePosition, number> = {
  bottom: 98,
  raised: 88,
  high: 78,
};

function valid_value<T extends string>(value: unknown, list: readonly { value: T }[], fallback: T): T {
  return typeof value === 'string' && list.some(item => item.value === value) ? value as T : fallback;
}

function read_subtitle_style(): SubtitleStyle {
  try {
    const raw = read_storage(STORAGE_KEY);
    if (!raw) return DEFAULT_SUBTITLE_STYLE;
    const parsed = JSON.parse(raw) as Partial<SubtitleStyle>;
    return {
      size: valid_value(parsed.size, SUBTITLE_SIZES, DEFAULT_SUBTITLE_STYLE.size),
      opacity: valid_value(parsed.opacity, SUBTITLE_OPACITIES, DEFAULT_SUBTITLE_STYLE.opacity),
      position: valid_value(parsed.position, SUBTITLE_POSITIONS, DEFAULT_SUBTITLE_STYLE.position),
    };
  } catch {
    return DEFAULT_SUBTITLE_STYLE;
  }
}

function write_subtitle_style(style: SubtitleStyle) {
  write_storage(STORAGE_KEY, JSON.stringify(style));
}

function subtitle_css_vars(style: SubtitleStyle): Record<string, string> {
  return {
    '--sub-size': CSS_SIZES[style.size],
    '--sub-bg': CSS_OPACITIES[style.opacity],
    '--sub-offset': CSS_POSITIONS[style.position],
  };
}

const NATIVE_BG_OPACITIES: Record<SubtitleOpacity, number> = {
  none: 0,
  dim: 0.65,
  solid: 0.95,
};

const NATIVE_BOTTOM_PADDINGS: Record<SubtitlePosition, number> = {
  bottom: 0.08,
  raised: 0.18,
  high: 0.28,
};

function mpv_subtitle_props(style: SubtitleStyle) {
  return {
    scale: MPV_SCALES[style.size],
    back_color: MPV_BACK_COLORS[style.opacity],
    pos: MPV_POSITIONS[style.position],
  };
}

function native_subtitle_style(style: SubtitleStyle): NativeSubtitleStyle {
  return {
    font_scale: MPV_SCALES[style.size],
    bg_opacity: NATIVE_BG_OPACITIES[style.opacity],
    bottom_padding_fraction: NATIVE_BOTTOM_PADDINGS[style.position],
  };
}

function use_subtitle_style() {
  const [style, set_state] = useState<SubtitleStyle>(read_subtitle_style);

  const update = useCallback((patch: Partial<SubtitleStyle>) => {
    set_state(current => {
      const next = { ...current, ...patch };
      write_subtitle_style(next);
      return next;
    });
  }, []);

  return { style, update };
}

export {
  DEFAULT_SUBTITLE_STYLE,
  mpv_subtitle_props,
  native_subtitle_style,
  read_subtitle_style,
  SUBTITLE_OPACITIES,
  SUBTITLE_POSITIONS,
  SUBTITLE_SIZES,
  subtitle_css_vars,
  use_subtitle_style,
  type SubtitleOpacity,
  type SubtitlePosition,
  type SubtitleSize,
  type SubtitleStyle,
};
