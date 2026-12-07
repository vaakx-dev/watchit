import { useEffect, useState } from 'react';
import { series_id } from '../../downloads/titles';
import { listen_network_changed } from '../../platform/android_player';
import type { Transfer } from '../../torrents/types';

function is_navigator_online(): boolean {
  return typeof navigator === 'undefined' ? true : navigator.onLine;
}

function use_online(): boolean {
  const [online, set_online] = useState(is_navigator_online);

  useEffect(() => {
    const up = () => set_online(true);
    const down = () => set_online(false);
    window.addEventListener('online', up);
    window.addEventListener('offline', down);
    const unlisten = listen_network_changed(state => set_online(state.connected));
    return () => {
      window.removeEventListener('online', up);
      window.removeEventListener('offline', down);
      unlisten();
    };
  }, []);

  return online;
}

function downloaded_title_ids(transfers: readonly Transfer[]): Set<string> {
  const ids = new Set<string>();
  for (const transfer of transfers) {
    if (transfer.kind !== 'download') continue;
    const ready = transfer.state === 'completed' || transfer.state === 'seeding' || transfer.progress >= 1 || transfer.readiness.state === 'ready';
    if (!ready) continue;
    if (transfer.title_id) {
      ids.add(transfer.title_id);
      ids.add(series_id(transfer.title_id));
    }
    for (const file of transfer.files) {
      if (file.title_id) {
        ids.add(file.title_id);
        ids.add(series_id(file.title_id));
      }
    }
  }
  return ids;
}

export { downloaded_title_ids, use_online };
