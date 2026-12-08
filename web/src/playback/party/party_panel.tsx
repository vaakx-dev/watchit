import { useState, type FormEvent } from 'react';
import { Check, Copy, LogOut, Radio, UserPlus, Users } from 'lucide-react';
import { native_copy_sensitive_text } from '../../platform/android_player';
import { copy_sensitive_text } from '../../platform/desktop_bridge';
import { IS_ANDROID_TAURI } from '../../platform/platform';
import { Switch } from '../../settings/controls/switch';
import type { PartyController } from './use_party';
import './party.css';

export interface PartyPanelProps {
  party: PartyController;
  title_id: string;
  info_hash: string | null;
  duration: number | null;
  default_name: string;
}

function CopyCodeRow({ label, hint, code }: { label: string; hint: string; code: string }) {
  const [copied, set_copied] = useState(false);

  function copy() {
    const write = IS_ANDROID_TAURI ? native_copy_sensitive_text : copy_sensitive_text;
    void write(code).then(ok => {
      if (!ok) return;
      set_copied(true);
      window.setTimeout(() => set_copied(false), 1800);
    }).catch(() => undefined);
  }

  return <div className="party-code-card">
    <div className="party-code-meta">
      <span className="party-code-label">{label}</span>
      <span className="party-code-hint">{hint}</span>
    </div>
    <div className="party-code-row">
      <code className="party-code-value">{code}</code>
      <button type="button" className="button secondary small" onClick={copy}>
        {copied ? <Check /> : <Copy />}
        {copied ? 'Copied' : 'Copy'}
      </button>
    </div>
  </div>;
}

export function PartyPanel({ party, title_id, info_hash, duration, default_name }: PartyPanelProps) {
  const [name, set_name] = useState(party.saved_name || default_name);
  const [join_code, set_join_code] = useState('');
  const [anyone_can_control, set_anyone_can_control] = useState(false);
  const busy = party.status === 'connecting';

  function handle_create(event: FormEvent) {
    event.preventDefault();
    void party.create_party({
      name,
      title_id,
      info_hash,
      duration,
      anyone_can_control,
    });
  }

  function handle_join(event: FormEvent) {
    event.preventDefault();
    void party.join_party({ code: join_code, name });
  }

  if (party.state) {
    const room = party.state;
    return <div className="party-panel">
      <div className="party-section">
        <h3>Invite friends</h3>
        {room.invite_code && <CopyCodeRow label="Invite code" hint="Works on any network" code={room.invite_code} />}
        <CopyCodeRow label="Local / Tailscale code" hint="Fast join on the same network" code={room.short_code} />
      </div>

      <div className="party-section">
        <div className="party-section-head">
          <h3>Watching together</h3>
          <span className="party-count">{room.peers.length}</span>
        </div>
        <ul className="party-peers">
          {room.peers.map(peer => {
            const waiting = peer.waiting || room.waiting_peers.includes(peer.id);
            const is_self = peer.id === party.peer_id;
            const is_room_host = peer.id === room.host_id;
            return <li key={peer.id} className="party-peer">
              <span className="party-dot" data-state={waiting ? 'waiting' : 'ready'} aria-hidden="true" />
              <span className="party-peer-name">{peer.name}</span>
              <span className="party-peer-tags">
                {is_room_host && <span className="party-tag">Host</span>}
                {is_self && <span className="party-tag">You</span>}
                <span className="party-peer-status">{waiting ? 'Buffering' : 'Ready'}</span>
              </span>
            </li>;
          })}
        </ul>
      </div>

      <div className="party-section">
        <div className="party-setting">
          <div>
            <span className="party-setting-title">Anyone can control</span>
            <p className="party-setting-hint">
              {party.is_host
                ? 'Let guests play, pause, seek, and change episodes.'
                : room.anyone_can_control ? 'Everyone can control playback.' : 'Only the host can control playback.'}
            </p>
          </div>
          {party.is_host && <Switch id="party-anyone-control" label="Anyone can control"
            checked={room.anyone_can_control} on_change={party.set_anyone_can_control} />}
        </div>
      </div>

      {party.error && <p className="party-error" role="alert">{party.error}</p>}

      <button type="button" className="button secondary wide party-leave" onClick={party.leave_party}>
        <LogOut />
        Leave Party
      </button>
    </div>;
  }

  return <div className="party-panel">
    <label className="party-field">
      <span>Display name</span>
      <input type="text" maxLength={32} placeholder="Your name" value={name} disabled={busy}
        onChange={event => { set_name(event.target.value); party.clear_error(); }} />
    </label>

    <form className="party-card" onSubmit={handle_create}>
      <div className="party-card-head">
        <Radio aria-hidden="true" />
        <div>
          <h3>Start a Watch Party</h3>
          <p>Share an invite code to stay in sync with friends.</p>
        </div>
      </div>
      <div className="party-setting compact">
        <span className="party-setting-title">Anyone can control</span>
        <Switch id="party-start-anyone" label="Anyone can control" checked={anyone_can_control} on_change={set_anyone_can_control} />
      </div>
      <button type="submit" className="button primary wide" disabled={busy}>
        <Users />
        {busy ? 'Starting…' : 'Start Party'}
      </button>
    </form>

    <form className="party-card" onSubmit={handle_join}>
      <div className="party-card-head">
        <UserPlus aria-hidden="true" />
        <div>
          <h3>Join a Party</h3>
          <p>Paste a WP1 invite code or a short local code.</p>
        </div>
      </div>
      <input type="text" autoCapitalize="characters" autoCorrect="off" spellCheck={false}
        placeholder="WP1-… or K9M-4XQ" value={join_code} disabled={busy}
        onChange={event => { set_join_code(event.target.value); party.clear_error(); }} />
      <button type="submit" className="button secondary wide" disabled={busy || !join_code.trim()}>
        {busy ? 'Joining…' : 'Join Party'}
      </button>
    </form>

    {party.error && <p className="party-error" role="alert">{party.error}</p>}
  </div>;
}
