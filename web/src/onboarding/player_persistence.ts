import { useEffect, useMemo, useState } from 'react';
import { is_tv } from '../platform/android_player';
import { IS_ANDROID_TAURI } from '../platform/platform';
import { get_layout_store, reset_device_layout, resolve_device_kind } from '../playback/player/layout/store';
import type { DeviceKind, PresetId } from '../playback/player/layout/types';
import { is_touch_player } from '../playback/player/layout_controls';

function resolve_player_device(tv: boolean): { device: DeviceKind; touch: boolean } {
  const touch = is_touch_player(tv);
  return {
    device: resolve_device_kind({ touch, tv, android: IS_ANDROID_TAURI }),
    touch,
  };
}

async function detect_onboarding_player_device(): Promise<DeviceKind> {
  return resolve_player_device(await is_tv()).device;
}

function use_player_device(): { device: DeviceKind; touch: boolean } {
  const [tv, set_tv] = useState(false);

  useEffect(() => {
    let alive = true;
    void is_tv().then(value => {
      if (alive) set_tv(value);
    });
    return () => { alive = false; };
  }, []);

  return useMemo(() => resolve_player_device(tv), [tv]);
}

function use_onboarding_player_device(): DeviceKind {
  return use_player_device().device;
}

function initial_onboarding_preset(device: DeviceKind = resolve_player_device(false).device): PresetId {
  return get_layout_store()[device].active.preset;
}

async function commit_onboarding_player_preset(preset: PresetId, device?: DeviceKind): Promise<DeviceKind> {
  const target = device ?? await detect_onboarding_player_device();
  reset_device_layout(target, preset);
  return target;
}

export {
  commit_onboarding_player_preset,
  detect_onboarding_player_device,
  initial_onboarding_preset,
  use_onboarding_player_device,
  use_player_device,
};
