import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import {
  can_redo,
  can_undo,
  create_history,
  push_history,
  redo_history,
  replace_history,
  undo_history,
  type HistoryStack,
} from './history';
import type { DeviceKind, PlayerLayout } from './types';

const CONTINUOUS_COALESCE_MS = 800;

const DEVICES: readonly { value: DeviceKind; label: string }[] = [
  { value: 'desktop', label: 'Desktop' },
  { value: 'mobile', label: 'Mobile' },
  { value: 'tv', label: 'TV' },
];

interface GestureState {
  key: string;
  at: number;
  pointer_active: boolean;
  pushed: boolean;
}

interface RangeGestureProps {
  onPointerDown: () => void;
  onPointerUp: () => void;
  onBlur: () => void;
}

interface EditorHistoryController {
  layout: PlayerLayout;
  layout_ref: RefObject<PlayerLayout>;
  can_undo: boolean;
  can_redo: boolean;
  apply_edit: (transform: (current: PlayerLayout) => PlayerLayout) => void;
  apply_continuous_edit: (key: string, transform: (current: PlayerLayout) => PlayerLayout) => void;
  end_continuous_edit: () => void;
  range_gesture_props: (key: string) => RangeGestureProps;
  undo: () => void;
  redo: () => void;
  is_device_dirty: (target_device: DeviceKind) => boolean;
  collect_extra_commits: () => Partial<Record<DeviceKind, PlayerLayout>>;
}

function use_editor_history(device: DeviceKind, initial_layout: PlayerLayout): EditorHistoryController {
  const [histories, set_histories] = useState<Partial<Record<DeviceKind, HistoryStack<PlayerLayout>>>>(() => ({
    [device]: create_history(initial_layout),
  }));
  const initial_by_device = useRef<Partial<Record<DeviceKind, PlayerLayout>>>({
    [device]: initial_layout,
  });
  const initial_layout_ref = useRef(initial_layout);
  initial_layout_ref.current = initial_layout;
  const gesture_ref = useRef<GestureState | null>(null);

  const history = histories[device] ?? create_history(initial_layout);
  const layout = history.present;
  const layout_ref = useRef(layout);
  layout_ref.current = layout;

  useEffect(() => {
    if (!initial_by_device.current[device]) {
      initial_by_device.current[device] = initial_layout_ref.current;
    }
    set_histories(current => {
      if (current[device]) return current;
      return { ...current, [device]: create_history(initial_layout_ref.current) };
    });
    gesture_ref.current = null;
  }, [device]);

  const end_continuous_edit = useCallback(() => {
    gesture_ref.current = null;
  }, []);

  const begin_continuous_pointer = useCallback((key: string) => {
    gesture_ref.current = { key, at: Date.now(), pointer_active: true, pushed: false };
  }, []);

  const apply_edit = useCallback((transform: (current: PlayerLayout) => PlayerLayout) => {
    gesture_ref.current = null;
    set_histories(current => {
      const stack = current[device] ?? create_history(initial_layout_ref.current);
      const next = push_history(stack, transform(stack.present));
      if (next === stack) return current;
      return { ...current, [device]: next };
    });
  }, [device]);

  const apply_continuous_edit = useCallback((key: string, transform: (current: PlayerLayout) => PlayerLayout) => {
    const now = Date.now();
    const active = gesture_ref.current;
    const should_coalesce = active !== null
      && active.key === key
      && active.pushed
      && (active.pointer_active || now - active.at < CONTINUOUS_COALESCE_MS);

    gesture_ref.current = {
      key,
      at: now,
      pointer_active: active?.key === key ? active.pointer_active : false,
      pushed: true,
    };

    set_histories(current => {
      const stack = current[device] ?? create_history(initial_layout_ref.current);
      const next_value = transform(stack.present);
      const next = should_coalesce ? replace_history(stack, next_value) : push_history(stack, next_value);
      if (next === stack) return current;
      return { ...current, [device]: next };
    });
  }, [device]);

  const undo = useCallback(() => {
    gesture_ref.current = null;
    set_histories(current => {
      const stack = current[device];
      if (!stack) return current;
      const next = undo_history(stack);
      if (next === stack) return current;
      return { ...current, [device]: next };
    });
  }, [device]);

  const redo = useCallback(() => {
    gesture_ref.current = null;
    set_histories(current => {
      const stack = current[device];
      if (!stack) return current;
      const next = redo_history(stack);
      if (next === stack) return current;
      return { ...current, [device]: next };
    });
  }, [device]);

  const range_gesture_props = useCallback((key: string): RangeGestureProps => ({
    onPointerDown: () => begin_continuous_pointer(key),
    onPointerUp: end_continuous_edit,
    onBlur: end_continuous_edit,
  }), [begin_continuous_pointer, end_continuous_edit]);

  const is_device_dirty = useCallback((target_device: DeviceKind): boolean => {
    const stack = histories[target_device];
    if (!stack) return false;
    return stack.present !== initial_by_device.current[target_device];
  }, [histories]);

  const collect_extra_commits = useCallback((): Partial<Record<DeviceKind, PlayerLayout>> => {
    const extra_commits: Partial<Record<DeviceKind, PlayerLayout>> = {};
    for (const entry of DEVICES) {
      const stack = histories[entry.value];
      if (!stack) continue;
      if (stack.present !== initial_by_device.current[entry.value]) {
        extra_commits[entry.value] = stack.present;
      }
    }
    return extra_commits;
  }, [histories]);

  return {
    layout,
    layout_ref,
    can_undo: can_undo(history),
    can_redo: can_redo(history),
    apply_edit,
    apply_continuous_edit,
    end_continuous_edit,
    range_gesture_props,
    undo,
    redo,
    is_device_dirty,
    collect_extra_commits,
  };
}

export {
  DEVICES,
  use_editor_history,
  type EditorHistoryController,
  type RangeGestureProps,
};
