import { useCallback, useEffect, useRef, useState, type ChangeEvent, type PointerEvent as ReactPointerEvent } from 'react';
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Copy,
  Download,
  Eye,
  EyeOff,
  FolderOpen,
  Grid2x2,
  Layers,
  Magnet,
  Palette,
  Redo2,
  RotateCcw,
  Save,
  Sliders,
  SplitSquareHorizontal,
  Trash2,
  Undo2,
  Upload,
  X,
} from 'lucide-react';
import {
  apply_surface_preset,
  has_override,
  resolve_group_appearance,
  resolve_item_appearance,
} from './appearance';
import type { EditorTarget } from './custom_overlay';
import { can_redo, can_undo, create_history, push_history, redo_history, undo_history, type HistoryStack } from './history';
import {
  clear_group_free_position,
  find_control,
  hidden_controls,
  merge_groups,
  move_control_to_group,
  reorder_control,
  reset_group_appearance,
  reset_item_appearance,
  restore_all_controls,
  set_control_expanded,
  set_control_scale,
  set_control_visible,
  set_global_appearance,
  set_group_appearance,
  set_group_free_position,
  set_group_scale,
  set_group_zone,
  set_item_appearance,
  set_timeline_free_orientation,
  set_timeline_placement,
  set_timeline_scale,
  set_timeline_time_format,
  set_timeline_visible,
  split_control_into_group,
} from './operations';
import { build_preset_layout, CONTROL_LABELS, PRESET_META } from './presets';
import { delete_named_layout, save_named_layout, use_device_layout } from './store';
import type {
  AppearanceOverride,
  AppearanceStyle,
  ControlId,
  DeviceKind,
  DockZone,
  PlayerLayout,
  PresetId,
  SurfaceKind,
  TimeFormat,
  TimelinePlacement,
} from './types';
import { parse_layout_import, serialize_layout_export } from './validate';

type DragPayload =
  | { kind: 'item'; group_id: string; item_id: ControlId }
  | { kind: 'group'; group_id: string }
  | { kind: 'timeline' };

type ActivePopover = 'presets' | 'hidden' | 'saved' | null;
type InspectorTab = 'layout' | 'appearance';

interface DragState {
  payload: DragPayload;
  label: string;
  start_x: number;
  start_y: number;
  x: number;
  y: number;
  moved: boolean;
}

interface LayoutEditorProps {
  device: DeviceKind;
  initial_layout: PlayerLayout;
  touch: boolean;
  stage_ref: React.RefObject<HTMLDivElement | null>;
  on_change_device: (device: DeviceKind) => void;
  on_live_layout: (layout: PlayerLayout) => void;
  on_preview_change: (previewing: boolean) => void;
  on_done: (layout: PlayerLayout) => void;
  on_cancel: () => void;
  selected: EditorTarget;
  on_select: (target: EditorTarget) => void;
  on_drag_meta: (meta: { dragging_id: string | null; hover_zone: DockZone | TimelinePlacement | null; hover_group_id: string | null }) => void;
  drag_trigger_ref: React.MutableRefObject<((event: ReactPointerEvent, payload: DragPayload) => void) | null>;
}

const DOCK_ZONES: readonly { value: DockZone; label: string }[] = [
  { value: 'top-left', label: 'Top left' },
  { value: 'top-center', label: 'Top center' },
  { value: 'top-right', label: 'Top right' },
  { value: 'left-rail', label: 'Left rail' },
  { value: 'right-rail', label: 'Right rail' },
  { value: 'bottom-left', label: 'Bottom left' },
  { value: 'bottom-center', label: 'Bottom center' },
  { value: 'bottom-right', label: 'Bottom right' },
  { value: 'floating-dock', label: 'Floating dock' },
];

const TIMELINE_PLACEMENTS: readonly { value: TimelinePlacement; label: string }[] = [
  { value: 'bottom-full', label: 'Bottom' },
  { value: 'bottom-inline', label: 'Inline' },
  { value: 'top-full', label: 'Top' },
  { value: 'left-vertical', label: 'Left rail' },
  { value: 'right-vertical', label: 'Right rail' },
  { value: 'free', label: 'Free' },
];

const SURFACES: readonly { value: SurfaceKind; label: string }[] = [
  { value: 'clear', label: 'Clear' },
  { value: 'translucent', label: 'Translucent' },
  { value: 'frosted', label: 'Frosted' },
  { value: 'opaque', label: 'Opaque' },
];

const ACCENT_SWATCHES = ['#f2f2f2', '#1faaff', '#ff0033', '#e50914', '#ff8800', '#22c55e', '#a855f7'];
const DEVICES: readonly { value: DeviceKind; label: string }[] = [
  { value: 'desktop', label: 'Desktop' },
  { value: 'mobile', label: 'Mobile' },
  { value: 'tv', label: 'TV' },
];

function payload_id(payload: DragPayload): string {
  if (payload.kind === 'timeline') return 'timeline';
  if (payload.kind === 'group') return `group:${payload.group_id}`;
  return `item:${payload.item_id}`;
}

