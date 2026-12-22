import { IS_ANDROID_TAURI, type Platform } from '../../platform/platform';

type TopControl = 'sources' | 'party' | 'pin' | 'lock';
type BottomControl = 'subtitles' | 'episodes' | 'settings' | 'fullscreen';

interface ControlPlacementInput {
  platform: Platform;
  touch: boolean;
  tv?: boolean;
  has_episodes: boolean;
}

interface ControlPlacement {
  top_right: TopControl[];
  bottom_right: BottomControl[];
}

function is_touch_player(tv = false): boolean {
  if (tv) return false;
  if (IS_ANDROID_TAURI) return true;
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
  return window.matchMedia('(pointer: coarse)').matches;
}

function player_control_placement(input: ControlPlacementInput): ControlPlacement {
  const mobile = !input.tv && (input.platform === 'android_tauri' || input.touch);
  const top_right: TopControl[] = ['sources', 'party'];
  if (!mobile && input.platform === 'desktop') top_right.push('pin');
  if (mobile) top_right.push('lock');
  const bottom_right: BottomControl[] = [
    'subtitles',
    ...(input.has_episodes ? ['episodes' as const] : []),
    'settings',
    ...(input.platform === 'android_tauri' ? [] : ['fullscreen' as const]),
  ];

  return { top_right, bottom_right };
}

export {
  is_touch_player,
  player_control_placement,
  type BottomControl,
  type ControlPlacement,
  type ControlPlacementInput,
  type TopControl,
};
