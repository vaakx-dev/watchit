import { HardDrive, WifiOff } from 'lucide-react';
import { use_has_downloaded_titles } from '../../torrents/transfer_store';
import { use_online } from './use_online';
import './offline.css';

function OfflineBar({ downloaded_only, on_toggle_downloaded }: {
  downloaded_only: boolean;
  on_toggle_downloaded: () => void;
}) {
  const online = use_online();
  const has_downloads = use_has_downloaded_titles();
  if (online && !has_downloads && !downloaded_only) return null;

  return <div className="offline-bar">
    {!online && <span className="offline-pill" role="status">
      <WifiOff aria-hidden="true" />
      <span>Offline</span>
    </span>}
    {(has_downloads || downloaded_only) && <button
      type="button"
      className="downloaded-toggle"
      aria-pressed={downloaded_only}
      data-active={downloaded_only || undefined}
      onClick={on_toggle_downloaded}
    >
      <HardDrive aria-hidden="true" />
      <span>Downloaded only</span>
    </button>}
  </div>;
}

export { OfflineBar };
