import { Check, Pipette, RotateCcw } from 'lucide-react';
import {
  ACCENT_PRESETS,
  DEFAULT_ACCENT,
  reset_accent_color,
  set_accent_color,
  use_accent_color,
} from '../../styles/theme';
import { SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import './appearance.css';

export function AppearanceSection() {
  const accent = use_accent_color();
  const is_preset = ACCENT_PRESETS.some(preset => preset.hex === accent);
  const is_default = accent === DEFAULT_ACCENT;

  return <SectionFrame title="Appearance" intro="Choose an accent color for switches, progress bars, focus rings, and active controls.">
    <SettingGroup title="Theme">
      <SettingRow id="accent-custom" label="Accent color" hint="Changes apply immediately across the app and player." wide>
        <div className="accent-picker">
          <div className="accent-presets" role="radiogroup" aria-label="Accent color presets">
            {ACCENT_PRESETS.map(preset => {
              const selected = accent === preset.hex;
              return <button
                key={preset.id}
                type="button"
                role="radio"
                aria-checked={selected}
                className="accent-swatch"
                onClick={() => set_accent_color(preset.hex)}
              >
                <span className="accent-dot" style={{ background: preset.hex }}>
                  {selected && <Check aria-hidden="true" />}
                </span>
                <span>{preset.label}</span>
              </button>;
            })}
          </div>
          <div className="accent-custom-row">
            <label className="accent-custom-trigger" data-active={!is_preset || undefined}>
              <input
                id="accent-custom"
                type="color"
                value={accent}
                onChange={event => set_accent_color(event.target.value)}
                aria-label="Custom accent color"
              />
              <span className="accent-dot" style={{ background: accent }}>
                <Pipette aria-hidden="true" />
              </span>
              <span className="accent-custom-label">Custom</span>
              <code className="accent-hex">{accent.toUpperCase()}</code>
            </label>
            <button type="button" className="button secondary small" disabled={is_default} onClick={reset_accent_color}>
              <RotateCcw aria-hidden="true" />
              Reset
            </button>
          </div>
        </div>
      </SettingRow>
    </SettingGroup>
  </SectionFrame>;
}
