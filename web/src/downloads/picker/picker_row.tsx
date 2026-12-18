import { useState } from 'react';
import { ArrowDownToLine, Check, ChevronDown, ChevronUp, Sparkles } from 'lucide-react';
import { percent } from '../../torrents/format';
import { recommended_reason, source_pills, speed_indicator, technical_details, torrent_headline } from '../../torrents/source_display';
import { use_transfer_selector } from '../../torrents/transfer_store';
import type { TorrentResult } from '../../torrents/types';
import { ReadinessNote } from '../readiness/readiness_note';

type Props = { result: TorrentResult; season: boolean; recommended: boolean; disabled: boolean; on_download: () => void };

export function PickerRow({ result, season, recommended, disabled, on_download }: Props) {
  const [expanded, set_expanded] = useState(false);
  const transfer = use_transfer_selector(state => state.transfers.find(item => item.info_hash === result.info_hash) ?? null);
  const downloading = transfer?.kind === 'download';
  const complete = Boolean(downloading && transfer && transfer.progress >= 1);
  const { quality, size } = torrent_headline(result);
  const speed = speed_indicator(result.seeders, result.health);
  const pills = source_pills({ hdr: result.hdr, season_pack: season && result.season_pack, downloaded: complete, tags: result.tags });
  const technical = technical_details(result);
  const reason = recommended ? recommended_reason({ recommended_reason: result.recommended_reason, season_pack: result.season_pack, seeders: result.seeders, resolution: result.resolution }) : null;
  const label = downloading ? 'Already in downloads' : 'Download this source';

  return <li className="picker-row" data-recommended={recommended ? 'true' : undefined}>
    <div className="picker-row-main">
      <div className="source-copy">
        {reason && <span className="source-recommended">
          <span className="source-rec-badge"><Sparkles />Recommended</span>
          <span className="source-rec-reason">{reason}</span>
        </span>}
        <span className="source-headline">
          <strong className="source-res">{quality}</strong>
          {size && <span className="source-size">{size}</span>}
          {pills.map(pill => <span key={pill.label} className="source-pill" data-tone={pill.tone}>{pill.label}</span>)}
        </span>
        <span className="source-speed" data-tone={speed.tone}>
          <span className="source-dot" aria-hidden="true" />
          <span>{speed.label}</span>
          {downloading && !complete && transfer && <span>· Downloading {percent(transfer.progress)}</span>}
        </span>
        {transfer && <ReadinessNote transfer={transfer} />}
      </div>
      <div className="picker-row-actions">
        <button type="button" className="source-details-toggle" aria-expanded={expanded} onClick={() => set_expanded(open => !open)}>
          <span>Details</span>
          {expanded ? <ChevronUp /> : <ChevronDown />}
        </button>
        <button type="button" className="icon-button small" aria-label={label} title={label} disabled={disabled || downloading} onClick={on_download}>
          {downloading ? <Check /> : <ArrowDownToLine />}
        </button>
      </div>
    </div>
    {expanded && <div className="source-details">
      <code className="source-raw">{result.filename ?? result.name}</code>
      {technical.length > 0 && <span className="meta">{technical.map(item => <span key={item}>{item}</span>)}</span>}
    </div>}
  </li>;
}
