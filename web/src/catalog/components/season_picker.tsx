import { ChevronDown } from 'lucide-react';
import { Choices } from '../../ui/choices';
import { season_label } from '../episodes';

export const MAX_CHIP_SEASONS = 6;

export type SeasonPickerMode = 'single' | 'chips' | 'select';

export function season_picker_mode(count: number): SeasonPickerMode {
  if (count < 2) return 'single';
  if (count <= MAX_CHIP_SEASONS) return 'chips';
  return 'select';
}

export function SeasonPicker({ seasons, value, on_change }: { seasons: readonly number[]; value: number; on_change: (season: number) => void }) {
  const mode = season_picker_mode(seasons.length);
  if (mode === 'single') return <span className="season-name">{season_label(value)}</span>;
  if (mode === 'select') return <label className="season-select">
    <select aria-label="Season" value={value} onChange={event => on_change(Number(event.currentTarget.value))}>
      {seasons.map(season => <option key={season} value={season}>{season_label(season)}</option>)}
    </select>
    <span aria-hidden="true">{season_label(value)}</span>
    <ChevronDown aria-hidden="true" />
  </label>;
  return <div className="season-picker">
    <Choices label="Season" look="chips" value={String(value)} on_change={season => on_change(Number(season))}
      options={seasons.map(season => ({ value: String(season), label: season_label(season) }))} />
  </div>;
}
