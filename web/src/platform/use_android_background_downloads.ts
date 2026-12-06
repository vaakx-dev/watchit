import { useEffect, useRef } from 'react';
import { use_transfers } from '../torrents/transfer_store';
import { set_background_activity } from './android_player';
import { IS_ANDROID_TAURI } from './platform';

const ACTIVE_STATES = new Set(['downloading', 'metadata', 'checking']);

function use_android_background_downloads(watching: boolean) {
  const { transfers } = use_transfers();
  const was_active = useRef(false);

  const active = transfers.filter(transfer => ACTIVE_STATES.has(transfer.state));
  const count = active.length;
  const first_name = active[0]?.name ?? '';

  useEffect(() => {
    if (!IS_ANDROID_TAURI || watching) return;
    if (count > 0) {
      was_active.current = true;
      const subtitle = count === 1 ? first_name : `${count} active downloads`;
      void set_background_activity({ active: true, title: 'Watchit Downloads', subtitle }).catch(() => undefined);
      return;
    }
    if (was_active.current) {
      was_active.current = false;
      void set_background_activity({ active: false }).catch(() => undefined);
    }
  }, [count, first_name, watching]);
}

export { use_android_background_downloads };
