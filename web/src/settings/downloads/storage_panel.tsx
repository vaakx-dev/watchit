import { useEffect, useState } from 'react';
import { Trash2 } from 'lucide-react';
import { error_message } from '../../catalog/client';
import { clean_storage, read_storage } from '../../torrents/api';
import { bytes } from '../../torrents/format';
import type { StorageCleanResult, StorageSummary } from '../../torrents/types';
import { show_toast } from '../../ui/toast/toast_store';
import { SettingGroup } from '../controls/setting_group';

export interface StorageBreakdown {
  cache_percent: number;
  downloads_percent: number;
  reclaimable_percent: number;
  budget_label: string;
}

export function storage_breakdown(summary: StorageSummary): StorageBreakdown {
  const scale = Math.max(summary.stream_cache_budget_bytes, summary.stream_cache_bytes + summary.downloads_bytes, 1);
  const clamp = (value: number) => Math.min(100, Math.max(0, Math.round((value / scale) * 1000) / 10));
  return {
    cache_percent: clamp(summary.stream_cache_bytes),
    downloads_percent: clamp(summary.downloads_bytes),
    reclaimable_percent: clamp(summary.watched_reclaimable_bytes),
    budget_label: `${bytes(summary.stream_cache_bytes)} / ${bytes(summary.stream_cache_budget_bytes)}`,
  };
}

export function clean_result_message(result: StorageCleanResult): string {
  if (result.removed_count === 0 && result.freed_bytes === 0) return 'Nothing to clean right now.';
  const items = result.removed_count === 1 ? '1 item' : `${result.removed_count} items`;
  return `Cleaned ${items} · freed ${bytes(result.freed_bytes)}`;
}

export function StoragePanel() {
  const [summary, set_summary] = useState<StorageSummary | null>(null);
  const [cleaning, set_cleaning] = useState(false);
  const [notice, set_notice] = useState<{ text: string; tone: 'status' | 'error' } | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    void read_storage(controller.signal).then(set_summary).catch(() => undefined);
    return () => controller.abort();
  }, []);

  async function run_clean() {
    set_cleaning(true);
    set_notice(null);
    try {
      const result = await clean_storage();
      set_summary(result.storage);
      set_notice({ text: clean_result_message(result), tone: 'status' });
    } catch (cause: unknown) {
      const message = error_message(cause, 'Could not clean storage.');
      set_notice({ text: message, tone: 'error' });
      show_toast({ tone: 'error', message });
    } finally {
      set_cleaning(false);
    }
  }

  if (!summary) return null;
  const bar = storage_breakdown(summary);

  return <SettingGroup title="Storage & cache">
    <div className="storage-panel">
      <div className="storage-bar" aria-label="Storage usage">
        <span className="storage-seg storage-seg-cache" style={{ width: `${bar.cache_percent}%` }} />
        <span className="storage-seg storage-seg-downloads" style={{ width: `${bar.downloads_percent}%` }} />
      </div>
      <dl className="storage-stats">
        <div>
          <dt>Stream cache</dt>
          <dd>{bar.budget_label}</dd>
        </div>
        <div>
          <dt>Downloads</dt>
          <dd>{bytes(summary.downloads_bytes)}</dd>
        </div>
        <div>
          <dt>Watched reclaimable</dt>
          <dd>{bytes(summary.watched_reclaimable_bytes)} ({summary.watched_reclaimable_count})</dd>
        </div>
        <div>
          <dt>Pinned</dt>
          <dd>{summary.pinned_count}</dd>
        </div>
      </dl>
      <div className="storage-actions">
        {notice && <span className="storage-notice" data-tone={notice.tone} role={notice.tone === 'error' ? 'alert' : 'status'}>{notice.text}</span>}
        <button type="button" className="button secondary small" disabled={cleaning} onClick={() => void run_clean()}>
          <Trash2 />{cleaning ? 'Cleaning…' : 'Clean now'}
        </button>
      </div>
    </div>
  </SettingGroup>;
}
