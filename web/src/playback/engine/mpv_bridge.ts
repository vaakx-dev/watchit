import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { IS_DESKTOP } from '../../platform/platform';

export type MpvValue = string | number | boolean;

export type MpvMessage =
  | ['mpv-command', string[]]
  | ['mpv-set-prop', [string, MpvValue]]
  | ['mpv-observe-prop', string];

type MpvEvent =
  | ['mpv-prop-change', { name: string; data: unknown }]
  | ['mpv-event-ended', { reason: string }];

export const desktop = IS_DESKTOP;

export function mpv_send(msg: MpvMessage) {
  return invoke<void>('mpv_message', { msg });
}

export function mpv_listen(handler: (event: MpvEvent) => void) {
  return listen<MpvEvent>('mpv', event => handler(event.payload));
}
