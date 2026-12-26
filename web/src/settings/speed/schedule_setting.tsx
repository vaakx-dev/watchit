import { useEffect, useState } from 'react';
import type { SpeedSchedule } from '../../torrents/types';
import { SettingRow } from '../controls/setting_row';
import { Switch } from '../controls/switch';

const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];

export function toggle_schedule_day(days: readonly number[], day: number): number[] {
  return days.includes(day) ? days.filter(item => item !== day) : [...days, day].sort((left, right) => left - right);
}

export function ScheduleSetting({ schedule, on_save }: { schedule: SpeedSchedule; on_save: (schedule: SpeedSchedule) => void }) {
  const [draft_days, set_draft_days] = useState<number[] | null>(null);
  const days_key = schedule.days.join(',');

  useEffect(() => {
    set_draft_days(null);
  }, [schedule.enabled, days_key]);

  const days = draft_days ?? schedule.days;
  const change = (next: Partial<SpeedSchedule>) => on_save({ ...schedule, ...next });
  const error = schedule.enabled && !days.length ? 'Pick at least one day.' : '';

  function toggle_day(index: number) {
    const next_days = toggle_schedule_day(days, index);
    if (!next_days.length) {
      set_draft_days([]);
      return;
    }
    set_draft_days(null);
    on_save({ ...schedule, days: next_days });
  }

  return <>
    <SettingRow id="alt-speed-schedule" label="On a schedule" hint="Switches on at the start time and off at the end.">
      <Switch id="alt-speed-schedule" label="Alternative speed on a schedule" checked={schedule.enabled} on_change={enabled => change({ enabled })} />
    </SettingRow>
    {schedule.enabled && <SettingRow label="When" error={error} wide>
      <div className="setting-schedule">
        <span className="setting-times">
          <input type="time" aria-label="From" value={schedule.from} onChange={event => { if (event.target.value) change({ from: event.target.value }); }} />
          <span>to</span>
          <input type="time" aria-label="To" value={schedule.to} onChange={event => { if (event.target.value) change({ to: event.target.value }); }} />
        </span>
        <span className="choices chips" role="group" aria-label="Days">
          {DAYS.map((day, index) => <button type="button" key={day} aria-label={day} title={day} aria-pressed={days.includes(index)}
            onClick={() => toggle_day(index)}>{day.slice(0, 3)}</button>)}
        </span>
      </div>
    </SettingRow>}
  </>;
}
