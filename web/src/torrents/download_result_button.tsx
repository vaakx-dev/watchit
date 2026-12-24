import { useState } from 'react';
import { ArrowDownToLine, Check } from 'lucide-react';
import { error_message } from '../catalog/client';
import { confirm_download_budget } from '../downloads/budget/budget_dialog_store';
import { percent } from './format';
import { use_transfer_selector } from './transfer_store';
import type { TorrentResult } from './types';
import { notify_wanted } from '../downloads/notify/notify_choice';
import { download_file, use_add_download } from './use_add_download';

export function DownloadResultButton({ result, title_id }: { result: TorrentResult; title_id: string }) {
  const transfer = use_transfer_selector(state => state.transfers.find(item => item.info_hash === result.info_hash && item.kind === 'download') ?? null);
  const [checking, set_checking] = useState(false);
  const [check_error, set_check_error] = useState<string | null>(null);
  const { pending, error, run } = use_add_download(download_file);
  const shown_error = check_error ?? error;
  const downloaded = transfer !== null && transfer.progress >= 1;
  const label = downloaded ? 'Downloaded' : transfer ? `Downloading, ${percent(transfer.progress)}` : shown_error ? `Download failed: ${shown_error}` : 'Download';

  async function start() {
    set_check_error(null);
    if (result.size_bytes !== null) {
      set_checking(true);
      try {
        const proceed = await confirm_download_budget({
          label: result.name,
          size_bytes: result.size_bytes,
          info_hash: result.info_hash,
        });
        if (!proceed) return;
      } catch (cause) {
        set_check_error(error_message(cause));
        return;
      } finally {
        set_checking(false);
      }
    }
    void run(result.info_hash, result.file_index, title_id, notify_wanted());
  }

  return <button type="button" className="icon-button small ghost source-download" aria-label={label} title={label}
    disabled={pending || checking || Boolean(transfer)} data-failed={shown_error ? true : undefined}
    onClick={() => { void start(); }}>
    {downloaded ? <Check /> : <ArrowDownToLine />}
  </button>;
}
