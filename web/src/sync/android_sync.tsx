import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { RefreshCw, Unlink } from 'lucide-react';
import { error_message } from '../catalog/client';
import { IS_ANDROID_TAURI } from '../platform/platform';
import { SettingGroup } from '../settings/controls/setting_group';
import { SettingRow } from '../settings/controls/setting_row';
import { Switch } from '../settings/controls/switch';
import {
  build_code_pair_request,
  build_manual_pair_request,
  connection_pill,
  fetch_sync_status,
  format_sync_timestamp,
  pair_with_pc,
  trigger_sync_now,
  unpair_pc,
  update_sync_config,
  type SyncStatus,
} from './api';
import './sync.css';

const DEFAULT_STATUS: SyncStatus = {
  paired: false,
  connection: 'offline',
  pc_name: null,
  lan_url: null,
  tailscale_url: null,
  active_url: null,
  last_synced_at: null,
  prefer_pc_on_lan: true,
  syncing: false,
  error: null,
};

export function AndroidSync() {
  const [status, set_status] = useState<SyncStatus>(DEFAULT_STATUS);
  const [loading, set_loading] = useState(true);
  const [action, set_action] = useState<'pair' | 'sync' | 'preference' | 'unpair' | null>(null);
  const busy = action !== null;
  const [error, set_error] = useState<string | null>(null);
  const [manual, set_manual] = useState(false);
  const [code, set_code] = useState('');
  const [lan_url, set_lan_url] = useState('');
  const [tailscale_url, set_tailscale_url] = useState('');

  const refresh = useCallback(async (signal: AbortSignal) => {
    try {
      const next = await fetch_sync_status(signal);
      if (signal.aborted) return;
      set_status(next);
      set_error(next.error);
    } catch (cause) {
      if (!signal.aborted) set_error(error_message(cause));
    } finally {
      if (!signal.aborted) set_loading(false);
    }
  }, []);

  useEffect(() => {
    if (busy || (!loading && !status.syncing)) return;
    const controller = new AbortController();
    const timeout = window.setTimeout(() => void refresh(controller.signal), loading ? 0 : 1000);
    return () => {
      window.clearTimeout(timeout);
      controller.abort();
    };
  }, [busy, loading, status, refresh]);

  useEffect(() => {
    if (!IS_ANDROID_TAURI || busy) return;
    const controller = new AbortController();
    let stop: (() => void) | null = null;
    void listen('network-changed', () => {
      if (!controller.signal.aborted) void refresh(controller.signal);
    }).then(unlisten => {
      if (controller.signal.aborted) unlisten();
      else stop = unlisten;
    }).catch(() => undefined);
    return () => {
      controller.abort();
      stop?.();
    };
  }, [busy, refresh]);

  async function submit_pair(event: FormEvent) {
    event.preventDefault();
    const check = manual
      ? build_manual_pair_request({ lan_url, tailscale_url, pairing_code: code })
      : build_code_pair_request(code);
    if (!check.ok) {
      set_error(check.error);
      return;
    }
    set_action('pair');
    set_error(null);
    try {
      const next = await pair_with_pc(check.payload);
      if (next.error || !next.paired) {
        set_error(next.error ?? 'Could not pair with this PC.');
        return;
      }
      set_status(next);
      set_code('');
    } catch (cause) {
      set_error(error_message(cause));
    } finally {
      set_action(null);
    }
  }

  async function sync_now() {
    set_action('sync');
    set_error(null);
    try {
      const next = await trigger_sync_now();
      set_status(next);
      set_error(next.error);
    } catch (cause) {
      set_error(error_message(cause));
    } finally {
      set_action(null);
    }
  }

  async function toggle_prefer_pc(checked: boolean) {
    set_action('preference');
    set_status(current => ({ ...current, prefer_pc_on_lan: checked }));
    set_error(null);
    try {
      const next = await update_sync_config({ prefer_pc_on_lan: checked });
      set_status(next);
      set_error(next.error);
    } catch (cause) {
      set_status(current => ({ ...current, prefer_pc_on_lan: !checked }));
      set_error(error_message(cause));
    } finally {
      set_action(null);
    }
  }

  async function handle_unpair() {
    set_action('unpair');
    set_error(null);
    try {
      await unpair_pc();
      set_status(DEFAULT_STATUS);
    } catch (cause) {
      set_error(error_message(cause));
    } finally {
      set_action(null);
    }
  }

  const pill = connection_pill(status);

  return <SettingGroup title="Sync with PC" intro="Optional. Watchit works fully standalone on your phone. Pair your home PC to sync watch history and stream or copy finished PC downloads.">
    <SettingRow label="Connection" hint={status.paired ? (status.active_url ?? status.pc_name ?? 'Paired PC') : 'Running standalone on this device.'}>
      <span className="sync-pill" data-tone={pill.tone}>
        <span className="sync-pill-dot" aria-hidden="true" />
        <span>{loading ? 'Checking…' : pill.label}</span>
      </span>
    </SettingRow>

    {!loading && (status.paired ? <>
      <SettingRow label="Last synced" hint={format_sync_timestamp(status.last_synced_at)}>
        <button type="button" className="button secondary small" disabled={busy || status.syncing} onClick={() => void sync_now()}>
          <RefreshCw />{action === 'sync' || status.syncing ? 'Syncing…' : 'Sync now'}
        </button>
      </SettingRow>
      <SettingRow label="Prefer PC on Home Wi-Fi" hint="Stream directly from your PC when on the same Wi-Fi instead of torrenting on your phone.">
        <Switch label="Prefer PC on Home Wi-Fi" checked={status.prefer_pc_on_lan} disabled={busy} on_change={checked => void toggle_prefer_pc(checked)} />
      </SettingRow>
      <SettingRow label="Paired PC" hint={status.pc_name ?? status.lan_url ?? status.tailscale_url ?? 'Connected PC'}>
        <button type="button" className="button ghost small" disabled={busy} onClick={() => void handle_unpair()}>
          <Unlink />Unpair
        </button>
      </SettingRow>
    </> : <form className="sync-form" onSubmit={event => void submit_pair(event)}>
      <div className="sync-field">
        <label htmlFor="sync-pair-code">Pairing code</label>
        <input
          id="sync-pair-code"
          type="text"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          placeholder="Paste pairing code from PC Settings"
          value={code}
          disabled={busy}
          onChange={event => { set_code(event.target.value); set_error(null); }}
        />
      </div>
      {manual && <div className="sync-manual-fields">
        <div className="sync-field">
          <label htmlFor="sync-lan-url">Home Wi-Fi URL</label>
          <input
            id="sync-lan-url"
            type="text"
            inputMode="url"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            placeholder="http://192.168.1.50:3000"
            value={lan_url}
            disabled={busy}
            onChange={event => { set_lan_url(event.target.value); set_error(null); }}
          />
        </div>
        <div className="sync-field">
          <label htmlFor="sync-tailscale-url">Tailscale URL</label>
          <input
            id="sync-tailscale-url"
            type="text"
            inputMode="url"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            placeholder="https://my-pc.tailnet.ts.net"
            value={tailscale_url}
            disabled={busy}
            onChange={event => { set_tailscale_url(event.target.value); set_error(null); }}
          />
        </div>
      </div>}
      <div className="sync-form-actions">
        <button type="submit" className="button primary small" disabled={busy}>
          {busy ? 'Pairing…' : 'Pair with PC'}
        </button>
        <button type="button" className="button ghost small" disabled={busy} onClick={() => { set_manual(value => !value); set_error(null); }}>
          {manual ? 'Use code addresses' : 'Override addresses'}
        </button>
      </div>
    </form>)}

    {error && <p className="sync-error" role="alert">{error}</p>}
  </SettingGroup>;
}
