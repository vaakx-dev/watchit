import { useEffect, useState } from 'react';
import { error_message } from '../../catalog/client';
import { notify_wanted } from '../../downloads/notify/notify_choice';
import { add_transfer, hold_stream, release_stream } from '../../torrents/api';
import { upsert_transfer, use_transfer_selector } from '../../torrents/transfer_store';
import type { Transfer } from '../../torrents/types';
import type { FileSource } from '../session/types';
import { source_key, type PlaySource } from './types';
import { is_transient_server_error } from './use_stall_fallback';

const RENEW_INTERVAL_MS = 60_000;

type Started = { key: string; transfer_id: string | null; error: string | null; error_transient: boolean };

function title_file(transfer: Transfer, title_id: string) {
  const files = transfer.files.filter(file => file.title_id === title_id);
  return [...(files.length ? files : transfer.files)].sort((a, b) => b.size_bytes - a.size_bytes)[0]?.index ?? null;
}

export function use_file_source(title_id: string, source: PlaySource) {
  const [started, set_started] = useState<Started | null>(null);
  const [attempt, set_attempt] = useState(0);
  const key = JSON.stringify([title_id, source_key(source), attempt]);
  const result = source.kind === 'torrent' ? source.result : null;
  const info_hash = source.kind === 'local' ? source.file.info_hash : result?.info_hash;
  const transfer = use_transfer_selector(state => info_hash ? (state.transfers.find(item => item.info_hash === info_hash) ?? null) : null);

  useEffect(() => {
    set_started(null);
    if (!result && source.kind !== 'local') return;
    let current = true;
    let renewing = false;
    const lease = crypto.getRandomValues(new Uint32Array(4)).join('-');
    let acquired = source.kind === 'local' ? source.file.info_hash : null;
    function release(hash: string) {
      void release_stream(hash, lease).catch(() => console.warn('Could not release playback stream.'));
    }
    async function renew() {
      if (!current || !acquired || renewing) return;
      const hash = acquired;
      renewing = true;
      try {
        await hold_stream(hash, lease);
        if (!current) release(hash);
      } catch {
        if (current) console.warn('Could not renew playback stream.');
      } finally {
        renewing = false;
      }
    }
    if (result) {
      const indexes = result.file_index === null ? null : [result.file_index];
      add_transfer({ info_hash: result.info_hash, file_indexes: indexes, title_id, kind: 'stream', notify_when_ready: notify_wanted(), stream_lease: lease }).then(transfer => {
        if (!current) return release(transfer.info_hash);
        acquired = transfer.info_hash;
        upsert_transfer(transfer);
        set_started({ key, transfer_id: transfer.id, error: null, error_transient: false });
      }, (cause: unknown) => {
        if (current) {
          set_started({
            key,
            transfer_id: null,
            error: error_message(cause),
            error_transient: is_transient_server_error(cause),
          });
        }
      });
    } else {
      void renew();
    }
    const timer = window.setInterval(renew, RENEW_INTERVAL_MS);
    function stop() {
      if (!current) return;
      current = false;
      window.clearInterval(timer);
      window.removeEventListener('online', renew);
      window.removeEventListener('pageshow', renew);
      document.removeEventListener('visibilitychange', renew);
      if (acquired) release(acquired);
    }
    function on_hide(event: PageTransitionEvent) {
      if (!event.persisted) stop();
    }
    window.addEventListener('online', renew);
    window.addEventListener('pageshow', renew);
    document.addEventListener('visibilitychange', renew);
    window.addEventListener('pagehide', on_hide);
    return () => {
      window.removeEventListener('pagehide', on_hide);
      stop();
    };
  }, [key]);

  const ready = started?.key === key ? started : null;
  let file: FileSource | null = null;
  if (source.kind === 'local') file = { info_hash: source.file.info_hash, file_index: source.file.file_index };
  else if (result && ready?.transfer_id) {
    const index = result.file_index ?? (transfer ? title_file(transfer, title_id) : null);
    if (index !== null) file = { info_hash: result.info_hash, file_index: index };
  }

  return {
    file,
    transfer,
    error: ready?.error ?? null,
    error_transient: ready?.error_transient ?? false,
    retry: () => set_attempt(value => value + 1),
  };
}
