import { useEffect, useRef, useState } from 'react';
import { error_message } from '../../catalog/client';
import { use_dialog_back } from '../../navigation/use_dialog_back';
import { delete_transfer } from '../../torrents/api';
import { finish_deletion, hide_for_deletion, refresh_transfers, remove_transfer } from '../../torrents/transfer_store';
import type { Transfer } from '../../torrents/types';
import { show_toast } from '../../ui/toast/toast_store';
import { create_deletion_queue } from './delete_queue';

export type Deletion = { heading: string; body: string; transfers: Transfer[] };

const UNDO_WINDOW_MS = 5000;

async function commit_deletions(ids: string[], keepalive: boolean) {
  if (keepalive) {
    for (const id of ids) {
      void delete_transfer(id, true, { keepalive: true }).catch(() => undefined);
    }
    finish_deletion(ids);
    return;
  }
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
}

const deletion_queue = create_deletion_queue({
  delay_ms: UNDO_WINDOW_MS,
  on_commit: (ids, keepalive) => { void commit_deletions(ids, keepalive); },
  on_undo: ids => finish_deletion(ids),
});

let unload_registered = false;

function ensure_unload_flush() {
  if (unload_registered || typeof window === 'undefined') return;
  unload_registered = true;
  const flush = () => deletion_queue.flush_all(true);
  window.addEventListener('pagehide', flush);
  window.addEventListener('beforeunload', flush);
}

export async function delete_downloads(transfers: readonly Transfer[]) {
  const ids = hide_for_deletion(transfers);
  if (!ids.length) return;
  ensure_unload_flush();
  const handle = deletion_queue.enqueue(ids);

  const label = ids.length === 1 ? `Deleting "${transfers[0]?.name ?? 'item'}"` : `Deleting ${ids.length} items`;
  show_toast({
    message: label,
    duration_ms: UNDO_WINDOW_MS,
    action: {
      label: 'Undo',
      on_click: () => handle.undo(),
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
