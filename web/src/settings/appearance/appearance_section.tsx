import { useEffect, useState } from 'react';
import { Check, Pipette, RotateCcw } from 'lucide-react';
import { error_message } from '../../catalog/client';
import { update_profile } from '../../profiles/api';
import type { Profile } from '../../profiles/types';
import { REGIONS, effective_region, notify_region_changed, type RegionCode } from '../../region/regions';
import {
  ACCENT_PRESETS,
  DEFAULT_ACCENT,
  reset_accent_color,
  set_accent_color,
  use_accent_color,
} from '../../styles/theme';
import { show_toast } from '../../ui/toast/toast_store';
import { SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import './appearance.css';

interface Props {
  profile: Profile;
  on_profile_changed: () => void;
}

export function AppearanceSection({ profile, on_profile_changed }: Props) {
  const accent = use_accent_color();
  const is_preset = ACCENT_PRESETS.some(preset => preset.hex === accent);
  const is_default = accent === DEFAULT_ACCENT;
  const [region, set_region] = useState<RegionCode>(() => effective_region(profile.region));
  const [saving_region, set_saving_region] = useState(false);

  useEffect(() => {
    set_region(effective_region(profile.region));
  }, [profile.id, profile.region]);

  async function handle_region_change(next: RegionCode) {
    if (saving_region || next === region) return;
    const previous = region;
    set_region(next);
    set_saving_region(true);
    try {
      await update_profile(profile.id, { region: next });
      notify_region_changed();
      on_profile_changed();
    } catch (cause: unknown) {
      set_region(previous);
      show_toast({ message: error_message(cause, 'Could not update region.') });
    } finally {
      set_saving_region(false);
    }
  }

  return <SectionFrame title="Appearance" intro="Choose an accent color and regional display titles.">
    <SettingGroup title="Region">
      <SettingRow id="region-select" label="Region" hint="Used for regional movie and series titles." keywords="country locale language regional titles">
        <select
          id="region-select"
          className="region-select"
          value={region}
          disabled={saving_region}
          onChange={event => void handle_region_change(event.target.value as RegionCode)}
        >
          {REGIONS.map(option => (
            <option key={option.code} value={option.code}>{option.label}</option>
          ))}
        </select>
      </SettingRow>
    </SettingGroup>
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