function payload_label(layout: PlayerLayout, payload: DragPayload): string {
  if (payload.kind === 'timeline') return 'Timeline';
  if (payload.kind === 'item') return CONTROL_LABELS[payload.item_id];
  return layout.groups.find(group => group.id === payload.group_id)?.label ?? 'Group';
}

function detect_timeline_drop(x: number, y: number, rect: DOMRect, snap: boolean): TimelinePlacement {
  const rx = (x - rect.left) / Math.max(rect.width, 1);
  const ry = (y - rect.top) / Math.max(rect.height, 1);
  if (!snap) return 'free';
  if (ry < 0.18) return 'top-full';
  if (rx < 0.14) return 'left-vertical';
  if (rx > 0.86) return 'right-vertical';
  if (ry > 0.78 && rx > 0.28 && rx < 0.72) return 'bottom-inline';
  if (ry > 0.68) return 'bottom-full';
  return 'free';
}

function detect_drop_target(x: number, y: number, drag_payload: DragPayload): { zone: DockZone | null; group_id: string | null } {
  const elements = document.elementsFromPoint(x, y);
  let group_id: string | null = null;
  let zone: DockZone | null = null;

  for (const el of elements) {
    if (!(el instanceof HTMLElement)) continue;
    if (el.closest('.le-drag-ghost, .le-toolbar, .le-inspector, .le-popover')) continue;
    if (!group_id && drag_payload.kind !== 'timeline') {
      const group_el = el.closest<HTMLElement>('[data-group-id]');
      const candidate = group_el?.dataset.groupId ?? null;
      if (candidate && (drag_payload.kind !== 'group' || candidate !== drag_payload.group_id)) {
        group_id = candidate;
      }
    }
    if (!zone) {
      const zone_el = el.closest<HTMLElement>('[data-drop-zone]');
      if (zone_el?.dataset.dropZone) {
        zone = zone_el.dataset.dropZone as DockZone;
      }
    }
  }
  return { zone, group_id };
}

function PresetWireframe({ preset }: { preset: PresetId }) {
  return <div className="le-wireframe" data-preset={preset} aria-hidden="true">
    {preset === 'default' && <>
      <div className="le-wf-top"><span className="le-wf-title" /><span className="le-wf-pill small" /></div>
      <div className="le-wf-bottom">
        <div className="le-wf-bar" />
        <div className="le-wf-row"><span className="le-wf-pill" /><span className="le-wf-pill wide" /></div>
      </div>
    </>}
    {preset === 'youtube' && <>
      <div className="le-wf-top"><span className="le-wf-title" /><span className="le-wf-pill round small" /></div>
      <div className="le-wf-bottom">
        <div className="le-wf-bar red" />
        <div className="le-wf-row"><span className="le-wf-pill round" /><span className="le-wf-pill round wide" /></div>
      </div>
    </>}
    {preset === 'netflix' && <>
      <div className="le-wf-top"><span className="le-wf-dot" /><span className="le-wf-dot" /></div>
      <div className="le-wf-bottom">
        <div className="le-wf-bar red" />
        <div className="le-wf-row"><span className="le-wf-dots" /><span className="le-wf-title center" /><span className="le-wf-dots" /></div>
      </div>
    </>}
    {preset === 'vlc' && <>
      <div className="le-wf-top"><span className="le-wf-title" /><span className="le-wf-pill small" /></div>
      <div className="le-wf-dock">
        <div className="le-wf-bar orange" />
        <div className="le-wf-row"><span className="le-wf-dots" /><span className="le-wf-dots" /></div>
      </div>
    </>}
  </div>;
}

