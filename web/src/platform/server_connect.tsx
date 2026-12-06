import { useEffect, useState, type FormEvent } from 'react';
import { Server } from 'lucide-react';
import { error_message } from '../catalog/client';
import { SettingGroup } from '../settings/controls/setting_group';
import { SettingRow } from '../settings/controls/setting_row';
import { Brand } from '../shell/brand';
import { clear_server_url, normalize_server_url, read_server_url, set_server_url } from './platform';
import './server_connect.css';

export function ServerConnectScreen() {
  const [value, set_value] = useState('');
  const [busy, set_busy] = useState(false);
  const [error, set_error] = useState<string | null>(null);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const check = normalize_server_url(value);
    if (!check.ok) {
      set_error(check.error);
      return;
    }
    set_busy(true);
    set_error(null);
    try {
      await set_server_url(check.url);
    } catch (cause) {
      set_error(error_message(cause));
      set_busy(false);
    }
  }

  return <main className="server-connect page-gutter">
    <div className="server-connect-card">
      <Brand />
      <div className="server-connect-head">
        <Server className="server-connect-icon" aria-hidden="true" />
        <h1>Connect to Watchit Server</h1>
        <p>Enter your home PC&apos;s LAN address or Tailscale HTTPS URL.</p>
      </div>
      <form className="server-connect-form" onSubmit={event => void submit(event)}>
        <label className="server-connect-field">
          <span>Server address</span>
          <input type="url" inputMode="url" autoCapitalize="none" autoCorrect="off" spellCheck={false}
            placeholder="http://192.168.1.50:3000" value={value} disabled={busy}
            onChange={event => { set_value(event.target.value); set_error(null); }} />
        </label>
        {error && <p className="server-connect-error" role="alert">{error}</p>}
        <button type="submit" className="button primary wide" disabled={busy}>
          {busy ? 'Connecting…' : 'Connect'}
        </button>
      </form>
    </div>
  </main>;
}

export function ServerConnectionGroup() {
  const [current, set_current] = useState<string | null>(null);
  const [editing, set_editing] = useState(false);
  const [draft, set_draft] = useState('');
  const [busy, set_busy] = useState(false);
  const [error, set_error] = useState<string | null>(null);

  useEffect(() => {
    void read_server_url().then(url => {
      set_current(url);
      if (url) set_draft(url);
    }).catch(() => undefined);
  }, []);

  async function save(event: FormEvent) {
    event.preventDefault();
    const check = normalize_server_url(draft);
    if (!check.ok) {
      set_error(check.error);
      return;
    }
    set_busy(true);
    set_error(null);
    try {
      await set_server_url(check.url);
    } catch (cause) {
      set_error(error_message(cause));
      set_busy(false);
    }
  }

  async function disconnect() {
    set_busy(true);
    set_error(null);
    try {
      await clear_server_url();
    } catch (cause) {
      set_error(error_message(cause));
      set_busy(false);
    }
  }

  return <SettingGroup title="Server connection">
    <SettingRow label="Connected server" hint={current ?? window.location.origin}>
      <button type="button" className="button secondary small" onClick={() => set_editing(open => !open)}>
        {editing ? 'Cancel' : 'Switch server'}
      </button>
    </SettingRow>
    {editing && <form className="server-switch-form" onSubmit={event => void save(event)}>
      <input type="url" inputMode="url" autoCapitalize="none" autoCorrect="off" spellCheck={false}
        placeholder="http://192.168.1.50:3000" value={draft} disabled={busy}
        onChange={event => { set_draft(event.target.value); set_error(null); }} />
      <div className="server-switch-actions">
        <button type="submit" className="button primary small" disabled={busy}>
          {busy ? 'Connecting…' : 'Save & reconnect'}
        </button>
        <button type="button" className="button ghost small" disabled={busy} onClick={() => void disconnect()}>
          Clear saved server
        </button>
      </div>
      {error && <p className="server-connect-error" role="alert">{error}</p>}
    </form>}
  </SettingGroup>;
}
