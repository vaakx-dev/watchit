import { beforeEach, describe, expect, it } from 'vitest';
import { appearance_css_vars, appearances_equal, apply_surface_preset, resolve_group_appearance, resolve_item_appearance, resolve_timeline_appearance } from './appearance';
import { detect_timeline_drop } from './editor_drag';
import { can_redo, can_undo, create_history, push_history, redo_history, undo_history } from './history';
import {
  find_control,
  hidden_controls,
  is_control_visible,
  MAX_FLOATING_DOCK_WIDTH,
  merge_groups,
  MIN_FLOATING_DOCK_WIDTH,
  move_control_to_group,
  reorder_control,
  reset_group_appearance,
  reset_item_appearance,
  reset_timeline_appearance,
  restore_all_controls,
  set_control_scale,
  set_control_visible,
  set_floating_dock_width,
  set_global_appearance,
  set_group_appearance,
  set_group_free_position,
  set_group_pill,
  set_item_appearance,
  set_timeline_appearance,
  set_timeline_placement,
  split_control_into_group,
} from './operations';
import { ALL_CONTROL_IDS, build_preset_layout } from './presets';
import {
  delete_named_layout,
  find_named_layout,
  get_layout_store,
  reload_layout_store,
  rename_named_layout,
  reset_device_layout,
  resolve_device_kind,
  save_named_layout,
  set_active_layout,
  STORAGE_KEY,
  try_save_named_layout,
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
    expect(is_control_visible(desktop_v4, 'pin')).toBe(true);
    expect(is_control_visible(desktop_v4, 'fullscreen')).toBe(true);

    const mobile_v4 = build_preset_layout('default', 'mobile');
    expect(is_control_visible(mobile_v4, 'lock')).toBe(true);
    expect(is_control_visible(mobile_v4, 'pin')).toBe(false);
    expect(is_control_visible(mobile_v4, 'fullscreen')).toBe(true);
    for (const preset of ['default', 'youtube', 'netflix', 'vlc'] as const) {
      expect(is_control_visible(build_preset_layout(preset, 'mobile'), 'fullscreen')).toBe(true);
    }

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

  it('prunes orphan group overrides on move/split and copies overrides when splitting', () => {
    let layout = build_preset_layout('default', 'desktop');
    layout = set_group_appearance(layout, 'utilities', { radius: 18, bg_opacity: 70 });
    layout = split_control_into_group(layout, 'settings', 'top-center');
    const split_group = find_control(layout, 'settings')!.group;
    expect(layout.appearance.groups[split_group.id]).toEqual({ radius: 18, bg_opacity: 70 });
    expect(layout.appearance.groups.utilities).toEqual({ radius: 18, bg_opacity: 70 });

    const single_id = split_group.id;
    layout = split_control_into_group(layout, 'settings', 'left-rail');
    const moved_split = find_control(layout, 'settings')!.group;
    expect(layout.appearance.groups[moved_split.id]).toEqual({ radius: 18, bg_opacity: 70 });
    expect(layout.appearance.groups[single_id]).toBeUndefined();

    layout = move_control_to_group(layout, 'settings', 'utilities');
    expect(layout.appearance.groups[moved_split.id]).toBeUndefined();
    expect(layout.appearance.groups.utilities).toEqual({ radius: 18, bg_opacity: 70 });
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

    const long_id = 'custom_group_identifier_that_exceeds_forty_eight_characters_long';
    const expected_long_id = long_id.slice(0, 48);
    const trimmed_and_timeline = parse_layout_import(JSON.stringify({
      ...custom,
      groups: [
        { ...custom.groups[0], id: '  top_nav  ' },
        { ...custom.groups[1], id: long_id },
        { id: 'empty_orphan', label: 'Empty', zone: 'top-center', items: [], scale: 1, pill: true },
        ...custom.groups.slice(2),
      ],
      appearance: {
        ...custom.appearance,
        groups: {
          '  top_nav  ': { radius: 14 },
          [long_id]: { bg_opacity: 65 },
          empty_orphan: { radius: 22 },
        },
        timeline: { accent_color: '#00cc88', bg_opacity: 55, radius: 12 },
      },
    }), 'desktop');
    expect(trimmed_and_timeline.ok).toBe(true);
    if (trimmed_and_timeline.ok) {
      expect(trimmed_and_timeline.layout.appearance.groups.top_nav).toEqual({ radius: 14 });
      expect(trimmed_and_timeline.layout.appearance.groups[expected_long_id]).toEqual({ bg_opacity: 65 });
      expect(trimmed_and_timeline.layout.appearance.groups.empty_orphan).toBeUndefined();
      const appearance = trimmed_and_timeline.layout.appearance as typeof trimmed_and_timeline.layout.appearance & {
        timeline?: Record<string, unknown>;
      };
      expect(appearance.timeline).toEqual({ accent_color: '#00cc88', bg_opacity: 55, radius: 12 });
    }

    const dup_trimmed = parse_layout_import(JSON.stringify({
      ...custom,
      groups: [
        { ...custom.groups[0], id: ' transport ' },
        { ...custom.groups[1], id: 'transport' },
        ...custom.groups.slice(2),
      ],
    }), 'desktop');
    expect(dup_trimmed.ok).toBe(false);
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

    it('keeps active layout unchanged on named save and supports overwrite confirmation and rename', () => {
      const active_default = build_preset_layout('default', 'desktop');
      const draft_vlc = build_preset_layout('vlc', 'desktop');
      const draft_netflix = build_preset_layout('netflix', 'desktop');

      set_active_layout('desktop', active_default);
      const first = try_save_named_layout('desktop', 'Cinema', draft_vlc);
      expect(first.ok).toBe(true);
      expect(get_layout_store().desktop.active.preset).toBe('default');
      expect(find_named_layout('desktop', '  cinema ')?.layout.preset).toBe('vlc');

      const collision = try_save_named_layout('desktop', 'cinema', draft_netflix);
      expect(collision.ok).toBe(false);
      if (!collision.ok) {
        expect(collision.reason).toBe('exists');
        expect(collision.existing.name).toBe('Cinema');
      }
      expect(find_named_layout('desktop', 'Cinema')?.layout.preset).toBe('vlc');

      const overwritten = try_save_named_layout('desktop', 'cinema', draft_netflix, { overwrite: true });
      expect(overwritten.ok).toBe(true);
      if (overwritten.ok) {
        expect(overwritten.overwritten).toBe(true);
        expect(overwritten.entry.layout.preset).toBe('netflix');
      }
      expect(get_layout_store().desktop.active.preset).toBe('default');

      const copy = save_named_layout('desktop', 'Cinema', draft_vlc, { overwrite: false });
      expect(copy.name).toBe('Cinema (2)');
      expect(get_layout_store().desktop.saved).toHaveLength(2);
      expect(get_layout_store().desktop.active.preset).toBe('default');

      const rename_conflict = rename_named_layout('desktop', copy.id, 'cinema');
      expect(rename_conflict.ok).toBe(false);

      const renamed = rename_named_layout('desktop', copy.id, 'Late Night');
      expect(renamed.ok).toBe(true);
      if (renamed.ok) {
        expect(renamed.entry.name).toBe('Late Night');
      }
      expect(get_layout_store().desktop.active.preset).toBe('default');

      expect(resolve_device_kind({ touch: false, tv: true, android: true })).toBe('tv');
    });

    it('restores Pin on top visibly in top_utils when migrating a saved desktop layout without pin', () => {
      const legacy = build_preset_layout('default', 'desktop');
      legacy.groups = legacy.groups.map(group => ({
        ...group,
        items: group.items.filter(item => item.id !== 'pin'),
      }));
      const imported = parse_layout_import(serialize_layout_export(legacy), 'desktop');
      expect(imported.ok).toBe(true);
      if (imported.ok) {
        const pin = find_control(imported.layout, 'pin');
        expect(pin?.group.id).toBe('top_utils');
        expect(pin?.item.visible).toBe(true);
      }
    });
  });

  it('applies and resets timeline appearance, group pill, and clamped floating dock width', () => {
    const base = build_preset_layout('default', 'desktop');
    const styled = set_timeline_appearance(base, { accent_color: '#00cc88', bg_opacity: 60 });
    expect(resolve_timeline_appearance(styled).accent_color).toBe('#00cc88');
    expect(resolve_timeline_appearance(styled).bg_opacity).toBe(60);

    const reset = reset_timeline_appearance(styled);
    expect(reset.appearance.timeline).toBeUndefined();
    expect(resolve_timeline_appearance(reset)).toEqual(reset.appearance.global);

    const group_id = base.groups[0]!.id;
    const toggled = set_group_pill(base, group_id, !base.groups[0]!.pill);
    expect(toggled.groups[0]!.pill).toBe(!base.groups[0]!.pill);

    expect(set_floating_dock_width(base, 120).floating_dock_width).toBe(MIN_FLOATING_DOCK_WIDTH);
    expect(set_floating_dock_width(base, 4000).floating_dock_width).toBe(MAX_FLOATING_DOCK_WIDTH);
    expect(set_floating_dock_width(base, 720.4).floating_dock_width).toBe(720);

    const upper = { ...base.appearance.global, accent_color: base.appearance.global.accent_color.toUpperCase() };
    expect(appearances_equal(base.appearance.global, upper)).toBe(true);
    expect(appearances_equal(base.appearance.global, { ...upper, blur: upper.blur + 1 })).toBe(false);
  });

  it('classifies timeline drop zones from stage coordinates and snap toggle', () => {
    const rect = { left: 0, top: 0, width: 1000, height: 500 };
    expect(detect_timeline_drop(500, 50, rect, true)).toBe('top-full');
    expect(detect_timeline_drop(80, 250, rect, true)).toBe('left-vertical');
    expect(detect_timeline_drop(920, 250, rect, true)).toBe('right-vertical');
    expect(detect_timeline_drop(500, 440, rect, true)).toBe('bottom-inline');
    expect(detect_timeline_drop(200, 400, rect, true)).toBe('bottom-full');
    expect(detect_timeline_drop(500, 250, rect, true)).toBe('free');
    expect(detect_timeline_drop(500, 50, rect, false)).toBe('free');
  });
});
