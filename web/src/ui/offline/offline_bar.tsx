import { HardDrive, WifiOff } from 'lucide-react';
import { use_online } from './use_online';
import './offline.css';

function OfflineBar({ downloaded_only, downloaded_count, on_toggle_downloaded }: {
  downloaded_only: boolean;
  downloaded_count: number;
  on_toggle_downloaded: () => void;
}) {
  const online = use_online();
  if (online && downloaded_count === 0 && !downloaded_only) return null;

  return <div className="offline-bar">
    {!online && <span className="offline-pill" role="status">
      <WifiOff aria-hidden="true" />
      <span>Offline</span>
    </span>}
    {(downloaded_count > 0 || downloaded_only) && <button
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
