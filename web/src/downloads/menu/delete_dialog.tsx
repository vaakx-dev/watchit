import { useEffect, useRef, useState } from 'react';
import { error_message } from '../../catalog/client';
import { use_dialog_back } from '../../navigation/use_dialog_back';
import { delete_transfer } from '../../torrents/api';
import { finish_deletion, hide_for_deletion, refresh_transfers, remove_transfer } from '../../torrents/transfer_store';
import type { Transfer } from '../../torrents/types';
import { show_toast } from '../../ui/toast/toast_store';

export type Deletion = { heading: string; body: string; transfers: Transfer[] };

const UNDO_WINDOW_MS = 5000;

export async function delete_downloads(transfers: readonly Transfer[]) {
  const ids = hide_for_deletion(transfers);
  if (!ids.length) return;
  const timer = window.setTimeout(async () => {
    const results = await Promise.allSettled(ids.map(async id => {
      await delete_transfer(id, true);
      remove_transfer(id);
    }));
    const failed = results.find(result => result.status === 'rejected');
    if (failed) {
      show_toast({ tone: 'error', message: 'Could not delete: ' + error_message(failed.reason) });
      await refresh_transfers();
    }
    finish_deletion(ids);
  }, UNDO_WINDOW_MS);

  const label = ids.length === 1 ? `Deleting "${transfers[0]?.name ?? 'item'}"` : `Deleting ${ids.length} items`;
  show_toast({
    message: label,
    duration_ms: UNDO_WINDOW_MS,
    action: {
      label: 'Undo',
      on_click: () => {
        window.clearTimeout(timer);
        finish_deletion(ids);
      },
    },
  });
}

export function DeleteDialog({ deletion, on_close }: { deletion: Deletion; on_close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [pending, set_pending] = useState(false);
  const [error, set_error] = useState<string | null>(null);

  useEffect(() => { dialog.current?.showModal(); }, []);
  use_dialog_back(dialog);

  async function remove() {
    set_pending(true);
    set_error(null);
    try {
      await delete_downloads(deletion.transfers);
      dialog.current?.close();
    } catch (cause) {
      set_error(error_message(cause));
      set_pending(false);
    }
  }

  return <dialog ref={dialog} className="delete-dialog" aria-labelledby="delete-title" aria-describedby="delete-body" onClose={on_close}>
    <h2 id="delete-title">{deletion.heading}</h2>
    <p id="delete-body">{deletion.body}</p>
    {error && <p className="delete-error" role="alert">{error}</p>}
    <div className="delete-actions">
      <button type="button" className="button secondary" autoFocus onClick={() => dialog.current?.close()}>Cancel</button>
      <button type="button" className="button danger" disabled={pending} onClick={() => { void remove(); }}>
        {pending ? 'Deleting…' : 'Delete'}
      </button>
    </div>
  </dialog>;
}
