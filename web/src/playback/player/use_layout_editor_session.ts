import { useCallback, useMemo, useRef, useState, type PointerEvent } from 'react';
import { IS_ANDROID_TAURI } from '../../platform/platform';
import type { EditorTarget } from './layout/custom_overlay';
import { EMPTY_DRAG_META, type DragMeta, type DragPayload } from './layout/editor_drag';
import { resolve_device_kind, set_active_layout, use_device_layout } from './layout/store';
import type { DeviceKind, PlayerLayout } from './layout/types';

function use_layout_editor_session(touch: boolean, tv: boolean) {
  const drag_trigger_ref = useRef<((event: PointerEvent, payload: DragPayload) => void) | null>(null);
  const [editing, set_editing] = useState(false);
  const [editor_device, set_editor_device] = useState<DeviceKind | null>(null);
  const [draft_layout, set_draft_layout] = useState<PlayerLayout | null>(null);
  const [previewing, set_previewing] = useState(false);
  const [selected_target, set_selected_target] = useState<EditorTarget>({ kind: 'global' });
  const [drag_meta, set_drag_meta] = useState<DragMeta>(EMPTY_DRAG_META);

  const detected_device = useMemo(() => resolve_device_kind({ touch, tv, android: IS_ANDROID_TAURI }), [touch, tv]);
  const active_device = editing && editor_device ? editor_device : detected_device;
  const stored_device_layout = use_device_layout(active_device);
  const active_layout = editing && draft_layout ? draft_layout : stored_device_layout.active;
  const active_edit_mode = editing && !previewing;

  const open = useCallback(() => {
    if (editing) {
      set_previewing(false);
      return;
    }
    set_editor_device(detected_device);
    set_draft_layout(null);
    set_previewing(false);
    set_selected_target({ kind: 'global' });
    set_editing(true);
  }, [detected_device, editing]);

  const close = useCallback(() => {
    set_editing(false);
    set_previewing(false);
    set_draft_layout(null);
  }, []);

  const commit = useCallback((committed: PlayerLayout, extra_commits?: Partial<Record<DeviceKind, PlayerLayout>>) => {
    if (extra_commits) {
      for (const [dev, dev_layout] of Object.entries(extra_commits)) {
        if (dev !== active_device && dev_layout) {
          set_active_layout(dev as DeviceKind, dev_layout);
        }
      }
    }
    set_active_layout(active_device, committed);
    close();
  }, [active_device, close]);

  const change_device = useCallback((next_device: DeviceKind) => {
    set_editor_device(next_device);
    set_selected_target({ kind: 'global' });
  }, []);

  return {
    editing,
    previewing,
    active_edit_mode,
    active_device,
    stored_layout: stored_device_layout.active,
    active_layout,
    selected_target,
    drag_meta,
    drag_trigger_ref,
    open,
    close,
    commit,
    change_device,
    set_draft_layout,
    set_previewing,
    set_selected_target,
    set_drag_meta,
  };
}

export { use_layout_editor_session };
