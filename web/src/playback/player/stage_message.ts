import { percent, speed } from '../../torrents/format';
import type { Transfer } from '../../torrents/types';
import type { EngineState } from '../engine/types';
import type { PlaybackSession } from '../session/types';
import type { PlaySource } from '../sources/types';

type Progress = {
  has_file: boolean;
  session: PlaybackSession | null;
  state: EngineState;
};

type StageLoadingInput = Progress & {
  touch: boolean;
  hud_shown: boolean;
  ending: boolean;
  error: string | null;
  source_kind: PlaySource['kind'];
  start: number;
};

type StageLoadingLayout = {
  message: string | null;
  show_status_card: boolean;
  inline_buffering: boolean;
};

type BufferingPillInput = {
  message: string;
  transfer: Transfer | null;
  switched: string | null;
};

function stage_message({ has_file, session, state }: Progress) {
  if (!has_file) return 'Starting the torrent…';
  if (!session) return 'Preparing playback…';
  if (state.waiting) return 'Loading…';
  return null;
}

function initial_load({ has_file, session, source_kind, state, start }: Pick<StageLoadingInput, 'has_file' | 'session' | 'source_kind' | 'state' | 'start'>) {
  if (!has_file || !session) return true;
  return source_kind === 'torrent' && state.time <= start;
}

type StageHudInput = Omit<StageLoadingInput, 'hud_shown'>;

function can_buffer_inline(input: StageHudInput) {
  return input.touch && !input.ending && !initial_load(input);
}

function stage_locks_hud(input: StageHudInput) {
  return Boolean(input.error) || (stage_message(input) !== null && !can_buffer_inline(input));
}

function stage_loading_layout(input: StageLoadingInput): StageLoadingLayout {
  const message = input.error ? null : stage_message(input);
  const inline_buffering = message !== null && input.hud_shown && can_buffer_inline(input);
  const show_status_card = Boolean(input.error) || (message !== null && !inline_buffering);
  return { message, show_status_card, inline_buffering };
}

function peer_parts(count: number | null) {
  if (count === null) return [];
  return [count === 1 ? '1 peer' : `${count} peers`];
}

function transfer_meta_parts(transfer: Transfer) {
  if (transfer.state === 'completed' || transfer.state === 'seeding') return [];
  const peers = peer_parts(transfer.peers);
  if (transfer.state === 'metadata') return peers;
  return [...peers, speed(transfer.download_bps), percent(transfer.progress)];
}

function buffering_pill_text({ message, transfer, switched }: BufferingPillInput) {
  const meta = transfer ? transfer_meta_parts(transfer) : [];
  if (meta.length > 0) return [message, ...meta].join(' · ');
  if (switched) return [message, switched].join(' · ');
  return message;
}

export { buffering_pill_text, peer_parts, stage_loading_layout, stage_locks_hud, stage_message, transfer_meta_parts };
export type { StageHudInput, StageLoadingInput, StageLoadingLayout };
