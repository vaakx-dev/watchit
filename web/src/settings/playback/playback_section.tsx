import { IS_DESKTOP } from '../../platform/platform';
import { set_binge_preferences, use_binge_preferences } from '../../playback/binge/preferences';
import { set_remaining_time, use_remaining_time } from '../../playback/player/remaining_time';
import { SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { Switch } from '../controls/switch';
import { PlayerLayoutSetting } from './player_layout_setting';

const PLAYER = IS_DESKTOP
  ? 'This app plays every video directly with mpv, including 4K, HDR and surround sound.'
  : 'This browser plays what it can directly. The server converts the rest as it plays.';

export function PlaybackSection() {
  const remaining = use_remaining_time();
  const binge = use_binge_preferences();

  return <SectionFrame title="Playback" intro={PLAYER}>
    <SettingGroup title="Up next">
      <SettingRow id="pre-download-next" label="Pre-download next episode" hint="Buffer the next episode before the current one ends.">
        <Switch id="pre-download-next" label="Pre-download next episode" checked={binge.pre_download_next}
          on_change={pre_download_next => set_binge_preferences({ pre_download_next })} />
      </SettingRow>
      <SettingRow id="auto-play-next" label="Auto-play next episode" hint="Start the next episode when credits begin or playback ends.">
        <Switch id="auto-play-next" label="Auto-play next episode" checked={binge.auto_play_next}
          on_change={auto_play_next => set_binge_preferences({ auto_play_next })} />
      </SettingRow>
    </SettingGroup>
    <SettingGroup title="Auto-skip">
      <SettingRow id="auto-skip-intros" label="Intros" keywords="opening credits">
        <Switch id="auto-skip-intros" label="Auto-skip intros" checked={binge.auto_skip_intros}
          on_change={auto_skip_intros => set_binge_preferences({ auto_skip_intros })} />
      </SettingRow>
      <SettingRow id="auto-skip-recaps" label="Recaps" keywords="episode recap">
        <Switch id="auto-skip-recaps" label="Auto-skip recaps" checked={binge.auto_skip_recaps}
          on_change={auto_skip_recaps => set_binge_preferences({ auto_skip_recaps })} />
      </SettingRow>
    </SettingGroup>
    <SettingGroup title="Controls">
      <SettingRow id="remaining-time" label="Show time left" hint="Count down instead of up on this device.">
        <Switch id="remaining-time" label="Show time left" checked={remaining} on_change={set_remaining_time} />
      </SettingRow>
      <SettingRow id="player-layout" label="Player layout" hint="Pick a preset or customize controls and appearance for this device." wide>
        <PlayerLayoutSetting />
      </SettingRow>
    </SettingGroup>
  </SectionFrame>;
}
