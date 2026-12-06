import { Users } from 'lucide-react';
import type { RoomState } from '../../generated/party/RoomState';
import { waiting_label } from './sync';

export function PartyHud({ state, on_open }: { state: RoomState; on_open: () => void }) {
  const waiting = waiting_label(state);
  return <button type="button" className="party-hud" data-state={waiting ? 'waiting' : 'synced'}
    onClick={on_open} onPointerDown={event => event.stopPropagation()}>
    <span className="party-dot" data-state={waiting ? 'waiting' : 'ready'} aria-hidden="true" />
    <Users aria-hidden="true" />
    <span>{waiting ?? `Party · ${state.peers.length}`}</span>
  </button>;
}
