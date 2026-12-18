import { useCallback, useEffect, useState, type RefObject } from 'react';
import { native_player_enter_pip } from '../../platform/android_player';
import { IS_ANDROID_TAURI } from '../../platform/platform';
import { desktop } from '../engine/mpv_bridge';

interface SafariPipVideo extends HTMLVideoElement {
  webkitPresentationMode?: 'inline' | 'picture-in-picture' | 'fullscreen';
  webkitSupportsPresentationMode?: (mode: string) => boolean;
  webkitSetPresentationMode?: (mode: 'inline' | 'picture-in-picture' | 'fullscreen') => void;
}

export interface PipState {
  supported: boolean;
  active: boolean;
  toggle: () => void;
}

export function use_pip(video_ref: RefObject<HTMLVideoElement | null>, video_key: string | undefined): PipState {
  const [active, set_active] = useState(false);
  const video = video_ref.current as SafariPipVideo | null;
  const standard_supported = !desktop && typeof document !== 'undefined' && Boolean(document.pictureInPictureEnabled);
  const safari_supported = !desktop && Boolean(video?.webkitSupportsPresentationMode?.('picture-in-picture'));
  const supported = IS_ANDROID_TAURI || standard_supported || safari_supported;

  useEffect(() => {
    const element = video_ref.current as SafariPipVideo | null;
    if (!element || desktop || IS_ANDROID_TAURI) return;
    set_active(false);
    const on_enter = () => set_active(true);
    const on_leave = () => set_active(false);
    const on_safari = () => set_active(element.webkitPresentationMode === 'picture-in-picture');
    element.addEventListener('enterpictureinpicture', on_enter);
    element.addEventListener('leavepictureinpicture', on_leave);
    element.addEventListener('webkitpresentationmodechanged', on_safari);
    return () => {
      element.removeEventListener('enterpictureinpicture', on_enter);
      element.removeEventListener('leavepictureinpicture', on_leave);
      element.removeEventListener('webkitpresentationmodechanged', on_safari);
    };
  }, [video_ref, video_key]);

  const toggle = useCallback(() => {
    if (IS_ANDROID_TAURI) {
      void native_player_enter_pip().catch(() => undefined);
      return;
    }
    const element = video_ref.current as SafariPipVideo | null;
    if (!element || desktop) return;
    if (document.pictureInPictureElement === element) {
      void document.exitPictureInPicture().catch(() => undefined);
      return;
    }
    if (typeof element.requestPictureInPicture === 'function' && document.pictureInPictureEnabled) {
      void element.requestPictureInPicture().catch(() => undefined);
      return;
    }
    if (element.webkitSupportsPresentationMode?.('picture-in-picture')) {
      const next = element.webkitPresentationMode === 'picture-in-picture' ? 'inline' : 'picture-in-picture';
      element.webkitSetPresentationMode?.(next);
    }
  }, [video_ref]);

  return { supported, active, toggle };
}
