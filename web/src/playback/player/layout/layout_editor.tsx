import { useCallback, useEffect, useState, type PointerEvent as ReactPointerEvent } from 'react';
import {
  Check,
  Eye,
  EyeOff,
  FolderOpen,
  Grid2x2,
  Magnet,
  Redo2,
  RotateCcw,
  Sliders,
  Undo2,
  X,
} from 'lucide-react';
import type { EditorTarget } from './custom_overlay';
import { use_layout_drag, type DragMeta, type DragPayload } from './editor_drag';
import { use_editor_history } from './editor_history';
import { LayoutInspector } from './editor_inspector';
import { HiddenControlsPopover, PresetsPopover, SavedLayoutsPopover } from './editor_popovers';
import { hidden_controls } from './operations';
import { build_preset_layout } from './presets';
import type { DeviceKind, PlayerLayout } from './types';

type ActivePopover = 'presets' | 'hidden' | 'saved' | null;

interface LayoutEditorProps {
  device: DeviceKind;
  initial_layout: PlayerLayout;
  touch: boolean;
  stage_ref: React.RefObject<HTMLDivElement | null>;
  on_change_device: (device: DeviceKind) => void;
  on_live_layout: (layout: PlayerLayout) => void;
  on_preview_change: (previewing: boolean) => void;
  on_done: (layout: PlayerLayout, extra_commits?: Partial<Record<DeviceKind, PlayerLayout>>) => void;
  on_cancel: () => void;
  selected: EditorTarget;
  on_select: (target: EditorTarget) => void;
  on_drag_meta: (meta: DragMeta) => void;
  drag_trigger_ref: React.MutableRefObject<((event: ReactPointerEvent, payload: DragPayload) => void) | null>;
}

const TEXT_INPUT_TYPES = new Set(['text', 'search', 'url', 'tel', 'email', 'password', 'number']);

function is_text_input(target: EventTarget | null): boolean {
  if (target instanceof HTMLTextAreaElement) return true;
  if (target instanceof HTMLInputElement) return TEXT_INPUT_TYPES.has(target.type);
  return target instanceof HTMLElement && target.isContentEditable;
}

