import { useRef, useState } from 'react';
import { Choices } from '../../ui/choices';
import { NumberInput, type NumberSpec } from '../controls/number_input';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { save_quality, type QualityPreferences } from './api';
import { apply_quality_preset, BYTES_PER_GB, LANGUAGES, QUALITY_PRESETS, quality_preset_of, RESOLUTIONS, STANCES } from './options';

const SIZE: NumberSpec = { id: 'quality-size', label: 'Largest file', hint: 'Bigger releases are hidden.', unit: 'GB', scale: BYTES_PER_GB, min: 0.1, max: 100000, empty: 'No limit' };

type Props = { initial: QualityPreferences; track: <T>(work: Promise<T>) => Promise<T> };

export function QualityForm({ initial, track }: Props) {
  const [quality, set_quality] = useState(initial);
  const committed = useRef(initial);
  const committed_seq = useRef(0);
  const sequence = useRef(0);

  function change(next: QualityPreferences) {
    const request_id = ++sequence.current;
    set_quality(next);
    track(save_quality(next))
      .then(saved => {
        if (request_id > committed_seq.current) {
          committed_seq.current = request_id;
          committed.current = saved;
        }
        if (sequence.current === request_id) set_quality(saved);
      })
      .catch(() => {
        if (sequence.current === request_id) set_quality(committed.current);
      });
  }

  function toggle_language(code: string) {
    const languages = quality.languages.includes(code) ? quality.languages.filter(item => item !== code) : [...quality.languages, code];
    change({ ...quality, languages });
  }

  const preset = quality_preset_of(quality);

  return <>
    <SettingGroup title="Default quality">
      <SettingRow label="Preset" hint="Quickly configure resolution, size limit, and HDR." wide>
        <div className="quality-presets" role="radiogroup" aria-label="Default quality">
          {QUALITY_PRESETS.map(option => <button key={option.value} type="button" className="quality-preset"
            role="radio" aria-checked={preset === option.value}
            onClick={() => change(apply_quality_preset(quality, option.value))}>
            <span className="quality-preset-head">
              <strong>{option.label}</strong>
              {option.recommended && <span className="quality-preset-badge">Recommended</span>}
            </span>
            <span className="quality-preset-desc">{option.description}</span>
          </button>)}
        </div>
      </SettingRow>
    </SettingGroup>
    <SettingGroup title="Video">
      <SettingRow label="Preferred resolution" hint="Used first, then the closest lower one, then higher ones.">
        <Choices label="Preferred resolution" look="segmented" options={RESOLUTIONS} value={quality.resolution}
          on_change={resolution => change({ ...quality, resolution })} />
      </SettingRow>
      <NumberInput spec={SIZE} value={quality.max_size_bytes} on_save={max_size_bytes => change({ ...quality, max_size_bytes })} />
    </SettingGroup>
    <SettingGroup title="Picture">
      <SettingRow label="HDR" hint="Avoided releases go to the bottom of the list.">
        <Choices label="HDR" look="segmented" options={STANCES} value={quality.hdr} on_change={hdr => change({ ...quality, hdr })} />
      </SettingRow>
      <SettingRow label="Dolby Vision" hint="Avoid it if your screen shows Dolby Vision with wrong colours.">
        <Choices label="Dolby Vision" look="segmented" options={STANCES} value={quality.dolby_vision}
          on_change={dolby_vision => change({ ...quality, dolby_vision })} />
      </SettingRow>
      <SettingRow label="Cam and screener releases" hint="Low quality cinema recordings and review copies.">
        <Choices label="Cam and screener releases" look="segmented" value={quality.hide_cam ? 'hide' : 'show'}
          options={[{ value: 'hide', label: 'Hide' }, { value: 'show', label: 'Show last' }]}
          on_change={value => change({ ...quality, hide_cam: value === 'hide' })} />
      </SettingRow>
    </SettingGroup>
    <SettingGroup title="Audio">
      <SettingRow label="Languages" hint="Other languages go lower. Pick none for any language." wide>
        <Choices label="Audio languages" options={LANGUAGES.map(language => ({ ...language, status: quality.languages.includes(language.value) ? 'on' : undefined }))}
          value={quality.languages[0] ?? ''} on_change={toggle_language} />
      </SettingRow>
    </SettingGroup>
  </>;
}
