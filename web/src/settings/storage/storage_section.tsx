import { useEffect, useRef, useState } from 'react';
import { Download, RotateCcw, Trash2, Upload } from 'lucide-react';
import { LIMITS } from '../../cache/policy';
import type { CacheSettings, CacheStatus } from '../../cache/types';
import { error_message, request, send } from '../../catalog/client';
import { bytes } from '../../torrents/format';
import { ConfirmDialog } from '../../ui/confirm_dialog';
import { show_toast } from '../../ui/toast/toast_store';
import { NumberInput, type NumberSpec } from '../controls/number_input';
import { Loading, SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { use_saving } from '../controls/use_saving';

type Spec = NumberSpec & { key: keyof CacheSettings };

const spec = (key: keyof CacheSettings, label: string, hint: string, unit: string): Spec =>
  ({ key, id: key, label, hint, unit, min: LIMITS[key][0], max: LIMITS[key][1] });

const FIELDS: Spec[] = [
  spec('metadata_hours', 'Refresh title details every', 'Older details update in the background.', 'hours'),
  spec('images_days', 'Refresh posters every', 'Saved posters and backdrops download again after this.', 'days'),
  spec('max_stale_days', 'Keep old posters for', 'Shown while the source is down. 0 turns this off.', 'days'),
  spec('image_limit_mb', 'Poster storage limit', 'Applies from the next download.', 'MB'),
];

const SUPPORTED_BACKUP_FORMAT = 1;

function parse_backup_file(raw: string): { ok: true; payload: unknown } | { ok: false; error: string } {
  const cleaned = raw.replace(/^\uFEFF/, '');
  let parsed: unknown;
  try {
    parsed = JSON.parse(cleaned);
  } catch {
    return { ok: false, error: 'That file is not valid JSON.' };
  }
  if (!parsed || typeof parsed !== 'object') {
    return { ok: false, error: 'Backup file format is not recognized.' };
  }
  const record = parsed as Record<string, unknown>;
  if (record.app !== 'watchit' || typeof record.format !== 'number') {
    return { ok: false, error: 'This file is not a Watchit backup.' };
  }
  if (record.format > SUPPORTED_BACKUP_FORMAT) {
    return { ok: false, error: 'This backup was created by a newer version of Watchit. Update Watchit before importing.' };
  }
  return { ok: true, payload: parsed };
}

function Usage({ status }: { status: CacheStatus }) {
  const items = [
    { label: 'Posters', value: bytes(status.image_bytes) },
    { label: 'Saved posters', value: status.image_count.toLocaleString() },
    { label: 'Title records', value: status.metadata_count.toLocaleString() },
  ];
  return <dl className="setting-usage">
    {items.map(item => <div key={item.label}><dt>{item.label}</dt><dd>{item.value}</dd></div>)}
  </dl>;
}

export function StorageSection() {
  const [status, set_status] = useState<CacheStatus | null>(null);
  const [error, set_error] = useState<string | null>(null);
  const [attempt, set_attempt] = useState(0);
  const [busy, set_busy] = useState(false);
  const [confirm_reset, set_confirm_reset] = useState(false);
  const [pending_import, set_pending_import] = useState<unknown | null>(null);
  const file_input = useRef<HTMLInputElement>(null);
  const { saving, track } = use_saving();

  useEffect(() => {
    const controller = new AbortController();
    request<CacheStatus>('/api/cache', { signal: controller.signal }).then(set_status)
      .catch((cause: unknown) => { if (!controller.signal.aborted) set_error(error_message(cause)); });
    return () => controller.abort();
  }, [attempt]);

  function save(key: keyof CacheSettings, value: number) {
    if (!status) return;
    track(send<CacheStatus>('/api/cache', 'PATCH', { ...status.settings, [key]: value })).then(set_status).catch(() => undefined);
  }

  async function clear_cache() {
    set_busy(true);
    try {
      await send<unknown>('/api/cache/clear', 'POST');
      set_attempt(value => value + 1);
      show_toast({ message: 'Cache cleared.' });
    } catch (cause) {
      show_toast({ message: error_message(cause) });
    } finally {
      set_busy(false);
    }
  }

  async function export_backup() {
    set_busy(true);
    try {
      const payload = await request<unknown>('/api/backup/export');
      const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = `watchit-backup-${new Date().toISOString().slice(0, 10)}.json`;
      link.click();
      URL.revokeObjectURL(url);
      show_toast({ message: 'Backup exported.' });
    } catch (cause) {
      show_toast({ message: error_message(cause) });
    } finally {
      set_busy(false);
    }
  }

  async function pick_import_file(file: File) {
    const text = await file.text();
    const parsed = parse_backup_file(text);
    if (!parsed.ok) {
      show_toast({ message: parsed.error });
      return;
    }
    set_pending_import(parsed.payload);
  }

  async function run_import() {
    if (!pending_import) return;
    set_busy(true);
    try {
      await send<unknown>('/api/backup/import', 'POST', pending_import);
      set_pending_import(null);
      set_attempt(value => value + 1);
      show_toast({ message: 'Backup restored.' });
    } catch (cause) {
      show_toast({ message: error_message(cause) });
    } finally {
      set_busy(false);
    }
  }

  async function run_reset() {
    set_busy(true);
    try {
      await send<unknown>('/api/settings/reset', 'POST');
      set_confirm_reset(false);
      set_attempt(value => value + 1);
      show_toast({ message: 'Settings reset to defaults.' });
    } catch (cause) {
      show_toast({ message: error_message(cause) });
    } finally {
      set_busy(false);
    }
  }

  return <SectionFrame title="Storage & Data" intro="Watchit keeps title details and posters on this server so pages open fast. Your library is never cleared." saving={saving}>
    {status ? <>
      <Usage status={status} />
      <SettingGroup title="Cache">
        {FIELDS.map(field => <NumberInput key={field.key} spec={field} value={status.settings[field.key]}
          on_save={value => { if (value !== null) save(field.key, value); }} />)}
        <SettingRow label="Clear cached data" hint="Remove saved posters and title details. Your library and downloads stay intact." keywords="clear cache storage">
          <button type="button" className="button secondary small" disabled={busy} onClick={() => void clear_cache()}>
            <Trash2 />Clear cache
          </button>
        </SettingRow>
      </SettingGroup>
      <SettingGroup title="Backup & Reset">
        <SettingRow label="Export backup" hint="Download your library and settings to a file." keywords="export backup download">
          <button type="button" className="button secondary small" disabled={busy} onClick={() => void export_backup()}>
            <Download />Export
          </button>
        </SettingRow>
        <SettingRow label="Import backup" hint="Restore library and settings from a Watchit backup file." keywords="import restore backup">
          <input ref={file_input} type="file" accept="application/json,.json" hidden onChange={event => {
            const file = event.target.files?.[0];
            event.target.value = '';
            if (file) void pick_import_file(file);
          }} />
          <button type="button" className="button secondary small" disabled={busy} onClick={() => file_input.current?.click()}>
            <Upload />Import
          </button>
        </SettingRow>
        <SettingRow label="Reset to defaults" hint="Restore all settings on this server to their starting values." keywords="reset defaults factory">
          <button type="button" className="button secondary small setting-destructive" disabled={busy} onClick={() => set_confirm_reset(true)}>
            <RotateCcw />Reset defaults
          </button>
        </SettingRow>
      </SettingGroup>
    </> : <Loading error={error} retry={() => { set_error(null); set_attempt(value => value + 1); }} />}
    {confirm_reset && <ConfirmDialog
      title="Reset settings to defaults?"
      body="Your playback, quality, download, and cache preferences will return to their starting values. Your library and downloaded files stay intact."
      confirm_label="Reset defaults"
      busy={busy}
      on_confirm={() => void run_reset()}
      on_cancel={() => set_confirm_reset(false)}
    />}
    {pending_import !== null && <ConfirmDialog
      title="Restore this backup?"
      body="Current settings on this server will be replaced by the backup file. Device-specific server connections remain unchanged."
      confirm_label="Restore backup"
      busy={busy}
      on_confirm={() => void run_import()}
      on_cancel={() => set_pending_import(null)}
    />}
  </SectionFrame>;
}

export { parse_backup_file };