function LayoutEditor(props: LayoutEditorProps) {
  const { device, touch, stage_ref, selected, on_select, on_live_layout, on_preview_change, on_done, on_cancel, on_drag_meta } = props;
  const device_state = use_device_layout(device);
  const [history, set_history] = useState<HistoryStack<PlayerLayout>>(() => create_history(props.initial_layout));
  const [popover, set_popover] = useState<ActivePopover>(null);
  const [inspector_tab, set_inspector_tab] = useState<InspectorTab>('layout');
  const [inspector_open, set_inspector_open] = useState(!touch);
  const [snap, set_snap] = useState(true);
  const [previewing, set_previewing] = useState(false);
  const [drag, set_drag] = useState<DragState | null>(null);
  const [save_name, set_save_name] = useState('');
  const [import_text, set_import_text] = useState('');
  const [io_message, set_io_message] = useState<{ kind: 'ok' | 'error'; text: string } | null>(null);
  const file_input = useRef<HTMLInputElement>(null);

  const layout = history.present;
  const layout_ref = useRef(layout);
  layout_ref.current = layout;

  useEffect(() => {
    set_history(create_history(props.initial_layout));
  }, [device, props.initial_layout]);

  useEffect(() => {
    on_live_layout(layout);
  }, [layout, on_live_layout]);

  useEffect(() => {
    on_preview_change(previewing);
  }, [previewing, on_preview_change]);

  const apply_edit = useCallback((transform: (current: PlayerLayout) => PlayerLayout) => {
    set_history(current => push_history(current, transform(current.present)));
  }, []);

  const handle_undo = useCallback(() => {
    set_history(current => undo_history(current));
  }, []);

  const handle_redo = useCallback(() => {
    set_history(current => redo_history(current));
  }, []);

  useEffect(() => {
    function key_down(event: KeyboardEvent) {
      if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement || event.target instanceof HTMLSelectElement) {
        return;
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') {
        event.preventDefault();
        if (event.shiftKey) handle_redo();
        else handle_undo();
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'y') {
        event.preventDefault();
        handle_redo();
      } else if (event.key === 'Escape') {
        event.preventDefault();
        if (previewing) set_previewing(false);
        else if (popover) set_popover(null);
        else on_cancel();
      }
    }
    window.addEventListener('keydown', key_down);
    return () => window.removeEventListener('keydown', key_down);
  }, [handle_redo, handle_undo, on_cancel, popover, previewing]);

  const start_drag = useCallback((event: ReactPointerEvent, payload: DragPayload) => {
    if (event.button !== 0 && event.pointerType === 'mouse') return;
    set_popover(null);
    set_drag({
      payload,
      label: payload_label(layout_ref.current, payload),
      start_x: event.clientX,
      start_y: event.clientY,
      x: event.clientX,
      y: event.clientY,
      moved: false,
    });
  }, []);

  useEffect(() => {
    props.drag_trigger_ref.current = start_drag;
    return () => { props.drag_trigger_ref.current = null; };
  }, [props.drag_trigger_ref, start_drag]);

  useEffect(() => {
    if (!drag) {
      on_drag_meta({ dragging_id: null, hover_zone: null, hover_group_id: null });
      return;
    }

    function on_move(event: PointerEvent) {
      set_drag(current => {
        if (!current) return null;
        const moved = current.moved || Math.hypot(event.clientX - current.start_x, event.clientY - current.start_y) > 6;
        if (moved) {
          const stage_rect = stage_ref.current?.getBoundingClientRect();
          if (current.payload.kind === 'timeline' && stage_rect) {
            const placement = detect_timeline_drop(event.clientX, event.clientY, stage_rect, snap);
            on_drag_meta({ dragging_id: 'timeline', hover_zone: placement, hover_group_id: null });
          } else {
            const hit = detect_drop_target(event.clientX, event.clientY, current.payload);
            on_drag_meta({ dragging_id: payload_id(current.payload), hover_zone: hit.zone, hover_group_id: hit.group_id });
          }
        }
        return { ...current, x: event.clientX, y: event.clientY, moved };
      });
    }

    function on_up(event: PointerEvent) {
      set_drag(current => {
        if (!current || !current.moved) return null;
        const stage_rect = stage_ref.current?.getBoundingClientRect();
        const rel_x = stage_rect ? (event.clientX - stage_rect.left) / Math.max(stage_rect.width, 1) : 0.5;
        const rel_y = stage_rect ? (event.clientY - stage_rect.top) / Math.max(stage_rect.height, 1) : 0.5;

        if (current.payload.kind === 'timeline' && stage_rect) {
          const placement = detect_timeline_drop(event.clientX, event.clientY, stage_rect, snap);
          apply_edit(prev => set_timeline_placement(prev, placement, placement === 'free' ? { x: rel_x, y: rel_y } : undefined));
        } else if (current.payload.kind === 'item') {
          const { item_id, group_id } = current.payload;
          const hit = detect_drop_target(event.clientX, event.clientY, current.payload);
          if (hit.group_id && hit.group_id !== group_id) {
            apply_edit(prev => move_control_to_group(prev, item_id, hit.group_id!));
            on_select({ kind: 'item', group_id: hit.group_id, item_id });
          } else if (snap && hit.zone) {
            apply_edit(prev => split_control_into_group(prev, item_id, hit.zone!));
          } else {
            apply_edit(prev => split_control_into_group(prev, item_id, 'bottom-left', { x: rel_x, y: rel_y }));
          }
        } else if (current.payload.kind === 'group') {
          const { group_id } = current.payload;
          const hit = detect_drop_target(event.clientX, event.clientY, current.payload);
          if (hit.group_id && hit.group_id !== group_id) {
            apply_edit(prev => merge_groups(prev, group_id, hit.group_id!));
            on_select({ kind: 'group', group_id: hit.group_id });
          } else if (snap && hit.zone) {
            apply_edit(prev => set_group_zone(prev, group_id, hit.zone!));
          } else {
            apply_edit(prev => set_group_free_position(prev, group_id, { x: rel_x, y: rel_y }));
          }
        }
        return null;
      });
      on_drag_meta({ dragging_id: null, hover_zone: null, hover_group_id: null });
    }

    window.addEventListener('pointermove', on_move);
    window.addEventListener('pointerup', on_up);
    window.addEventListener('pointercancel', on_up);
    return () => {
      window.removeEventListener('pointermove', on_move);
      window.removeEventListener('pointerup', on_up);
      window.removeEventListener('pointercancel', on_up);
    };
  }, [apply_edit, drag, on_drag_meta, on_select, snap, stage_ref]);

  const hidden_list = hidden_controls(layout);
  const hidden_count = hidden_list.length + (layout.timeline.visible ? 0 : 1);

  const selected_item_info = selected.kind === 'item' ? find_control(layout, selected.item_id) : null;
  const selected_group = selected.kind === 'group'
    ? layout.groups.find(group => group.id === selected.group_id) ?? null
    : selected_item_info?.group ?? null;

  const appearance_scope: 'global' | 'group' | 'item' =
    selected.kind === 'item' && selected_item_info
      ? 'item'
      : selected.kind === 'group' && selected_group
        ? 'group'
        : 'global';

  const effective_appearance: AppearanceStyle =
    appearance_scope === 'item' && selected_item_info
      ? resolve_item_appearance(layout, selected_item_info.group.id, selected_item_info.item.id)
      : appearance_scope === 'group' && selected_group
        ? resolve_group_appearance(layout, selected_group.id)
        : layout.appearance.global;

  const scope_has_override =
    appearance_scope === 'item' && selected_item_info
      ? has_override(layout.appearance.items[selected_item_info.item.id])
      : appearance_scope === 'group' && selected_group
        ? has_override(layout.appearance.groups[selected_group.id])
        : false;

  function patch_appearance(patch: AppearanceOverride) {
    if (appearance_scope === 'item' && selected_item_info) {
      apply_edit(prev => set_item_appearance(prev, selected_item_info.item.id, patch));
    } else if (appearance_scope === 'group' && selected_group) {
      apply_edit(prev => set_group_appearance(prev, selected_group.id, patch));
    } else {
      apply_edit(prev => set_global_appearance(prev, patch));
    }
  }

  function reset_scope_appearance() {
    if (appearance_scope === 'item' && selected_item_info) {
      apply_edit(prev => reset_item_appearance(prev, selected_item_info.item.id));
    } else if (appearance_scope === 'group' && selected_group) {
      apply_edit(prev => reset_group_appearance(prev, selected_group.id));
    }
  }

  function handle_export_copy() {
    const json = serialize_layout_export(layout, save_name || `${layout.preset}-${device}`);
    set_import_text(json);
    void navigator.clipboard?.writeText(json).then(
      () => set_io_message({ kind: 'ok', text: 'Copied JSON to clipboard.' }),
      () => set_io_message({ kind: 'ok', text: 'Exported JSON ready below.' }),
    );
  }

  function handle_export_download() {
    const json = serialize_layout_export(layout, save_name || `${layout.preset}-${device}`);
    const blob = new Blob([json], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = `watchit-layout-${device}.json`;
    link.click();
    URL.revokeObjectURL(url);
    set_io_message({ kind: 'ok', text: `Downloaded watchit-layout-${device}.json.` });
  }

  function handle_import_text(text: string) {
    const result = parse_layout_import(text, device);
    if (!result.ok) {
      set_io_message({ kind: 'error', text: result.error });
      return;
    }
    apply_edit(() => ({ ...result.layout, device }));
    set_io_message({ kind: 'ok', text: result.name ? `Imported "${result.name}".` : 'Imported layout.' });
  }

  function handle_import_file(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (!file) return;
    void file.text().then(text => {
      set_import_text(text);
      handle_import_text(text);
    });
    event.target.value = '';
  }

  if (previewing) {
    return <div className="le-preview-bar" onPointerDown={event => event.stopPropagation()}>
      <button type="button" className="le-btn primary" onClick={() => set_previewing(false)}>
        <EyeOff />
        <span>Exit preview</span>
      </button>
      <button type="button" className="le-btn" onClick={() => on_done(layout)}>
        <Check />
        <span>Done</span>
      </button>
    </div>;
  }

  return <div className="le-layer" onPointerDown={event => event.stopPropagation()}>
    {touch && <div className="le-safe-guides" aria-hidden="true">
      <div className="le-safe-left" />
      <div className="le-safe-right" />
      <div className="le-safe-top" />
      <div className="le-safe-bottom" />
    </div>}

    <div className="le-toolbar" role="toolbar" aria-label="Player layout editor">
      <div className="le-toolbar-group">
        <button type="button" className="le-btn" data-active={popover === 'presets' || undefined}
          onClick={() => set_popover(current => current === 'presets' ? null : 'presets')}>
          <Grid2x2 />
          <span>Presets</span>
        </button>
        <button type="button" className="le-btn" data-active={popover === 'hidden' || undefined}
          onClick={() => set_popover(current => current === 'hidden' ? null : 'hidden')}>
          <Eye />
          <span>Hidden{hidden_count > 0 ? ` (${hidden_count})` : ''}</span>
        </button>
        <button type="button" className="le-btn" data-active={popover === 'saved' || undefined}
          onClick={() => set_popover(current => current === 'saved' ? null : 'saved')}>
          <FolderOpen />
          <span>Layouts</span>
        </button>
      </div>

      <div className="le-toolbar-group">
        <button type="button" className="le-btn icon-only" aria-label="Undo" title="Undo (Ctrl+Z)" disabled={!can_undo(history)} onClick={handle_undo}>
          <Undo2 />
        </button>
        <button type="button" className="le-btn icon-only" aria-label="Redo" title="Redo (Ctrl+Shift+Z)" disabled={!can_redo(history)} onClick={handle_redo}>
          <Redo2 />
        </button>
        <button type="button" className="le-btn" data-active={snap || undefined} title="Snap to dock zones" onClick={() => set_snap(value => !value)}>
          <Magnet />
          <span>{snap ? 'Snap' : 'Free'}</span>
        </button>
        <button type="button" className="le-btn" title="Reset to Default V4" onClick={() => apply_edit(() => build_preset_layout('default', device))}>
          <RotateCcw />
          <span>Reset</span>
        </button>
      </div>

      <div className="le-toolbar-group">
        <button type="button" className="le-btn" data-active={inspector_open || undefined} onClick={() => set_inspector_open(open => !open)}>
          <Sliders />
          <span>Inspector</span>
        </button>
        <button type="button" className="le-btn" onClick={() => set_previewing(true)}>
          <Eye />
          <span>Preview</span>
        </button>
        <button type="button" className="le-btn primary" onClick={() => on_done(layout)}>
          <Check />
          <span>Done</span>
        </button>
      </div>
    </div>

    {popover === 'presets' && (
      <div className="le-popover le-presets-popover" role="dialog" aria-label="Layout presets">
        <div className="le-popover-head">
          <strong>Presets</strong>
          <div className="le-chip-row">
            {DEVICES.map(entry => (
              <button key={entry.value} type="button" className="le-chip" data-active={device === entry.value || undefined}
                onClick={() => props.on_change_device(entry.value)}>{entry.label}</button>
            ))}
          </div>
          <button type="button" className="le-icon-close" aria-label="Close presets" onClick={() => set_popover(null)}><X /></button>
        </div>
        <div className="le-preset-grid">
          {PRESET_META.map(meta => (
            <button
              key={meta.id}
              type="button"
              className="le-preset-card"
              data-active={layout.preset === meta.id || undefined}
              onClick={() => {
                apply_edit(() => build_preset_layout(meta.id, device));
                set_popover(null);
              }}
            >
              <PresetWireframe preset={meta.id} />
              <div className="le-preset-info">
                <strong>{meta.label}</strong>
                <span>{meta.summary}</span>
              </div>
            </button>
          ))}
        </div>
      </div>
    )}

    {popover === 'hidden' && (
      <div className="le-popover le-hidden-popover" role="dialog" aria-label="Hidden controls">
        <div className="le-popover-head">
          <strong>Hidden controls</strong>
          {hidden_count > 0 && (
            <button type="button" className="le-chip" onClick={() => apply_edit(restore_all_controls)}>Restore all</button>
          )}
          <button type="button" className="le-icon-close" aria-label="Close hidden controls" onClick={() => set_popover(null)}><X /></button>
        </div>
        {hidden_count === 0 ? (
          <p className="le-empty">All controls are visible.</p>
        ) : (
          <div className="le-hidden-list">
            {!layout.timeline.visible && (
              <div className="le-hidden-row">
                <span>Timeline</span>
                <button type="button" className="le-chip" onClick={() => apply_edit(prev => set_timeline_visible(prev, true))}>Restore</button>
              </div>
            )}
            {hidden_list.map(id => (
              <div key={id} className="le-hidden-row">
                <span>{CONTROL_LABELS[id]}</span>
                <button type="button" className="le-chip" onClick={() => apply_edit(prev => set_control_visible(prev, id, true))}>Restore</button>
              </div>
            ))}
          </div>
        )}
      </div>
    )}

    {popover === 'saved' && (
      <div className="le-popover le-saved-popover" role="dialog" aria-label="Saved layouts and import export">
        <div className="le-popover-head">
          <strong>{device.toUpperCase()} layouts</strong>
          <button type="button" className="le-icon-close" aria-label="Close saved layouts" onClick={() => set_popover(null)}><X /></button>
        </div>
        <div className="le-save-row">
          <input type="text" className="le-input" placeholder="Layout name…" value={save_name}
            onChange={event => set_save_name(event.target.value)} />
          <button type="button" className="le-btn primary" onClick={() => {
            const saved = save_named_layout(device, save_name || `${layout.preset} custom`, layout);
            set_save_name('');
            set_io_message({ kind: 'ok', text: `Saved "${saved.name}".` });
          }}>
            <Save />
            <span>Save</span>
          </button>
        </div>
        {device_state.saved.length > 0 && (
          <div className="le-saved-list">
            {device_state.saved.map(entry => (
              <div key={entry.id} className="le-saved-row">
                <button type="button" className="le-saved-load" onClick={() => {
                  apply_edit(() => entry.layout);
                  set_io_message({ kind: 'ok', text: `Loaded "${entry.name}".` });
                }}>{entry.name}</button>
                <button type="button" className="le-icon-close" aria-label={`Delete ${entry.name}`} onClick={() => delete_named_layout(device, entry.id)}>
                  <Trash2 />
                </button>
              </div>
            ))}
          </div>
        )}
        <div className="le-io-section">
          <div className="le-io-actions">
            <button type="button" className="le-chip" onClick={handle_export_copy}><Copy /> Copy JSON</button>
            <button type="button" className="le-chip" onClick={handle_export_download}><Download /> Export file</button>
            <button type="button" className="le-chip" onClick={() => file_input.current?.click()}><Upload /> Import file</button>
            <input ref={file_input} type="file" accept="application/json,.json" hidden onChange={handle_import_file} />
          </div>
          <textarea className="le-textarea" rows={4} placeholder="Paste layout JSON to import…" value={import_text}
            onChange={event => set_import_text(event.target.value)} />
          <div className="le-io-footer">
            {io_message && <span className="le-io-msg" data-kind={io_message.kind}>{io_message.text}</span>}
            <button type="button" className="le-btn" onClick={() => handle_import_text(import_text)}>Import JSON</button>
          </div>
        </div>
      </div>
    )}

    {inspector_open && (
      <aside className="le-inspector" aria-label="Element and appearance inspector">
        <div className="le-inspector-tabs">
          <button type="button" className="le-tab" data-active={inspector_tab === 'layout' || undefined} onClick={() => set_inspector_tab('layout')}>
            <Layers />
            <span>Layout</span>
          </button>
          <button type="button" className="le-tab" data-active={inspector_tab === 'appearance' || undefined} onClick={() => set_inspector_tab('appearance')}>
            <Palette />
            <span>Appearance</span>
          </button>
          <button type="button" className="le-icon-close" aria-label="Close inspector" onClick={() => set_inspector_open(false)}><X /></button>
        </div>

        <div className="le-inspector-body">
          {inspector_tab === 'layout' && (
            <>
              <div className="le-section">
                <span className="le-label">Selected</span>
                <div className="le-chip-row">
                  <button type="button" className="le-chip" data-active={selected.kind === 'global' || undefined} onClick={() => on_select({ kind: 'global' })}>Global</button>
                  <button type="button" className="le-chip" data-active={selected.kind === 'timeline' || undefined} onClick={() => on_select({ kind: 'timeline' })}>Timeline</button>
                  {selected_group && (
                    <button type="button" className="le-chip" data-active={selected.kind === 'group' || undefined}
                      onClick={() => on_select({ kind: 'group', group_id: selected_group.id })}>{selected_group.label}</button>
                  )}
                  {selected_item_info && (
                    <button type="button" className="le-chip" data-active={selected.kind === 'item' || undefined}
                      onClick={() => on_select({ kind: 'item', group_id: selected_item_info.group.id, item_id: selected_item_info.item.id })}>
                      {CONTROL_LABELS[selected_item_info.item.id]}
                    </button>
                  )}
                </div>
              </div>

              {selected.kind === 'item' && selected_item_info && (
                <>
                  <div className="le-section">
                    <span className="le-label">Order & Grouping</span>
                    <div className="le-chip-row">
                      <button type="button" className="le-chip" aria-label="Move control earlier"
                        onClick={() => apply_edit(prev => reorder_control(prev, selected_item_info.item.id, -1))}><ArrowLeft /> Earlier</button>
                      <button type="button" className="le-chip" aria-label="Move control later"
                        onClick={() => apply_edit(prev => reorder_control(prev, selected_item_info.item.id, 1))}>Later <ArrowRight /></button>
                      {selected_item_info.group.items.length > 1 && (
                        <button type="button" className="le-chip" onClick={() => apply_edit(prev => split_control_into_group(prev, selected_item_info.item.id))}>
                          <SplitSquareHorizontal /> Split
                        </button>
                      )}
                    </div>
                  </div>

                  <div className="le-section">
                    <span className="le-label">Move to group</span>
                    <select className="le-select" value={selected_item_info.group.id}
                      onChange={event => {
                        const target_id = event.target.value;
                        apply_edit(prev => move_control_to_group(prev, selected_item_info.item.id, target_id));
                        on_select({ kind: 'item', group_id: target_id, item_id: selected_item_info.item.id });
                      }}>
                      {layout.groups.map(group => <option key={group.id} value={group.id}>{group.label}</option>)}
                    </select>
                  </div>

                  <div className="le-section">
                    <div className="le-row-between">
                      <span className="le-label">Item scale</span>
                      <span className="le-val">{selected_item_info.item.scale.toFixed(2)}x</span>
                    </div>
                    <input type="range" className="le-range" min={0.75} max={1.5} step={0.05} value={selected_item_info.item.scale}
                      onChange={event => apply_edit(prev => set_control_scale(prev, selected_item_info.item.id, Number(event.target.value)))} />
                  </div>

                  {selected_item_info.item.id === 'volume' && (
                    <div className="le-section">
                      <button type="button" className="le-chip" data-active={selected_item_info.item.expanded || undefined}
                        onClick={() => apply_edit(prev => set_control_expanded(prev, 'volume', !selected_item_info.item.expanded))}>
                        {selected_item_info.item.expanded ? 'Slider always expanded' : 'Expand slider on hover'}
                      </button>
                    </div>
                  )}

                  <div className="le-section">
                    <button type="button" className="le-btn danger" onClick={() => {
                      apply_edit(prev => set_control_visible(prev, selected_item_info.item.id, false));
                      on_select({ kind: 'group', group_id: selected_item_info.group.id });
                    }}>
                      <EyeOff />
                      <span>Hide {CONTROL_LABELS[selected_item_info.item.id]}</span>
                    </button>
                  </div>
                </>
              )}

              {selected.kind === 'group' && selected_group && (
                <>
                  <div className="le-section">
                    <span className="le-label">Dock zone</span>
                    <div className="le-chip-grid">
                      {DOCK_ZONES.map(zone => (
                        <button key={zone.value} type="button" className="le-chip"
                          data-active={!selected_group.free && selected_group.zone === zone.value || undefined}
                          onClick={() => apply_edit(prev => set_group_zone(prev, selected_group.id, zone.value))}>
                          {zone.label}
                        </button>
                      ))}
                      <button type="button" className="le-chip" data-active={Boolean(selected_group.free) || undefined}
                        onClick={() => apply_edit(prev => selected_group.free
                          ? clear_group_free_position(prev, selected_group.id)
                          : set_group_free_position(prev, selected_group.id, { x: 0.5, y: 0.78 }))}>
                        Free place
                      </button>
                    </div>
                  </div>

                  <div className="le-section">
                    <div className="le-row-between">
                      <span className="le-label">Group scale</span>
                      <span className="le-val">{selected_group.scale.toFixed(2)}x</span>
                    </div>
                    <input type="range" className="le-range" min={0.75} max={1.5} step={0.05} value={selected_group.scale}
                      onChange={event => apply_edit(prev => set_group_scale(prev, selected_group.id, Number(event.target.value)))} />
                  </div>

                  {layout.groups.length > 1 && (
                    <div className="le-section">
                      <span className="le-label">Merge into group</span>
                      <select className="le-select" value="" onChange={event => {
                        const target_id = event.target.value;
                        if (!target_id) return;
                        apply_edit(prev => merge_groups(prev, selected_group.id, target_id));
                        on_select({ kind: 'group', group_id: target_id });
                      }}>
                        <option value="">Choose group…</option>
                        {layout.groups.filter(group => group.id !== selected_group.id).map(group => (
                          <option key={group.id} value={group.id}>{group.label}</option>
                        ))}
                      </select>
                    </div>
                  )}
                </>
              )}

              {(selected.kind === 'timeline' || selected.kind === 'global') && (
                <>
                  <div className="le-section">
                    <span className="le-label">Timeline placement</span>
                    <div className="le-chip-grid">
                      {TIMELINE_PLACEMENTS.map(item => (
                        <button key={item.value} type="button" className="le-chip"
                          data-active={layout.timeline.placement === item.value || undefined}
                          onClick={() => apply_edit(prev => set_timeline_placement(prev, item.value))}>
                          {item.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  {layout.timeline.placement === 'free' && (
                    <div className="le-section">
                      <span className="le-label">Free orientation</span>
                      <div className="le-chip-row">
                        <button type="button" className="le-chip"
                          data-active={(layout.timeline.free_orientation ?? 'horizontal') === 'horizontal' || undefined}
                          onClick={() => apply_edit(prev => set_timeline_free_orientation(prev, 'horizontal'))}>Horizontal</button>
                        <button type="button" className="le-chip"
                          data-active={layout.timeline.free_orientation === 'vertical' || undefined}
                          onClick={() => apply_edit(prev => set_timeline_free_orientation(prev, 'vertical'))}>Vertical</button>
                      </div>
                    </div>
                  )}

                  <div className="le-section">
                    <span className="le-label">Time labels</span>
                    <div className="le-chip-row">
                      {([
                        { value: 'elapsed_total', label: 'Standard' },
                        { value: 'remaining', label: 'Remaining' },
                        { value: 'split', label: 'Split' },
                      ] as const satisfies readonly { value: TimeFormat; label: string }[]).map(opt => (
                        <button key={opt.value} type="button" className="le-chip"
                          data-active={layout.timeline.time_format === opt.value || undefined}
                          onClick={() => apply_edit(prev => set_timeline_time_format(prev, opt.value))}>{opt.label}</button>
                      ))}
                    </div>
                  </div>

                  <div className="le-section">
                    <div className="le-row-between">
                      <span className="le-label">Timeline scale</span>
                      <span className="le-val">{layout.timeline.scale.toFixed(2)}x</span>
                    </div>
                    <input type="range" className="le-range" min={0.75} max={1.5} step={0.05} value={layout.timeline.scale}
                      onChange={event => apply_edit(prev => set_timeline_scale(prev, Number(event.target.value)))} />
                  </div>

                  <div className="le-section">
                    <button type="button" className="le-btn" onClick={() => apply_edit(prev => set_timeline_visible(prev, !prev.timeline.visible))}>
                      {layout.timeline.visible ? <EyeOff /> : <Eye />}
                      <span>{layout.timeline.visible ? 'Hide timeline' : 'Show timeline'}</span>
                    </button>
                  </div>
                </>
              )}
            </>
          )}

          {inspector_tab === 'appearance' && (
            <>
              <div className="le-section">
                <div className="le-row-between">
                  <span className="le-label">Target scope</span>
                  {scope_has_override && (
                    <button type="button" className="le-link-btn" onClick={reset_scope_appearance}>Reset to inherited</button>
                  )}
                </div>
                <div className="le-chip-row">
                  <button type="button" className="le-chip" data-active={appearance_scope === 'global' || undefined}
                    onClick={() => on_select({ kind: 'global' })}>Global</button>
                  {selected_group && (
                    <button type="button" className="le-chip" data-active={appearance_scope === 'group' || undefined}
                      onClick={() => on_select({ kind: 'group', group_id: selected_group.id })}>
                      {selected_group.label}
                      {has_override(layout.appearance.groups[selected_group.id]) && <span className="le-override-dot" />}
                    </button>
                  )}
                  {selected_item_info && (
                    <button type="button" className="le-chip" data-active={appearance_scope === 'item' || undefined}
                      onClick={() => on_select({ kind: 'item', group_id: selected_item_info.group.id, item_id: selected_item_info.item.id })}>
                      {CONTROL_LABELS[selected_item_info.item.id]}
                      {has_override(layout.appearance.items[selected_item_info.item.id]) && <span className="le-override-dot" />}
                    </button>
                  )}
                </div>
              </div>

              <div className="le-section">
                <span className="le-label">Surface</span>
                <div className="le-chip-grid">
                  {SURFACES.map(surface => (
                    <button key={surface.value} type="button" className="le-chip"
                      data-active={effective_appearance.surface === surface.value || undefined}
                      onClick={() => patch_appearance(apply_surface_preset(surface.value))}>{surface.label}</button>
                  ))}
                </div>
              </div>

              <div className="le-section">
                <div className="le-row-between">
                  <span className="le-label">Corners</span>
                  <div className="le-chip-row">
                    <span className="le-val">{effective_appearance.radius >= 999 ? 'Pill' : `${effective_appearance.radius}px`}</span>
                    <button type="button" className="le-chip small" data-active={effective_appearance.radius >= 999 || undefined}
                      onClick={() => patch_appearance({ radius: effective_appearance.radius >= 999 ? 6 : 999 })}>Pill</button>
                  </div>
                </div>
                <input type="range" className="le-range" min={0} max={24} step={1}
                  value={effective_appearance.radius >= 999 ? 24 : effective_appearance.radius}
                  onChange={event => patch_appearance({ radius: Number(event.target.value) })} />
              </div>

              <div className="le-section">
                <div className="le-row-between">
                  <span className="le-label">Background opacity</span>
                  <span className="le-val">{effective_appearance.bg_opacity}%</span>
                </div>
                <input type="range" className="le-range" min={0} max={100} step={1} value={effective_appearance.bg_opacity}
                  onChange={event => patch_appearance({ bg_opacity: Number(event.target.value) })} />
              </div>

              <div className="le-section">
                <div className="le-row-between">
                  <span className="le-label">Blur</span>
                  <span className="le-val">{effective_appearance.blur}px</span>
                </div>
                <input type="range" className="le-range" min={0} max={28} step={1} value={effective_appearance.blur}
                  onChange={event => patch_appearance({ blur: Number(event.target.value) })} />
              </div>

              <div className="le-section">
                <span className="le-label">Colors</span>
                <div className="le-color-row">
                  <label className="le-color-field">
                    <span>Bg</span>
                    <input type="color" value={effective_appearance.bg_color} onChange={event => patch_appearance({ bg_color: event.target.value })} />
                  </label>
                  <label className="le-color-field">
                    <span>Icons</span>
                    <input type="color" value={effective_appearance.icon_color} onChange={event => patch_appearance({ icon_color: event.target.value })} />
                  </label>
                  <label className="le-color-field">
                    <span>Accent</span>
                    <input type="color" value={effective_appearance.accent_color} onChange={event => patch_appearance({ accent_color: event.target.value })} />
                  </label>
                </div>
                <div className="le-swatch-row">
                  {ACCENT_SWATCHES.map(color => (
                    <button key={color} type="button" className="le-swatch" style={{ background: color }}
                      aria-label={`Accent ${color}`} data-active={effective_appearance.accent_color.toLowerCase() === color || undefined}
                      onClick={() => patch_appearance({ accent_color: color })} />
                  ))}
                </div>
              </div>

              <div className="le-section">
                <div className="le-row-between">
                  <span className="le-label">Border</span>
                  <span className="le-val">{effective_appearance.border_width}px · {effective_appearance.border_opacity}%</span>
                </div>
                <div className="le-border-row">
                  <input type="range" className="le-range" min={0} max={3} step={1} value={effective_appearance.border_width}
                    aria-label="Border width" onChange={event => patch_appearance({ border_width: Number(event.target.value) })} />
                  <input type="color" value={effective_appearance.border_color} aria-label="Border color"
                    onChange={event => patch_appearance({ border_color: event.target.value })} />
                  <input type="range" className="le-range" min={0} max={100} step={5} value={effective_appearance.border_opacity}
                    aria-label="Border opacity" onChange={event => patch_appearance({ border_opacity: Number(event.target.value) })} />
                </div>
              </div>

              <div className="le-section">
                <div className="le-row-between">
                  <span className="le-label">Spacing</span>
                  <span className="le-val">{effective_appearance.spacing}px</span>
                </div>
                <input type="range" className="le-range" min={0} max={16} step={1} value={effective_appearance.spacing}
                  onChange={event => patch_appearance({ spacing: Number(event.target.value) })} />
              </div>
            </>
          )}
        </div>
      </aside>
    )}

    {drag?.moved && (
      <div className="le-drag-ghost" style={{ left: drag.x, top: drag.y }}>
        {drag.label}
      </div>
    )}
  </div>;
}

export { LayoutEditor, type DragPayload, type LayoutEditorProps };
