import { beforeEach, describe, expect, it } from 'vitest';
import { appearance_css_vars, apply_surface_preset, resolve_group_appearance, resolve_item_appearance } from './appearance';
import { can_redo, can_undo, create_history, push_history, redo_history, undo_history } from './history';
import {
  find_control,
  hidden_controls,
  is_control_visible,
  merge_groups,
  move_control_to_group,
  reorder_control,
  reset_group_appearance,
  reset_item_appearance,
  restore_all_controls,
  set_control_scale,
  set_control_visible,
  set_global_appearance,
  set_group_appearance,
  set_group_free_position,
  set_item_appearance,
  set_timeline_placement,
  split_control_into_group,
} from './operations';
import { ALL_CONTROL_IDS, build_preset_layout } from './presets';
import {
  delete_named_layout,
  get_layout_store,
  reload_layout_store,
  reset_device_layout,
  save_named_layout,
  set_active_layout,
  STORAGE_KEY,
} from './store';
import { parse_layout_import, serialize_layout_export } from './validate';

function install_storage() {
  const map = new Map<string, string>();
  const storage = {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => { map.set(key, value); },
    removeItem: (key: string) => { map.delete(key); },
    clear: () => { map.clear(); },
  };
  Object.defineProperty(globalThis, 'localStorage', { value: storage, configurable: true });
  return storage;
}

