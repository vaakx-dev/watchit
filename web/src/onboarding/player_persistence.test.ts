import { beforeEach, describe, expect, it } from 'vitest';
import { set_control_visible } from '../playback/player/layout/operations';
import { build_preset_layout } from '../playback/player/layout/presets';
import { get_layout_store, reload_layout_store, set_active_layout, STORAGE_KEY } from '../playback/player/layout/store';
import { commit_onboarding_player_preset, initial_onboarding_preset } from './player_persistence';

function install_storage() {
  const map = new Map<string, string>();
  const storage = {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => { map.set(key, value); },
    removeItem: (key: string) => { map.delete(key); },
    clear: () => { map.clear(); },
  };
  Object.defineProperty(globalThis, 'localStorage', { value: storage, configurable: true });
  return storage;
}

describe('onboarding player preset persistence', () => {
  beforeEach(() => {
    install_storage();
    reload_layout_store();
  });

  it('persists the chosen preset for the target device without changing other devices', async () => {
    const mobile_custom = set_control_visible(build_preset_layout('vlc', 'mobile'), 'speed', true);
    set_active_layout('mobile', mobile_custom);

    const saved_device = await commit_onboarding_player_preset('netflix', 'desktop');
    expect(saved_device).toBe('desktop');
    expect(get_layout_store().desktop.active.preset).toBe('netflix');
    expect(get_layout_store().mobile.active).toEqual(mobile_custom);

    reload_layout_store();
    expect(get_layout_store().desktop.active.preset).toBe('netflix');
    expect(get_layout_store().mobile.active.preset).toBe('vlc');
    expect(globalThis.localStorage.getItem(STORAGE_KEY)).toContain('"preset":"netflix"');
  });

  it('reads the current active preset for a device without mutating stored layouts', () => {
    const custom_desktop = set_control_visible(build_preset_layout('youtube', 'desktop'), 'pip', true);
    set_active_layout('desktop', custom_desktop);

    expect(initial_onboarding_preset('desktop')).toBe('youtube');
    expect(initial_onboarding_preset('mobile')).toBe('default');
    expect(get_layout_store().desktop.active).toEqual(custom_desktop);
  });
});
