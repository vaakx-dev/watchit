import { useEffect, useRef, useState } from 'react';
import { Play } from 'lucide-react';
import { Artwork } from '../../catalog/components/artwork';
import { episode_code } from '../../catalog/episodes';
import type { EpisodeEntry, Title } from '../../catalog/types';
import type { Library } from '../../library/use_library';
import { AUTO_PLAY_SECONDS, next_countdown_tick, should_run_countdown } from '../binge/countdown';
import { use_binge_preferences } from '../binge/preferences';
import { preload_badge_text, type PreloadStatus } from '../binge/preload_logic';
import { FinishedPrompt } from '../finished';

export const ENDING_SECONDS = 30;

type Props = {
  title: Title;
  next: EpisodeEntry | null;
  ended: boolean;
  preload: PreloadStatus;
  library: Library;
  on_next: () => void;
  on_dismiss: () => void;
};

export function EndingCard({ title, next, ended, preload, library, on_next, on_dismiss }: Props) {
  const { auto_play_next } = use_binge_preferences();
  const [cancelled, set_cancelled] = useState(false);
  const [countdown, set_countdown] = useState(AUTO_PLAY_SECONDS);
  const counting = should_run_countdown({
    auto_play: auto_play_next,
    ended,
    dismissed: false,
    cancelled,
    has_next: next !== null,
  });
  const on_next_ref = useRef(on_next);
  on_next_ref.current = on_next;
  const badge = preload_badge_text(preload);

  useEffect(() => {
    if (!counting) return;
    if (countdown <= 0) {
      on_next_ref.current();
      return;
    }
    const timer = window.setTimeout(() => set_countdown(next_countdown_tick), 1000);
    return () => window.clearTimeout(timer);
  }, [counting, countdown]);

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
      {counting && <span className="ending-countdown" role="status">Playing in {countdown}s</span>}
      {counting
        ? <button type="button" className="button secondary small" onClick={() => set_cancelled(true)}>Cancel</button>
        : <button type="button" className="button ghost small" onClick={on_dismiss}>{ended ? 'Stay' : 'Hide'}</button>}
      {next && <button type="button" className="button primary small" onClick={on_next}><Play fill="currentColor" />Play Next</button>}
    </div>
  </section>;
}
