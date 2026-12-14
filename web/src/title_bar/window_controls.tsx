import { useRef, type PointerEvent, type RefObject } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { Copy, Minus, Square, X } from 'lucide-react';
import { use_snap_button, type SnapPointer } from './use_snap_button';
import { use_window_state } from './use_window_state';

interface Props {
  active?: boolean;
  maximize_ref?: RefObject<HTMLButtonElement | null>;
  on_pointer_enter?: (event: PointerEvent<HTMLDivElement>) => void;
  on_pointer_leave?: (event: PointerEvent<HTMLDivElement>) => void;
  on_snap_pointer?: (pointer: SnapPointer) => void;
}

export function WindowControls({
  active = true,
  maximize_ref,
  on_pointer_enter,
  on_pointer_leave,
  on_snap_pointer,
}: Props) {
  const window_handle = getCurrentWindow();
  const { maximized, focused } = use_window_state();
  const internal_maximize = useRef<HTMLButtonElement>(null);
  const maximize = maximize_ref ?? internal_maximize;
  const pointer = use_snap_button(maximize, active, on_snap_pointer);

  return <div className="window-controls" data-inactive={!focused || undefined}
    onPointerEnter={on_pointer_enter} onPointerLeave={on_pointer_leave}>
    <button type="button" className="minimize" aria-label="Minimize" title="Minimize" onClick={() => void window_handle.minimize()}>
      <Minus absoluteStrokeWidth strokeWidth={1} />
    </button>
    <button ref={maximize} type="button" className={maximized ? 'restore' : 'maximize'} aria-label={maximized ? 'Restore' : 'Maximize'}
      data-pointer={pointer} onClick={() => void window_handle.toggleMaximize()}>
      {maximized ? <Copy absoluteStrokeWidth strokeWidth={1} /> : <Square absoluteStrokeWidth strokeWidth={1} />}
    </button>
    <button type="button" className="close" aria-label="Close" title="Close" onClick={() => void window_handle.close()}>
      <X absoluteStrokeWidth strokeWidth={1} />
    </button>
  </div>;
}
