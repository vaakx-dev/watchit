import { useEffect } from 'react';
import { X } from 'lucide-react';
import { register_back_handler } from '../../navigation/back_handler';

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
  useEffect(() => register_back_handler(() => {
    on_close();
    return true;
  }), [on_close]);

  return <div className="shortcuts-backdrop" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title"
    onPointerDown={event => { event.stopPropagation(); if (event.target === event.currentTarget) on_close(); }}>
    <div className="shortcuts-card">
      <header className="shortcuts-head">
        <h2 id="shortcuts-title">Keyboard shortcuts</h2>
        <button type="button" className="icon-button small ghost" aria-label="Close shortcuts" onClick={on_close}><X /></button>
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
