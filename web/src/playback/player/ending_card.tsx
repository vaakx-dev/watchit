import { Play } from 'lucide-react';
import { Artwork } from '../../catalog/components/artwork';
import { episode_code } from '../../catalog/episodes';
import type { EpisodeEntry, Title } from '../../catalog/types';
import type { Library } from '../../library/use_library';
import { preload_badge_text, type PreloadStatus } from '../binge/preload_logic';
import { FinishedPrompt } from '../finished';

export const ENDING_SECONDS = 30;

interface Props {
  title: Title;
  next: EpisodeEntry | null;
  ended: boolean;
  preload: PreloadStatus;
  library: Library;
  on_next: () => void;
  on_dismiss: () => void;
}

export function EndingCard({ title, next, ended, preload, library, on_next, on_dismiss }: Props) {
  const badge = preload_badge_text(preload);

  return <section className="ending-card" aria-label={next ? 'Up next' : 'Finished'} onPointerDown={event => event.stopPropagation()} onWheel={event => event.stopPropagation()}>
    {next && <div className="ending-next">
      <div className="ending-still"><Artwork src={next.artwork} /></div>
      <div className="ending-copy">
        <span className="ending-label">Up next · {title.series?.title}</span>
        <span className="ending-title">{episode_code(next)} · {next.title}</span>
        {badge && <span className="ending-preload" data-state={preload.state}>
          <span className="source-dot" aria-hidden="true" />
          <span>{badge}</span>
        </span>}
      </div>
    </div>}
    <FinishedPrompt title={title} library={library} />
    <div className="ending-actions">
      <button type="button" className="button ghost small" onClick={on_dismiss}>{ended ? 'Stay' : 'Hide'}</button>
      {next && <button type="button" className="button primary small" onClick={on_next}><Play fill="currentColor" />Play Next</button>}
    </div>
  </section>;
}