function LayoutEditor(props: LayoutEditorProps) {
  const {
    device,
    initial_layout,
    touch,
    stage_ref,
    selected,
    on_change_device,
    on_select,
    on_live_layout,
    on_preview_change,
    on_done,
    on_cancel,
    on_drag_meta,
    drag_trigger_ref,
  } = props;

  const history = use_editor_history(device, initial_layout);
  const [popover, set_popover] = useState<ActivePopover>(null);
  const [inspector_open, set_inspector_open] = useState(!touch);
  const [snap, set_snap] = useState(true);
  const [previewing, set_previewing] = useState(false);

  const close_popover = useCallback(() => set_popover(null), []);
  const toggle_popover = (target: Exclude<ActivePopover, null>) => {
    set_popover(current => current === target ? null : target);
  };

  useEffect(() => {
    on_live_layout(history.layout);
  }, [history.layout, on_live_layout]);

  useEffect(() => {
    on_preview_change(previewing);
  }, [previewing, on_preview_change]);

  const handle_done = useCallback(() => {
    on_done(history.layout, history.collect_extra_commits());
  }, [history.collect_extra_commits, history.layout, on_done]);

  useEffect(() => {
    function key_down(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        if (previewing) set_previewing(false);
        else if (popover) set_popover(null);
        else on_cancel();
        return;
      }
      if (is_text_input(event.target)) return;
      if (!event.ctrlKey && !event.metaKey && !event.altKey && event.shiftKey && (event.key === 'e' || event.key === 'E')) {
        event.preventDefault();
        event.stopPropagation();
        on_cancel();
        return;
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z') {
        event.preventDefault();
        event.stopPropagation();
        if (event.shiftKey) history.redo();
        else history.undo();
      } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'y') {
        event.preventDefault();
        event.stopPropagation();
        history.redo();
      }
    }
    window.addEventListener('keydown', key_down, true);
    return () => window.removeEventListener('keydown', key_down, true);
  }, [history.redo, history.undo, on_cancel, popover, previewing]);

  const drag = use_layout_drag({
    layout_ref: history.layout_ref,
    stage_ref,
    snap,
    drag_trigger_ref,
    apply_edit: history.apply_edit,
    on_select,
    on_drag_meta,
    on_drag_start: close_popover,
  });

  const hidden_count = hidden_controls(history.layout).length + (history.layout.timeline.visible ? 0 : 1);

  if (previewing) {
    return <div className="le-preview-bar" onPointerDown={event => event.stopPropagation()}>
      <button type="button" className="le-btn primary" onClick={() => set_previewing(false)}>
        <EyeOff />
        <span>Exit preview</span>
      </button>
      <button type="button" className="le-btn" onClick={on_cancel}>
        <X />
        <span>Cancel</span>
      </button>
      <button type="button" className="le-btn" onClick={handle_done}>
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
          onClick={() => toggle_popover('presets')}>
          <Grid2x2 />
          <span>Presets</span>
        </button>
        <button type="button" className="le-btn" data-active={popover === 'hidden' || undefined}
          onClick={() => toggle_popover('hidden')}>
          <Eye />
          <span>Hidden{hidden_count > 0 ? ` (${hidden_count})` : ''}</span>
        </button>
        <button type="button" className="le-btn" data-active={popover === 'saved' || undefined}
          onClick={() => toggle_popover('saved')}>
          <FolderOpen />
          <span>Layouts</span>
        </button>
      </div>

      <div className="le-toolbar-group">
        <button type="button" className="le-btn icon-only" aria-label="Undo" title="Undo (Ctrl+Z)" disabled={!history.can_undo} onClick={history.undo}>
          <Undo2 />
        </button>
        <button type="button" className="le-btn icon-only" aria-label="Redo" title="Redo (Ctrl+Shift+Z)" disabled={!history.can_redo} onClick={history.redo}>
          <Redo2 />
        </button>
        <button type="button" className="le-btn" data-active={snap || undefined} title="Snap to dock zones" onClick={() => set_snap(value => !value)}>
          <Magnet />
          <span>{snap ? 'Snap' : 'Free'}</span>
        </button>
        <button type="button" className="le-btn" title="Reset to Default V4" onClick={() => history.apply_edit(() => build_preset_layout('default', device))}>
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
      </div>

      <div
        className="le-toolbar-group"
        style={{ position: 'sticky', right: -8, marginRight: -8, paddingRight: 8, background: 'rgb(18 19 22 / .96)' }}
      >
        <button type="button" className="le-btn" onClick={on_cancel}>
          <X />
          <span>Cancel</span>
        </button>
        <button type="button" className="le-btn primary" onClick={handle_done}>
          <Check />
          <span>Done</span>
        </button>
      </div>
    </div>

    {popover === 'presets' && (
      <PresetsPopover
        device={device}
        layout={history.layout}
        is_device_dirty={history.is_device_dirty}
        on_change_device={on_change_device}
        on_apply_preset={preset => history.apply_edit(() => build_preset_layout(preset, device))}
        on_close={close_popover}
      />
    )}

    {popover === 'hidden' && (
      <HiddenControlsPopover
        layout={history.layout}
        apply_edit={history.apply_edit}
        on_close={close_popover}
      />
    )}

    {popover === 'saved' && (
      <SavedLayoutsPopover
        device={device}
        layout={history.layout}
        is_device_dirty={history.is_device_dirty}
        on_change_device={on_change_device}
        apply_edit={history.apply_edit}
        on_close={close_popover}
      />
    )}

    {inspector_open && (
      <LayoutInspector
        device={device}
        layout={history.layout}
        selected={selected}
        on_select={on_select}
        apply_edit={history.apply_edit}
        apply_continuous_edit={history.apply_continuous_edit}
        end_continuous_edit={history.end_continuous_edit}
        range_gesture_props={history.range_gesture_props}
        on_close={() => set_inspector_open(false)}
      />
    )}

    {drag?.moved && (
      <div className="le-drag-ghost" style={{ left: drag.x, top: drag.y }}>
        {drag.label}
      </div>
    )}
  </div>;
}

export { LayoutEditor, type DragPayload, type LayoutEditorProps };
