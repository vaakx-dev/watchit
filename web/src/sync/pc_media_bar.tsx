import { Download, Laptop, Play, Smartphone, Trash2 } from 'lucide-react';
import { bytes, percent } from '../torrents/format';
import type { PcDownloadProgress, PcMediaItem } from './api';
import { use_pc_media, watch_pc_href } from './use_pc_media';
import './sync.css';

function download_status_label(progress: PcDownloadProgress): string {
  if (progress.state === 'queued') return 'Queued from PC';
  if (progress.state === 'downloading') return `Downloading ${percent(progress.progress)}`;
  if (progress.state === 'paused') return 'Paused';
  if (progress.state === 'completed') return 'Saved to phone';
  return progress.error ? `Failed: ${progress.error}` : 'Download failed';
}

function PcMediaAction({ item, progress, on_download, compact }: {
  item: Pick<PcMediaItem, 'id'>;
  progress: PcDownloadProgress | null;
  on_download: (media_id: string) => Promise<void>;
  compact?: boolean;
}) {
  if (progress?.state === 'completed') return null;
  if (progress && (progress.state === 'queued' || progress.state === 'downloading')) {
    return <span className="pc-media-progress" role="status">
      {compact ? percent(progress.progress) : download_status_label(progress)}
    </span>;
  }
  const label = progress ? 'Restart download' : 'Download from PC';
  return <button type="button" className={compact ? 'icon-button small ghost' : 'button secondary small'}
    aria-label={label} title={label} onClick={() => void on_download(item.id)}>
    <Download />{!compact && label}
  </button>;
}

function PhoneCopy({ copy, download, remove }: {
  copy: PcDownloadProgress;
  download: (id: string) => Promise<void>;
  remove: (id: string) => Promise<void>;
}) {
  const ready = copy.state === 'completed';
  const can_restart = copy.state === 'paused' || copy.state === 'failed';
  return <section className="pc-media-bar" aria-label={copy.file_name}>
    <div className="pc-media-copy">
      <span className="pc-media-title"><Smartphone aria-hidden="true" />{copy.file_name}</span>
      <span className="pc-media-meta">{bytes(copy.total_bytes)} · {download_status_label(copy)}</span>
    </div>
    {(ready || can_restart) && <div className="pc-media-actions">
      {ready && copy.title_id && <a className="button primary small" href={watch_pc_href(copy.title_id, copy.media_id)}>
        <Play fill="currentColor" />Play offline
      </a>}
      {can_restart && <PcMediaAction item={copy} progress={copy} on_download={download} />}
      <button type="button" className="button secondary small" onClick={() => void remove(copy.media_id)}>
        <Trash2 />Remove from phone
      </button>
    </div>}
  </section>;
}

function PcMediaBar({ title_id, compact = false }: { title_id: string; compact?: boolean }) {
  const { items, progress_for, download, error } = use_pc_media(title_id);
  const primary = items[0];
  if (!primary) return null;
  const progress = progress_for(primary.id);
  const meta = [primary.resolution, primary.size_bytes ? bytes(primary.size_bytes) : null, primary.name].filter(Boolean).join(' · ');
  const label = primary.offline ? 'Play offline' : 'Stream from PC';
  const Device = primary.offline ? Smartphone : Laptop;
  const href = watch_pc_href(title_id, primary.id);
  const action = <PcMediaAction item={primary} progress={progress} on_download={download} compact={compact} />;
  if (compact) {
    return <span className="pc-media-inline">
      <a className="button ghost small" href={href} title={label}><Device />{primary.offline ? 'Phone' : 'PC'}</a>
      {action}
    </span>;
  }
  const status = progress?.state === 'paused' ? 'Copy paused' : primary.offline ? 'Saved to phone' : 'Ready on your PC';
  return <section className="pc-media-bar" aria-label={status}>
    <div className="pc-media-copy">
      <span className="pc-media-title"><Device aria-hidden="true" />{status}</span>
      <span className="pc-media-meta">{meta}</span>
    </div>
    <div className="pc-media-actions">
      <a className="button primary small" href={href}><Play fill="currentColor" />{label}</a>
      {action}
    </div>
    {error && <span role="alert">{error}</span>}
  </section>;
}

export { PcMediaAction, PcMediaBar, PhoneCopy, download_status_label };
