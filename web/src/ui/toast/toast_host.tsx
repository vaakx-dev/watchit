import { X } from 'lucide-react';
import { dismiss_toast, use_toasts } from './toast_store';
import './toast.css';

function ToastHost() {
  const toasts = use_toasts();
  if (!toasts.length) return null;

  return <div className="toast-host" aria-live="polite" aria-atomic="false">
    {toasts.map(toast => (
      <div key={toast.id} className="toast-item" role={toast.tone === 'error' ? 'alert' : 'status'} data-tone={toast.tone}>
        <span className="toast-message">{toast.message}</span>
        {toast.action && (
          <button
            type="button"
            className="toast-action"
            onClick={() => {
              dismiss_toast(toast.id);
              void toast.action?.on_click();
            }}
          >
            {toast.action.label}
          </button>
        )}
        <button type="button" className="toast-close" aria-label="Dismiss notification" onClick={() => dismiss_toast(toast.id)}>
          <X />
        </button>
      </div>
    ))}
  </div>;
}

export { ToastHost };
