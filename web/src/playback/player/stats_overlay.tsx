import { X } from 'lucide-react';
import { peer_parts } from './stage_message';
import { speed as format_speed } from '../../torrents/format';
import type { Transfer } from '../../torrents/types';
import type { Engine, EngineState } from '../engine/types';
import type { PlaybackSession } from '../session/types';

function buffered_ahead(state: EngineState): number {
  const ahead = state.buffered.reduce((max, range) => {
    if (range.end > state.time && range.start <= state.time + 1) return Math.max(max, range.end - state.time);
    return max;
  }, 0);
  return Math.max(0, Math.round(ahead * 10) / 10);
}

function engine_label(kind: Engine['kind'] | undefined): string {
  if (kind === 'mpv') return 'Desktop mpv';
  if (kind === 'android') return 'Android Media3';
  return 'Browser HTML5';
}

function StatsOverlay({ engine_kind, state, session, transfer, on_close }: {
  engine_kind: Engine['kind'] | undefined;
  state: EngineState;
  session: PlaybackSession | null;
  transfer: Transfer | null;
  on_close: () => void;
}) {
  const video = session?.video;
  const resolution = video ? `${video.width}×${video.height}` : 'Native';
  const codec = video?.codec?.toUpperCase() ?? 'Auto';
  const mode = session ? `${session.mode} (${session.protocol})` : 'Initializing';

  return <aside className="stats-overlay" aria-label="Stats for nerds" onPointerDown={event => event.stopPropagation()}>
    <header className="stats-head">
      <strong>Stats for Nerds</strong>
      <button type="button" className="icon-button small ghost" aria-label="Close stats" onClick={on_close}><X /></button>
    </header>
    <dl className="stats-rows">
      <div><dt>Engine</dt><dd>{engine_label(engine_kind)}</dd></div>
      <div><dt>Mode</dt><dd>{mode}</dd></div>
      <div><dt>Video</dt><dd>{resolution} · {codec}</dd></div>
      <div><dt>Speed</dt><dd>{state.speed}x</dd></div>
      <div><dt>Buffered</dt><dd>{buffered_ahead(state)}s ahead</dd></div>
      {transfer && (
        <div><dt>Torrent</dt><dd>{[format_speed(transfer.download_bps), ...peer_parts(transfer.peers)].join(' · ')}</dd></div>
      )}
    </dl>
  </aside>;
}

export { buffered_ahead, StatsOverlay };
