import { useEffect, useState } from 'react';
import { RefreshCw, WifiOff, X } from 'lucide-react';
import { register_back_handler } from '../../navigation/back_handler';
import { listen_network_changed } from '../../platform/android_player';
import { archive_recovered_session, get_recovery_state } from '../../platform/desktop_bridge';
import './app_banners.css';

const RECOVERY_DISMISS_MS = 8000;

function AppBanners() {
  const [offline, set_offline] = useState(() => (typeof navigator !== 'undefined' ? !navigator.onLine : false));
  const [recovered, set_recovered] = useState(false);

  useEffect(() => {
    const on_online = () => set_offline(false);
    const on_offline = () => set_offline(true);
    window.addEventListener('online', on_online);
    window.addEventListener('offline', on_offline);
    const unlisten_net = listen_network_changed(state => set_offline(!state.connected));
    return () => {
      window.removeEventListener('online', on_online);
      window.removeEventListener('offline', on_offline);
      unlisten_net();
    };
  }, []);

  useEffect(() => {
    let active = true;
    let timer = 0;
    void get_recovery_state().then(state => {
      if (!active || !state?.recovered) return;
      set_recovered(true);
      timer = window.setTimeout(() => set_recovered(false), RECOVERY_DISMISS_MS);
    });
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, []);

  useEffect(() => {
    if (!recovered) return;
    return register_back_handler(() => {
      set_recovered(false);
      return true;
    }, 'banner');
  }, [recovered]);

  if (!offline && !recovered) return null;

  return <div className="app-banners">
    {offline && <div className="app-banner" role="status">
      <WifiOff className="app-banner-icon" aria-hidden="true" />
      <span className="app-banner-text">Connection lost. Reconnecting when network returns…</span>
      <button type="button" className="button secondary small" onClick={() => window.location.reload()}>
        <RefreshCw />Retry
      </button>
    </div>}
    {recovered && <div className="app-banner" role="status">
      <span className="app-banner-text">Watchit restored your previous session after an unexpected close.</span>
      <div className="app-banner-actions">
        <button type="button" className="button secondary small" onClick={() => {
          set_recovered(false);
          void archive_recovered_session().then(() => { window.location.hash = '#/'; });
        }}>
          Start fresh
        </button>
        <button type="button" className="icon-button small ghost" aria-label="Dismiss" onClick={() => set_recovered(false)}>
          <X />
        </button>
      </div>
    </div>}
  </div>;
}

export { AppBanners };