describe('player layout presets and operations', () => {
  it('builds complete valid presets for desktop, mobile, and tv', () => {
    for (const preset of ['default', 'youtube', 'netflix', 'vlc'] as const) {
      for (const device of ['desktop', 'mobile', 'tv'] as const) {
        const layout = build_preset_layout(preset, device);
        const ids = layout.groups.flatMap(group => group.items.map(item => item.id));
        expect(new Set(ids).size).toBe(ALL_CONTROL_IDS.length);
        for (const id of ALL_CONTROL_IDS) {
          expect(find_control(layout, id)).not.toBeNull();
        }
      }
    }

    const desktop_v4 = build_preset_layout('default', 'desktop');
    expect(desktop_v4.timeline.placement).toBe('bottom-full');
    expect(is_control_visible(desktop_v4, 'lock')).toBe(false);
    expect(is_control_visible(desktop_v4, 'fullscreen')).toBe(true);

    const mobile_v4 = build_preset_layout('default', 'mobile');
    expect(is_control_visible(mobile_v4, 'lock')).toBe(true);
    expect(is_control_visible(mobile_v4, 'fullscreen')).toBe(false);

    const netflix = build_preset_layout('netflix', 'desktop');
    expect(find_control(netflix, 'title')?.group.zone).toBe('bottom-center');
    expect(netflix.timeline.time_format).toBe('remaining');

    const vlc = build_preset_layout('vlc', 'desktop');
    expect(vlc.groups.some(group => group.zone === 'floating-dock')).toBe(true);
    expect(vlc.timeline.time_format).toBe('split');
  });

  it('resolves three-level appearance inheritance and resets cleanly', () => {
    let layout = build_preset_layout('default', 'desktop');
    layout = set_global_appearance(layout, { radius: 8, bg_opacity: 40, accent_color: '#1faaff' });
    layout = set_group_appearance(layout, 'transport', { ...apply_surface_preset('frosted'), radius: 999 });
    layout = set_item_appearance(layout, 'play', { bg_opacity: 80, icon_color: '#00ffaa' });

    const group_resolved = resolve_group_appearance(layout, 'transport');
    expect(group_resolved.surface).toBe('frosted');
    expect(group_resolved.radius).toBe(999);
    expect(group_resolved.accent_color).toBe('#1faaff');

    const item_resolved = resolve_item_appearance(layout, 'transport', 'play');
    expect(item_resolved.radius).toBe(999);
    expect(item_resolved.bg_opacity).toBe(80);
    expect(item_resolved.icon_color).toBe('#00ffaa');

    const vars = appearance_css_vars(item_resolved);
    expect(vars['--pl-radius']).toBe('999px');
    expect(vars['--pl-ink']).toBe('#00ffaa');
    expect(vars['--pl-bg']).toContain('/ 0.8');

    layout = reset_item_appearance(layout, 'play');
    expect(resolve_item_appearance(layout, 'transport', 'play').bg_opacity).toBe(44);

    layout = reset_group_appearance(layout, 'transport');
    expect(resolve_group_appearance(layout, 'transport').radius).toBe(8);
  });

  it('supports reorder, split, merge, hide/restore, resize, and free clamping', () => {
    let layout = build_preset_layout('default', 'desktop');

    layout = reorder_control(layout, 'settings', -1);
    const utils = layout.groups.find(group => group.id === 'utilities')!;
    const visible_ids = utils.items.filter(item => item.visible).map(item => item.id);
    expect(visible_ids.indexOf('settings')).toBeLessThan(visible_ids.indexOf('episodes'));

    layout = split_control_into_group(layout, 'settings', 'top-center');
    const split_group = find_control(layout, 'settings')!.group;
    expect(split_group.zone).toBe('top-center');
    expect(split_group.items).toHaveLength(1);

    layout = merge_groups(layout, split_group.id, 'utilities');
    expect(find_control(layout, 'settings')?.group.id).toBe('utilities');

    layout = move_control_to_group(layout, 'party', 'utilities', 0);
    expect(find_control(layout, 'party')?.group.id).toBe('utilities');
    expect(find_control(layout, 'party')?.index).toBe(0);

    layout = set_control_visible(layout, 'settings', false);
    expect(hidden_controls(layout)).toContain('settings');
    layout = restore_all_controls(layout);
    expect(hidden_controls(layout)).toHaveLength(0);

    layout = set_control_scale(layout, 'play', 5);
    expect(find_control(layout, 'play')?.item.scale).toBe(1.5);

    layout = set_group_free_position(layout, 'transport', { x: -2, y: 5 });
    const pos = layout.groups.find(group => group.id === 'transport')!.free!;
    expect(pos.x).toBeGreaterThanOrEqual(0.03);
    expect(pos.y).toBeLessThanOrEqual(0.95);

    layout = set_timeline_placement(layout, 'right-vertical');
    expect(layout.timeline.placement).toBe('right-vertical');
  });

  it('tracks undo and redo history and drops future branch on new edit', () => {
    const base = build_preset_layout('default', 'desktop');
    let stack = create_history(base);
    expect(can_undo(stack)).toBe(false);

    const step1 = set_timeline_placement(base, 'top-full');
    const step2 = set_timeline_placement(step1, 'left-vertical');
    stack = push_history(stack, step1);
    stack = push_history(stack, step2);
    expect(stack.present.timeline.placement).toBe('left-vertical');

    stack = undo_history(stack);
    expect(stack.present.timeline.placement).toBe('top-full');
    expect(can_redo(stack)).toBe(true);

    stack = redo_history(stack);
    expect(stack.present.timeline.placement).toBe('left-vertical');

    stack = undo_history(stack);
    const branched = set_timeline_placement(stack.present, 'bottom-inline');
    stack = push_history(stack, branched);
    expect(can_redo(stack)).toBe(false);
    expect(stack.present.timeline.placement).toBe('bottom-inline');
  });

  it('validates layout import and export strictly', () => {
    const custom = set_timeline_placement(build_preset_layout('youtube', 'desktop'), 'bottom-inline');
    const exported = serialize_layout_export(custom, 'My YouTube Inline');
    const imported = parse_layout_import(exported, 'desktop');
    expect(imported.ok).toBe(true);
    if (imported.ok) {
      expect(imported.name).toBe('My YouTube Inline');
      expect(imported.layout.preset).toBe('youtube');
      expect(imported.layout.timeline.placement).toBe('bottom-inline');
    }

    expect(parse_layout_import('{bad json').ok).toBe(false);
    expect(parse_layout_import(JSON.stringify({ schema: 'watchit.player_layout', version: 99, layout: custom })).ok).toBe(false);
    expect(parse_layout_import(JSON.stringify({ ...custom, version: 2 })).ok).toBe(false);
    expect(parse_layout_import(JSON.stringify({
      ...custom,
      groups: [{ id: 'g1', label: 'G1', zone: 'unknown-zone', items: [{ id: 'play', visible: true, scale: 1 }], scale: 1, pill: true }],
    })).ok).toBe(false);
    expect(parse_layout_import(JSON.stringify({
      ...custom,
      groups: [{ id: 'g1', label: 'G1', zone: 'bottom-left', items: [{ id: 'made_up', visible: true, scale: 1 }], scale: 1, pill: true }],
    })).ok).toBe(false);
    expect(parse_layout_import(JSON.stringify({
      ...custom,
      timeline: { ...custom.timeline, placement: 'sideways' },
    })).ok).toBe(false);
  });

  describe('per-device persistence store', () => {
    beforeEach(() => {
      install_storage();
      reload_layout_store();
    });

    it('persists desktop, mobile, and tv layouts independently with named presets', () => {
      const desktop_vlc = build_preset_layout('vlc', 'desktop');
      const mobile_rail = set_timeline_placement(build_preset_layout('default', 'mobile'), 'right-vertical');
      const tv_netflix = build_preset_layout('netflix', 'tv');

      set_active_layout('desktop', desktop_vlc);
      set_active_layout('mobile', mobile_rail);
      set_active_layout('tv', tv_netflix);

      const saved = save_named_layout('mobile', 'Thumb Right', mobile_rail);
      expect(get_layout_store().mobile.saved).toHaveLength(1);
      expect(localStorage.getItem(STORAGE_KEY)).toContain('Thumb Right');

      reload_layout_store();
      const reloaded = get_layout_store();
      expect(reloaded.desktop.active.preset).toBe('vlc');
      expect(reloaded.mobile.active.timeline.placement).toBe('right-vertical');
      expect(reloaded.tv.active.preset).toBe('netflix');
      expect(reloaded.mobile.saved[0]?.name).toBe('Thumb Right');

      delete_named_layout('mobile', saved.id);
      expect(get_layout_store().mobile.saved).toHaveLength(0);

      reset_device_layout('desktop', 'default');
      expect(get_layout_store().desktop.active.preset).toBe('default');
    });
  });
});
