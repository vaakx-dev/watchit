import { useEffect, useRef, type ReactNode } from 'react';
import { register_back_handler } from '../navigation/back_handler';
import { close_open_sheets } from './sheet/sheet';

interface ConfirmDialogProps {
  title: string;
  body: ReactNode;
  confirm_label: string;
  cancel_label?: string;
  busy?: boolean;
  on_confirm: () => void;
  on_cancel: () => void;
}

function ConfirmDialog({
  title,
  body,
  confirm_label,
  cancel_label = 'Cancel',
  busy = false,
  on_confirm,
  on_cancel,
}: ConfirmDialogProps) {
  const cancel_ref = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    close_open_sheets();
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    cancel_ref.current?.focus({ preventScroll: true });
    return () => {
      previous?.focus({ preventScroll: true });
    };
  }, []);

  useEffect(() => {
    const on_key = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !busy) {
        event.preventDefault();
        event.stopPropagation();
        on_cancel();
      }
    };
    window.addEventListener('keydown', on_key, true);
    const unregister = register_back_handler(() => {
      if (busy) return true;
      on_cancel();
      return true;
    }, 'dialog');
    return () => {
      window.removeEventListener('keydown', on_key, true);
      unregister();
    };
  }, [busy, on_cancel]);

  return <div className="confirm-backdrop" role="presentation" onPointerDown={event => {
    if (event.target === event.currentTarget && !busy) on_cancel();
  }}>
    <div className="confirm-dialog" role="alertdialog" aria-modal="true" aria-labelledby="confirm-dialog-title">
      <h2 id="confirm-dialog-title">{title}</h2>
      <div className="confirm-body">{body}</div>
      <div className="confirm-actions">
        <button ref={cancel_ref} type="button" className="button secondary small" disabled={busy} onClick={on_cancel}>
          {cancel_label}
        </button>
        <button type="button" className="button primary small" disabled={busy} onClick={on_confirm}>
          {confirm_label}
        </button>
      </div>
    </div>
  </div>;
}

export { ConfirmDialog, type ConfirmDialogProps };
