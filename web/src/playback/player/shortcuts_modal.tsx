import { useEffect, useRef } from 'react';
import { X } from 'lucide-react';
import { register_back_handler } from '../../navigation/back_handler';

const FOCUSABLE_SELECTOR = 'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

const SHORTCUT_ROWS: readonly { keys: string; action: string }[] = [
  { keys: 'Space / K', action: 'Play or pause' },
  { keys: '← / → or J / L', action: 'Seek -10s / +10s' },
  { keys: 'Shift + ← / →', action: 'Fine seek -3s / +3s' },
  { keys: '0 – 9', action: 'Jump to 0% – 90%' },
  { keys: '↑ / ↓ or Wheel', action: 'Volume up / down' },
  { keys: 'M', action: 'Mute or unmute' },
  { keys: '< / >', action: 'Slower / faster speed' },
  { keys: 'Hold surface', action: 'Temporary 2x speed' },
  { keys: 'F / F11', action: 'Toggle fullscreen' },
  { keys: 'Shift + F10', action: 'Advanced tools' },
  { keys: 'Shift + E', action: 'Customize player layout' },
  { keys: 'P', action: 'Mini player' },
  { keys: 'I', action: 'Stats for nerds' },
  { keys: 'C / S / A', action: 'Subtitles / sub menu / audio' },
  { keys: '[ / ]', action: 'Subtitle sync -0.25s / +0.25s' },
  { keys: 'Shift + N', action: 'Next episode' },
  { keys: '? / Esc', action: 'Toggle shortcuts / close' },
];

function ShortcutsModal({ on_close, pip_supported }: { on_close: () => void; pip_supported: boolean }) {
  const card_ref = useRef<HTMLDivElement>(null);
  const close_ref = useRef<HTMLButtonElement>(null);

  useEffect(() => register_back_handler(() => {
    on_close();
    return true;
  }), [on_close]);

  useEffect(() => {
    const previous_focus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    close_ref.current?.focus();

    function handle_keydown(event: KeyboardEvent) {
      if (event.key !== 'Tab') return;
      const card = card_ref.current;
      if (!card) return;
      const focusable = Array.from(card.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
      if (focusable.length === 0) {
        event.preventDefault();
        return;
      }
      const first = focusable[0]!;
      const last = focusable[focusable.length - 1]!;
      const active = document.activeElement;
      if (event.shiftKey) {
        if (active === first || !card.contains(active)) {
          event.preventDefault();
          last.focus();
        }
        return;
      }
      if (active === last || !card.contains(active)) {
        event.preventDefault();
        first.focus();
      }
    }

    document.addEventListener('keydown', handle_keydown);
    return () => {
      document.removeEventListener('keydown', handle_keydown);
      if (previous_focus?.isConnected) previous_focus.focus();
    };
  }, []);

  return <div className="shortcuts-backdrop" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title"
    onPointerDown={event => { event.stopPropagation(); if (event.target === event.currentTarget) on_close(); }}>
    <div ref={card_ref} className="shortcuts-card">
      <header className="shortcuts-head">
        <h2 id="shortcuts-title">Keyboard shortcuts</h2>
        <button ref={close_ref} type="button" className="icon-button small ghost" aria-label="Close shortcuts" onClick={on_close}><X /></button>
      </header>
      <dl className="shortcuts-grid">
        {SHORTCUT_ROWS.filter(row => row.keys !== 'P' || pip_supported).map(row => (
          <div className="shortcuts-row" key={row.keys}>
            <dt><kbd>{row.keys}</kbd></dt>
            <dd>{row.action}</dd>
          </div>
        ))}
      </dl>
    </div>
  </div>;
}

export { SHORTCUT_ROWS, ShortcutsModal };
