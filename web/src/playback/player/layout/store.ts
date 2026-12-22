import { useSyncExternalStore } from 'react';
import { read_storage, write_storage } from '../../../platform/storage';
import { build_preset_layout } from './presets';
import type { DeviceKind, LayoutStoreState, PlayerLayout, PresetId, SavedLayout } from './types';
import { validate_layout } from './validate';

const STORAGE_KEY = 'watchit.player_layout.v1';
const DEVICES: readonly DeviceKind[] = ['desktop', 'mobile', 'tv'];
const listeners = new Set<() => void>();

function default_store(): LayoutStoreState {
  return {
    desktop: { active: build_preset_layout('default', 'desktop'), saved: [] },
    mobile: { active: build_preset_layout('default', 'mobile'), saved: [] },
    tv: { active: build_preset_layout('default', 'tv'), saved: [] },
  };
}

function load_store(): LayoutStoreState {
  const fallback = default_store();
  try {
    const raw = read_storage(STORAGE_KEY);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Partial<Record<DeviceKind, { active?: unknown; saved?: unknown }>>;
    const state = default_store();
    for (const device of DEVICES) {
      const entry = parsed?.[device];
      if (!entry || typeof entry !== 'object') continue;
      const active_result = validate_layout(entry.active, device);
      if (active_result.ok) {
        state[device].active = { ...active_result.layout, device };
      }
      if (Array.isArray(entry.saved)) {
        const saved: SavedLayout[] = [];
        for (const candidate of entry.saved) {
          if (!candidate || typeof candidate !== 'object') continue;
          const record = candidate as Record<string, unknown>;
          if (typeof record.id !== 'string' || typeof record.name !== 'string') continue;
          const validated = validate_layout(record.layout, device);
          if (!validated.ok) continue;
          saved.push({
            id: record.id.slice(0, 64),
            name: record.name.trim().slice(0, 48) || 'Untitled layout',
            device,
            updated_at: typeof record.updated_at === 'number' ? record.updated_at : Date.now(),
            layout: { ...validated.layout, device },
          });
        }
        state[device].saved = saved;
      }
    }
    return state;
  } catch {
    return fallback;
  }
}

let current_state: LayoutStoreState = load_store();

