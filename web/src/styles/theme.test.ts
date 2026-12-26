import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  ACCENT_STORAGE_KEY,
  accent_color,
  contrast_ink,
  DARK_INK,
  DEFAULT_ACCENT,
  init_accent_theme,
  LIGHT_INK,
  normalize_hex,
  reset_accent_color,
  set_accent_color,
} from './theme';

function create_storage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => { map.set(key, value); },
    removeItem: (key: string) => { map.delete(key); },
    clear: () => { map.clear(); },
  };
}

describe('accent theme system', () => {
  const original_storage = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');

  beforeEach(() => {
    Object.defineProperty(globalThis, 'localStorage', {
      value: create_storage(),
      configurable: true,
    });
    reset_accent_color();
  });

  afterEach(() => {
    reset_accent_color();
    if (original_storage) Object.defineProperty(globalThis, 'localStorage', original_storage);
    else delete (globalThis as Record<string, unknown>).localStorage;
  });

  it('normalizes valid 3-digit and 6-digit hex values and rejects invalid input', () => {
    expect(normalize_hex('#ABC')).toBe('#aabbcc');
    expect(normalize_hex('  #8B5CF6  ')).toBe('#8b5cf6');
    expect(normalize_hex('not-a-color')).toBeNull();
    expect(normalize_hex('#12345')).toBeNull();
  });

  it('selects dark or light ink based on WCAG relative luminance contrast', () => {
    expect(contrast_ink('#1faaff')).toBe(DARK_INK);
    expect(contrast_ink('#f4f4f5')).toBe(DARK_INK);
    expect(contrast_ink('#f59e0b')).toBe(DARK_INK);
    expect(contrast_ink('#22c55e')).toBe(DARK_INK);
    expect(contrast_ink('#6d28d9')).toBe(LIGHT_INK);
    expect(contrast_ink('#1e1b4b')).toBe(LIGHT_INK);
  });

  it('persists valid accents, falls back to default on invalid input, and resets cleanly', () => {
    expect(set_accent_color('#8B5CF6')).toBe('#8b5cf6');
    expect(localStorage.getItem(ACCENT_STORAGE_KEY)).toBe('#8b5cf6');
    expect(accent_color()).toBe('#8b5cf6');

    expect(init_accent_theme()).toBe('#8b5cf6');

    localStorage.setItem(ACCENT_STORAGE_KEY, 'rgb(0,0,0)');
    expect(init_accent_theme()).toBe(DEFAULT_ACCENT);

    expect(set_accent_color('invalid')).toBe(DEFAULT_ACCENT);
    expect(localStorage.getItem(ACCENT_STORAGE_KEY)).toBeNull();

    set_accent_color('#f43f5e');
    expect(reset_accent_color()).toBe(DEFAULT_ACCENT);
    expect(localStorage.getItem(ACCENT_STORAGE_KEY)).toBeNull();
  });

  it('syncs accent changes across tabs via storage events', () => {
    const listeners = new Map<string, Array<(event: { key: string | null; newValue: string | null }) => void>>();
    const original_window = Object.getOwnPropertyDescriptor(globalThis, 'window');
    Object.defineProperty(globalThis, 'window', {
      value: {
        addEventListener: (type: string, listener: (event: { key: string | null; newValue: string | null }) => void) => {
          const list = listeners.get(type) ?? [];
          list.push(listener);
          listeners.set(type, list);
        },
      },
      configurable: true,
    });
    try {
      init_accent_theme();
      const handlers = listeners.get('storage') ?? [];
      expect(handlers.length).toBeGreaterThan(0);

      for (const handler of handlers) handler({ key: ACCENT_STORAGE_KEY, newValue: '#f43f5e' });
      expect(accent_color()).toBe('#f43f5e');

      for (const handler of handlers) handler({ key: 'unrelated.key', newValue: '#000000' });
      expect(accent_color()).toBe('#f43f5e');

      for (const handler of handlers) handler({ key: ACCENT_STORAGE_KEY, newValue: null });
      expect(accent_color()).toBe(DEFAULT_ACCENT);
    } finally {
      if (original_window) Object.defineProperty(globalThis, 'window', original_window);
      else delete (globalThis as Record<string, unknown>).window;
    }
  });
});
