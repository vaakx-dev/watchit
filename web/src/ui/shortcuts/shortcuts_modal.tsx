import { Fragment, useEffect, useRef } from 'react';
import { X } from 'lucide-react';
import { register_back_handler } from '../../navigation/back_handler';
import { trap_tab_key } from '../focus_trap';
import { close_open_sheets } from '../sheet/sheet';
import './shortcuts_modal.css';

interface ShortcutRow {
  label: string;
  alternatives: string[][];
}

interface ShortcutGroup {
  title: string;
  rows: ShortcutRow[];
}

const SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    title: 'Navigation',
    rows: [
      { label: 'Open command palette', alternatives: [['Ctrl', 'K'], ['⌘', 'K']] },
      { label: 'Focus search', alternatives: [['/']] },
      { label: 'Show keyboard shortcuts', alternatives: [['?']] },
      { label: 'Close dialog or menu', alternatives: [['Esc']] },
    ],
  },
  {
    title: 'Playback',
    rows: [
      { label: 'Play or pause', alternatives: [['Space'], ['K']] },
      { label: 'Seek backward or forward', alternatives: [['←'], ['→']] },
      { label: 'Jump 10 seconds', alternatives: [['J'], ['L']] },
      { label: 'Toggle fullscreen', alternatives: [['F']] },
      { label: 'Toggle mute', alternatives: [['M']] },
      { label: 'Toggle subtitles', alternatives: [['C']] },
    ],
  },
];

function ShortcutsModal({ open, on_close }: { open: boolean; on_close: () => void }) {
  const dialog_ref = useRef<HTMLDivElement>(null);
  const close_ref = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    close_open_sheets();
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const frame = requestAnimationFrame(() => (close_ref.current ?? dialog_ref.current)?.focus({ preventScroll: true }));
    return () => {
      cancelAnimationFrame(frame);
      previous?.focus({ preventScroll: true });
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    return register_back_handler(() => {
      on_close();
      return true;
    }, 'dialog');
  }, [open, on_close]);

  if (!open) return null;

  return <div className="shortcuts-backdrop" role="presentation" onPointerDown={event => {
    if (event.target === event.currentTarget) on_close();
  }}>
    <div
      ref={dialog_ref}
      className="shortcuts-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="shortcuts-dialog-title"
      tabIndex={-1}
      onKeyDown={event => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopPropagation();
          on_close();
          return;
        }
        if (event.key === 'Tab' && dialog_ref.current) {
          trap_tab_key(dialog_ref.current, event);
        }
      }}
    >
      <div className="shortcuts-head">
        <h2 id="shortcuts-dialog-title">Keyboard shortcuts</h2>
        <button ref={close_ref} type="button" className="icon-button small ghost" aria-label="Close" onClick={on_close}>
          <X />
        </button>
      </div>
      <div className="shortcuts-body">
        {SHORTCUT_GROUPS.map(group => <section key={group.title} className="shortcuts-group">
          <h3>{group.title}</h3>
          <dl className="shortcuts-list">
            {group.rows.map(row => <div key={row.label} className="shortcuts-row">
              <dt>{row.label}</dt>
              <dd>
                {row.alternatives.map((combo, alt_index) => <Fragment key={alt_index}>
                  {alt_index > 0 && <span className="shortcuts-or">or</span>}
                  <span className="shortcuts-combo">
                    {combo.map((key, key_index) => <kbd key={key_index} className="keycap">{key}</kbd>)}
                  </span>
                </Fragment>)}
              </dd>
            </div>)}
          </dl>
        </section>)}
      </div>
    </div>
  </div>;
}

export { ShortcutsModal };
