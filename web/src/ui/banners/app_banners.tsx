import { useEffect, useState } from 'react';
import { RefreshCw, WifiOff, X } from 'lucide-react';
import { register_back_handler } from '../../navigation/back_handler';
import { listen_network_changed } from '../../platform/android_player';
import { archive_recovered_session, get_recovery_state } from '../../platform/desktop_bridge';
import './app_banners.css';

const RECOVERY_DISMISS_MS = 8000;

interface RecoveryBannerState {
  crash_loop: boolean;
}

let recovery_dismissed = false;

function read_crash_loop(state: object): boolean {
  return 'crash_loop' in state && state.crash_loop === true;
}

function AppBanners() {
  const [offline, set_offline] = useState(() => (typeof navigator !== 'undefined' ? !navigator.onLine : false));
  const [recovery, set_recovery] = useState<RecoveryBannerState | null>(null);

  function dismiss_recovery() {
    recovery_dismissed = true;
    set_recovery(null);
  }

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
    if (recovery_dismissed) return;
    let active = true;
    let timer = 0;
    void get_recovery_state().then(state => {
      if (!active || recovery_dismissed || !state?.recovered) return;
      const crash_loop = read_crash_loop(state);
      set_recovery({ crash_loop });
      if (!crash_loop) {
        timer = window.setTimeout(() => {
          recovery_dismissed = true;
          set_recovery(null);
        }, RECOVERY_DISMISS_MS);
      }
    });
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, []);

  useEffect(() => {
    if (!recovery) return;
    return register_back_handler(() => {
      dismiss_recovery();
      return true;
    }, 'banner');
  }, [recovery]);

  if (!offline && !recovery) return null;

  return <div className="app-banners">
    {offline && <div className="app-banner" role="status">
      <WifiOff className="app-banner-icon" aria-hidden="true" />
      <span className="app-banner-text">Connection lost. Reconnecting when network returns…</span>
      <button type="button" className="button secondary small" onClick={() => window.location.reload()}>
        <RefreshCw />Retry
      </button>
    </div>}
    {recovery && <div className="app-banner" role="status">
      <span className="app-banner-text">
        {recovery.crash_loop
          ? 'Watchit detected repeated unexpected closes. Start fresh to reset saved session state.'
          : 'Watchit restored your previous session after an unexpected close.'}
      </span>
      <div className="app-banner-actions">
        <button type="button" className="button secondary small" onClick={() => {
          dismiss_recovery();
          void archive_recovered_session().then(() => { window.location.hash = '#/'; });
        }}>
          Start fresh
        </button>
        <button type="button" className="icon-button small ghost" aria-label="Dismiss" onClick={dismiss_recovery}>
          <X />
        </button>
      </div>
    </div>}
  </div>;
}

export { AppBanners };
