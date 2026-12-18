import { useCallback, useEffect, useState } from 'react';
import { Check, Copy, RefreshCw, Smartphone, Trash2, Wifi } from 'lucide-react';
import { error_message } from '../catalog/client';
import { SettingGroup } from '../settings/controls/setting_group';
import { SettingRow } from '../settings/controls/setting_row';
import {
  fetch_paired_devices,
  fetch_pairing_info,
  format_sync_timestamp,
  unpair_device,
  type PairedDevice,
  type PairingInfo,
} from './api';
import { QrCode } from './qr_code';
import './sync.css';

export function DesktopPairing() {
  const [info, set_info] = useState<PairingInfo | null>(null);
  const [devices, set_devices] = useState<PairedDevice[]>([]);
  const [loading, set_loading] = useState(true);
  const [error, set_error] = useState<string | null>(null);
  const [copied, set_copied] = useState(false);
  const [removing, set_removing] = useState<string | null>(null);

  const load = useCallback(async () => {
    set_loading(true);
    set_error(null);
    try {
      const [next_info, next_devices] = await Promise.all([
        fetch_pairing_info(),
        fetch_paired_devices(),
      ]);
      set_info(next_info);
      set_devices(next_devices);
    } catch (cause) {
      set_error(error_message(cause));
    } finally {
      set_loading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function copy_code() {
    if (!info?.code) return;
    try {
      await navigator.clipboard.writeText(info.code);
      set_copied(true);
      window.setTimeout(() => set_copied(false), 1800);
    } catch {
      set_error('Could not copy pairing code.');
    }
  }

  async function remove(id: string) {
    set_removing(id);
    set_error(null);
    try {
      await unpair_device(id);
      set_devices(current => current.filter(device => device.id !== id));
      set_info(null);
      set_copied(false);
      await load();
    } catch (cause) {
      set_error(error_message(cause));
    } finally {
      set_removing(null);
    }
  }

  return <>
    <SettingGroup title="Pair Android device" intro="Scan or copy this pairing code on Watchit for Android to sync your library, watch progress, and PC downloads.">
      {loading && !info && <p className="sync-muted">Loading pairing details…</p>}
      {error && <p className="sync-error" role="alert">{error}</p>}
      {!info && !loading && <button type="button" className="button secondary small" onClick={() => void load()}>Retry</button>}
      {info && <div className="sync-pair-card">
        {info.qr_payload && <div className="sync-qr-frame">
          <QrCode value={info.qr_payload} label="Watchit Android pairing QR code" />
        </div>}
        <div className="sync-pair-details">
          <div className="sync-code-block">
            <span className="sync-label">Pairing code</span>
            <div className="sync-code-row">
              <code className="sync-code">{info.code || 'Unavailable'}</code>
              {info.code && <button type="button" className="button secondary small" disabled={loading || removing !== null} onClick={() => void copy_code()}>
                {copied ? <><Check />Copied</> : <><Copy />Copy</>}
              </button>}
              <button type="button" className="button ghost small" onClick={() => void load()} disabled={loading || removing !== null} aria-label="Refresh pairing code">
                <RefreshCw />
              </button>
            </div>
          </div>
          <div className="sync-endpoints">
            <div className="sync-endpoint">
              <span className="sync-endpoint-label"><Wifi />Home Wi-Fi (LAN)</span>
              <code className="sync-endpoint-value">{info.lan_url ?? 'Not detected'}</code>
            </div>
            <div className="sync-endpoint">
              <span className="sync-endpoint-label"><Smartphone />Tailscale</span>
              <code className="sync-endpoint-value">{info.tailscale_url ?? 'Not detected'}</code>
            </div>
          </div>
        </div>
      </div>}
    </SettingGroup>

    <SettingGroup title="Paired devices">
      {devices.length === 0
        ? <SettingRow label="No Android devices paired" hint="Your phone works completely standalone and can be paired anytime."><span className="setting-value">None</span></SettingRow>
        : devices.map(device => (
          <SettingRow
            key={device.id}
            label={device.name}
            hint={device.last_seen_at ? `Last synced ${format_sync_timestamp(device.last_seen_at)}` : 'Paired'}
          >
            <button
              type="button"
              className="button ghost small"
              disabled={loading || removing !== null}
              onClick={() => void remove(device.id)}
            >
              <Trash2 />{removing === device.id ? 'Unpairing…' : 'Unpair'}
            </button>
          </SettingRow>
        ))}
    </SettingGroup>
  </>;
}
