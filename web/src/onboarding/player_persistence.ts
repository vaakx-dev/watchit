import { useEffect, useState } from 'react';
import { is_tv } from '../platform/android_player';
import { IS_ANDROID_TAURI } from '../platform/platform';
import { get_layout_store, reset_device_layout, resolve_device_kind } from '../playback/player/layout/store';
import type { DeviceKind, PresetId } from '../playback/player/layout/types';
import { is_touch_player } from '../playback/player/layout_controls';

function detect_sync_player_device(): DeviceKind {
  return resolve_device_kind({
    touch: is_touch_player(false),
    tv: false,
    android: IS_ANDROID_TAURI,
  });
}

async function detect_onboarding_player_device(): Promise<DeviceKind> {
  const tv = await is_tv();
  return resolve_device_kind({
    touch: is_touch_player(tv),
    tv,
    android: IS_ANDROID_TAURI,
  });
}

function use_onboarding_player_device(): DeviceKind {
  const [device, set_device] = useState<DeviceKind>(() => detect_sync_player_device());

  useEffect(() => {
    let alive = true;
    void detect_onboarding_player_device().then(resolved => {
      if (alive) set_device(resolved);
    });
    return () => { alive = false; };
  }, []);

  return device;
}

function initial_onboarding_preset(device: DeviceKind = detect_sync_player_device()): PresetId {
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
};
