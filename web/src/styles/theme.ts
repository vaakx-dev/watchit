import { useSyncExternalStore } from 'react';

interface AccentPreset {
  id: string;
  label: string;
  hex: string;
}

const DEFAULT_ACCENT = '#1faaff';
const ACCENT_STORAGE_KEY = 'watchit.accent';
const DARK_INK = '#09090b';
const LIGHT_INK = '#ffffff';
const DARK_INK_LUMINANCE = 0.002731744;
const LIGHT_INK_LUMINANCE = 1;

const ACCENT_PRESETS: readonly AccentPreset[] = [
  { id: 'blue', label: 'Blue', hex: '#1faaff' },
  { id: 'cyan', label: 'Cyan', hex: '#06b6d4' },
  { id: 'violet', label: 'Violet', hex: '#8b5cf6' },
  { id: 'rose', label: 'Rose', hex: '#f43f5e' },
  { id: 'amber', label: 'Amber', hex: '#f59e0b' },
  { id: 'emerald', label: 'Emerald', hex: '#22c55e' },
  { id: 'monochrome', label: 'Monochrome', hex: '#f4f4f5' },
];

const listeners = new Set<() => void>();

function normalize_hex(raw: string): string | null {
  const trimmed = raw.trim();
  const short = /^#([0-9a-f]{3})$/i.exec(trimmed);
  if (short) {
    const [red, green, blue] = short[1]!.toLowerCase().split('');
    return `#${red}${red}${green}${green}${blue}${blue}`;
  }
  const full = /^#([0-9a-f]{6})$/i.exec(trimmed);
  if (full) return `#${full[1]!.toLowerCase()}`;
  return null;
}

function linear_channel(channel: number): number {
  const normalized = channel / 255;
  return normalized <= 0.04045
    ? normalized / 12.92
    : Math.pow((normalized + 0.055) / 1.055, 2.4);
}

function relative_luminance(hex: string): number {
  const normalized = normalize_hex(hex) ?? DEFAULT_ACCENT;
  const red = parseInt(normalized.slice(1, 3), 16);
  const green = parseInt(normalized.slice(3, 5), 16);
  const blue = parseInt(normalized.slice(5, 7), 16);
  return 0.2126 * linear_channel(red) + 0.7152 * linear_channel(green) + 0.0722 * linear_channel(blue);
}

function contrast_ratio(first: number, second: number): number {
  const lighter = Math.max(first, second);
  const darker = Math.min(first, second);
  return (lighter + 0.05) / (darker + 0.05);
}

function contrast_ink(hex: string): typeof DARK_INK | typeof LIGHT_INK {
  const luminance = relative_luminance(hex);
  const dark_ratio = contrast_ratio(luminance, DARK_INK_LUMINANCE);
  const light_ratio = contrast_ratio(luminance, LIGHT_INK_LUMINANCE);
  return dark_ratio >= light_ratio ? DARK_INK : LIGHT_INK;
}

function load_stored_accent(): string {
  try {
    const raw = localStorage.getItem(ACCENT_STORAGE_KEY);
    if (!raw) return DEFAULT_ACCENT;
    return normalize_hex(raw) ?? DEFAULT_ACCENT;
  } catch {
    return DEFAULT_ACCENT;
  }
}

function apply_accent(hex: string): string {
  const normalized = normalize_hex(hex) ?? DEFAULT_ACCENT;
  if (typeof document !== 'undefined') {
    const root = document.documentElement.style;
    root.setProperty('--accent', normalized);
    root.setProperty('--on-accent', contrast_ink(normalized));
  }
  return normalized;
}

let current = load_stored_accent();

function notify() {
  for (const listener of listeners) listener();
}

function accent_color(): string {
  return current;
}

function set_accent_color(raw: string): string {
  const normalized = normalize_hex(raw) ?? DEFAULT_ACCENT;
  current = apply_accent(normalized);
  try {
    if (current === DEFAULT_ACCENT) localStorage.removeItem(ACCENT_STORAGE_KEY);
    else localStorage.setItem(ACCENT_STORAGE_KEY, current);
  } catch {
    undefined;
  }
  notify();
  return current;
}

function reset_accent_color(): string {
  return set_accent_color(DEFAULT_ACCENT);
}

function init_accent_theme(): string {
  current = apply_accent(load_stored_accent());
  return current;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

function use_accent_color(): string {
  return useSyncExternalStore(subscribe, accent_color);
}

export {
  ACCENT_PRESETS,
  ACCENT_STORAGE_KEY,
  accent_color,
  apply_accent,
  contrast_ink,
  DARK_INK,
  DEFAULT_ACCENT,
  init_accent_theme,
  LIGHT_INK,
  normalize_hex,
  relative_luminance,
  reset_accent_color,
  set_accent_color,
  use_accent_color,
  type AccentPreset,
};