function commit(next: LayoutStoreState) {
  current_state = next;
  write_storage(STORAGE_KEY, JSON.stringify(current_state));
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

function get_layout_store(): LayoutStoreState {
  return current_state;
}

function reload_layout_store() {
  current_state = load_store();
  for (const listener of listeners) listener();
}

function set_active_layout(device: DeviceKind, layout: PlayerLayout) {
  const normalized: PlayerLayout = { ...layout, device };
  commit({
    ...current_state,
    [device]: {
      ...current_state[device],
      active: normalized,
    },
  });
}

function reset_device_layout(device: DeviceKind, preset: PresetId = 'default') {
  set_active_layout(device, build_preset_layout(preset, device));
}

interface SaveNamedLayoutOptions {
  overwrite?: boolean;
}

type SaveNamedLayoutResult =
  | { ok: true; entry: SavedLayout; overwritten: boolean }
  | { ok: false; reason: 'exists'; existing: SavedLayout };

type RenameNamedLayoutResult =
  | { ok: true; entry: SavedLayout }
  | { ok: false; reason: 'not_found' }
  | { ok: false; reason: 'exists'; existing: SavedLayout };

function normalize_layout_name(name: string): string {
  return name.trim().slice(0, 48) || 'Custom layout';
}

function find_named_layout(device: DeviceKind, name: string): SavedLayout | null {
  const target = normalize_layout_name(name).toLowerCase();
  return current_state[device].saved.find(item => item.name.toLowerCase() === target) ?? null;
}

function unique_layout_name(device: DeviceKind, name: string): string {
  const base = normalize_layout_name(name);
  if (!find_named_layout(device, base)) return base;
  let counter = 2;
  while (counter < 1000) {
    const suffix = ` (${counter})`;
    const candidate = `${base.slice(0, Math.max(1, 48 - suffix.length))}${suffix}`;
    if (!find_named_layout(device, candidate)) return candidate;
    counter += 1;
  }
  return `${base.slice(0, 39)} ${Date.now().toString(36).slice(-8)}`;
}

function write_named_layout(device: DeviceKind, clean_name: string, layout: PlayerLayout, existing: SavedLayout | null): SavedLayout {
  const entry: SavedLayout = {
    id: existing?.id ?? `layout_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
    name: clean_name,
    device,
    updated_at: Date.now(),
    layout: { ...layout, device },
  };
  const next_saved = existing
    ? current_state[device].saved.map(item => item.id === existing.id ? entry : item)
    : [entry, ...current_state[device].saved];

  commit({
    ...current_state,
    [device]: {
      ...current_state[device],
      saved: next_saved,
    },
  });
  return entry;
}

function try_save_named_layout(
  device: DeviceKind,
  name: string,
  layout: PlayerLayout,
  options?: SaveNamedLayoutOptions,
): SaveNamedLayoutResult {
  const clean_name = normalize_layout_name(name);
  const existing = find_named_layout(device, clean_name);
  if (existing && !options?.overwrite) {
    return { ok: false, reason: 'exists', existing };
  }
  const entry = write_named_layout(device, clean_name, layout, existing);
  return { ok: true, entry, overwritten: existing !== null };
}

function save_named_layout(
  device: DeviceKind,
  name: string,
  layout: PlayerLayout,
  options?: SaveNamedLayoutOptions,
): SavedLayout {
  if (options?.overwrite === false) {
    const clean_name = unique_layout_name(device, name);
    return write_named_layout(device, clean_name, layout, null);
  }
  const clean_name = normalize_layout_name(name);
  const existing = find_named_layout(device, clean_name);
  return write_named_layout(device, clean_name, layout, existing);
}

function rename_named_layout(
  device: DeviceKind,
  id: string,
  name: string,
  options?: SaveNamedLayoutOptions,
): RenameNamedLayoutResult {
  const target = current_state[device].saved.find(item => item.id === id);
  if (!target) return { ok: false, reason: 'not_found' };

  const clean_name = normalize_layout_name(name);
  const existing = current_state[device].saved.find(
    item => item.id !== id && item.name.toLowerCase() === clean_name.toLowerCase(),
  ) ?? null;
  if (existing && !options?.overwrite) {
    return { ok: false, reason: 'exists', existing };
  }

  const entry: SavedLayout = {
    ...target,
    name: clean_name,
    updated_at: Date.now(),
  };
  const next_saved = current_state[device].saved
    .filter(item => !existing || item.id !== existing.id)
    .map(item => item.id === id ? entry : item);

  commit({
    ...current_state,
    [device]: {
      ...current_state[device],
      saved: next_saved,
    },
  });
  return { ok: true, entry };
}

function delete_named_layout(device: DeviceKind, id: string) {
  commit({
    ...current_state,
    [device]: {
      ...current_state[device],
      saved: current_state[device].saved.filter(item => item.id !== id),
    },
  });
}

function resolve_device_kind(input: { touch: boolean; tv: boolean; android: boolean }): DeviceKind {
  if (input.tv) return 'tv';
  if (input.android || input.touch) return 'mobile';
  return 'desktop';
}

function use_device_layout(device: DeviceKind) {
  const store = useSyncExternalStore(subscribe, get_layout_store);
  return store[device];
}

export {
  delete_named_layout,
  find_named_layout,
  get_layout_store,
  normalize_layout_name,
  reload_layout_store,
  rename_named_layout,
  reset_device_layout,
  resolve_device_kind,
  save_named_layout,
  set_active_layout,
  STORAGE_KEY,
  try_save_named_layout,
  use_device_layout,
  type RenameNamedLayoutResult,
  type SaveNamedLayoutOptions,
  type SaveNamedLayoutResult,
};
