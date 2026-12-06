import { Check, Download, Laptop, Play } from 'lucide-react';
import { bytes, percent } from '../torrents/format';
import type { PcDownloadProgress, PcMediaItem } from './api';
import { use_pc_media, watch_pc_href } from './use_pc_media';
import './sync.css';

function download_status_label(progress: PcDownloadProgress): string {
  if (progress.state === 'queued') return 'Queued from PC';
  if (progress.state === 'downloading') return `Downloading ${percent(progress.progress)}`;
  if (progress.state === 'completed') return 'Saved to phone';
  return progress.error ? `Failed: ${progress.error}` : 'Download failed';
}

function PcMediaAction({ item, progress, on_download }: {
  item: PcMediaItem;
  progress: PcDownloadProgress | null;
  on_download: (media_id: string) => Promise<void>;
}) {
  if (!progress || progress.state === 'failed') {
    return <button type="button" className="button secondary small" onClick={() => void on_download(item.id)}>
      <Download />{progress?.state === 'failed' ? 'Retry download' : 'Download from PC'}
    </button>;
  }
  return <span className="pc-media-progress" data-state={progress.state} role="status">
    {progress.state === 'completed' && <Check aria-hidden="true" />}
    <span>{download_status_label(progress)}</span>
  </span>;
}

function PcMediaBar({ title_id, compact = false }: { title_id: string; compact?: boolean }) {
  const { items, progress_for, download } = use_pc_media(title_id);
  const primary = items[0];
  if (!primary) return null;

  const progress = progress_for(primary.id);
  const meta = [
    primary.resolution,
    primary.size_bytes ? bytes(primary.size_bytes) : null,
    primary.name,
  ].filter(Boolean).join(' · ');

  if (compact) {
    return <span className="pc-media-inline">
      <a className="button ghost small" href={watch_pc_href(title_id, primary.id)} title="Stream from paired PC">
        <Laptop />PC
      </a>
      {(!progress || progress.state === 'failed') ? (
        <button type="button" className="icon-button small ghost" aria-label="Download from PC" title="Download from PC" onClick={() => void download(primary.id)}>
          <Download />
        </button>
      ) : (
        <span className="pc-media-progress" data-state={progress.state} role="status">
          {progress.state === 'completed' ? 'Saved' : percent(progress.progress)}
        </span>
      )}
    </span>;
  }

  return <section className="pc-media-bar" aria-label="Available on paired PC">
    <div className="pc-media-copy">
      <span className="pc-media-title"><Laptop aria-hidden="true" />Ready on your PC</span>
      <span className="pc-media-meta">{meta}</span>
    </div>
    <div className="pc-media-actions">
      <a className="button primary small" href={watch_pc_href(title_id, primary.id)}>
        <Play fill="currentColor" />Stream from PC
      </a>
      <PcMediaAction item={primary} progress={progress} on_download={download} />
    </div>
  </section>;
}

export { PcMediaAction, PcMediaBar, download_status_label };
