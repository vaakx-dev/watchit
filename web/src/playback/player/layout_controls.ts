import { IS_ANDROID_TAURI, type Platform } from '../../platform/platform';

type TopControl = 'sources' | 'party' | 'pin' | 'pip' | 'orientation' | 'lock';
type BottomControl = 'subtitles' | 'episodes' | 'settings' | 'fullscreen';

interface ControlPlacementInput {
  platform: Platform;
  touch: boolean;
  tv?: boolean;
  has_episodes: boolean;
  has_subtitles: boolean;
  pip_supported: boolean;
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
  const top_right: TopControl[] = mobile
    ? [
      'sources',
      'party',
      ...(input.platform === 'android_tauri' && input.pip_supported ? ['pip' as const] : []),
      ...(input.platform === 'android_tauri' ? ['orientation' as const] : []),
      'lock',
    ]
    : [
      'sources',
      'party',
      ...(input.platform === 'desktop' ? ['pin' as const] : []),
      ...(input.pip_supported ? ['pip' as const] : []),
    ];

  const bottom_right: BottomControl[] = [
    ...(input.has_subtitles ? ['subtitles' as const] : []),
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
