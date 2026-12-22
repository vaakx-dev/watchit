import { useState } from 'react';
import { is_tv } from '../../platform/android_player';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import { set_binge_preferences, use_binge_preferences } from '../../playback/binge/preferences';
import { reset_device_layout, resolve_device_kind } from '../../playback/player/layout/store';
import { is_touch_player } from '../../playback/player/layout_controls';
import { set_remaining_time, use_remaining_time } from '../../playback/player/remaining_time';
import { SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { Switch } from '../controls/switch';

const PLAYER = IS_DESKTOP
  ? 'This app plays every video directly with mpv, including 4K, HDR and surround sound.'
  : 'This browser plays what it can directly. The server converts the rest as it plays.';

export function PlaybackSection() {
  const remaining = use_remaining_time();
  const binge = use_binge_preferences();
  const [layout_reset_done, set_layout_reset_done] = useState(false);

  async function handle_reset_layout() {
    const tv = await is_tv();
    const device = resolve_device_kind({ touch: is_touch_player(tv), tv, android: IS_ANDROID_TAURI });
    reset_device_layout(device, 'default');
    set_layout_reset_done(true);
  }

  return <SectionFrame title="Playback" intro={PLAYER}>
    <SettingGroup title="Binge watching">
      <SettingRow id="pre-download-next" label="Pre-download next episode" hint="Start buffering the next episode in the background before the current one ends for instant playback.">
        <Switch id="pre-download-next" label="Pre-download next episode" checked={binge.pre_download_next}
          on_change={pre_download_next => set_binge_preferences({ pre_download_next })} />
      </SettingRow>
      <SettingRow id="auto-play-next" label="Auto-play next episode" hint="Automatically start the next episode as soon as credits begin, or when the episode ends.">
        <Switch id="auto-play-next" label="Auto-play next episode" checked={binge.auto_play_next}
          on_change={auto_play_next => set_binge_preferences({ auto_play_next })} />
      </SettingRow>
      <SettingRow id="auto-skip-intros" label="Auto-skip intros" hint="Automatically jump past detected opening credits once per episode.">
        <Switch id="auto-skip-intros" label="Auto-skip intros" checked={binge.auto_skip_intros}
          on_change={auto_skip_intros => set_binge_preferences({ auto_skip_intros })} />
      </SettingRow>
      <SettingRow id="auto-skip-recaps" label="Auto-skip recaps" hint="Automatically jump past detected episode recaps once per episode.">
        <Switch id="auto-skip-recaps" label="Auto-skip recaps" checked={binge.auto_skip_recaps}
          on_change={auto_skip_recaps => set_binge_preferences({ auto_skip_recaps })} />
      </SettingRow>
    </SettingGroup>
    <SettingGroup title="Controls">
      <SettingRow id="remaining-time" label="Show time left" hint="The player clock counts down instead of up. Saved on this device.">
        <Switch id="remaining-time" label="Show time left" checked={remaining} on_change={set_remaining_time} />
      </SettingRow>
      <SettingRow id="reset-player-layout" label="Player layout" hint="Restore default controls, timeline position, and appearance on this device.">
        <button type="button" className="button secondary small" onClick={() => { void handle_reset_layout(); }}>
          {layout_reset_done ? 'Reset to default' : 'Reset layout'}
        </button>
      </SettingRow>
    </SettingGroup>
  </SectionFrame>;
}
