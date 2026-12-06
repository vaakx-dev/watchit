import { useState, type ReactNode } from 'react';
import { ChevronDown, ChevronUp, Play, Sparkles } from 'lucide-react';
import type { SourcePill, SpeedIndicator } from '../../torrents/source_display';

type Props = {
  quality: string;
  size: string | null;
  speed?: SpeedIndicator | null;
  pills: readonly SourcePill[];
  recommended?: string | null;
  raw_name: string;
  technical?: readonly string[];
  current: boolean;
  on_play: () => void;
  action?: ReactNode;
  note?: ReactNode;
};

export function SourceRow({ quality, size, speed, pills, recommended, raw_name, technical = [], current, on_play, action, note }: Props) {
  const [expanded, set_expanded] = useState(false);

  return <li className="source-row" data-recommended={recommended ? 'true' : undefined}>
    <div className="source-item">
      <button type="button" className="source-play" aria-current={current || undefined} onClick={on_play}>
        <span className="source-copy">
          {recommended && <span className="source-recommended">
            <span className="source-rec-badge"><Sparkles />Recommended</span>
            <span className="source-rec-reason">{recommended}</span>
          </span>}
          <span className="source-headline">
            <strong className="source-res">{quality}</strong>
            {size && <span className="source-size">{size}</span>}
            {pills.map(pill => <span key={pill.label} className="source-pill" data-tone={pill.tone}>{pill.label}</span>)}
          </span>
          {speed && <span className="source-speed" data-tone={speed.tone}>
            <span className="source-dot" aria-hidden="true" />
            <span>{speed.label}</span>
          </span>}
          {note}
        </span>
        <Play className="source-state" fill="currentColor" />
      </button>
      <div className="source-trailing">
        <button type="button" className="source-details-toggle" aria-expanded={expanded} onClick={() => set_expanded(open => !open)}>
          <span>Details</span>
          {expanded ? <ChevronUp /> : <ChevronDown />}
        </button>
        {action}
      </div>
    </div>
    {expanded && <div className="source-details">
      <code className="source-raw">{raw_name}</code>
      {technical.length > 0 && <span className="meta">{technical.map(item => <span key={item}>{item}</span>)}</span>}
    </div>}
  </li>;
}
