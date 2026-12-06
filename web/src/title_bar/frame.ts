import { IS_DESKTOP } from '../platform/platform';

export const framed = IS_DESKTOP;

export function mark_frame() {
  if (framed) document.documentElement.classList.add('framed');
}
