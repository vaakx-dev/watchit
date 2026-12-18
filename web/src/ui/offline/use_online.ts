import { useEffect, useState } from 'react';
import { listen_network_changed } from '../../platform/android_player';
import { downloaded_title_ids } from '../../torrents/transfer_store';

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

export { downloaded_title_ids, use_online };
