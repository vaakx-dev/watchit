import { Play } from 'lucide-react';
import { preload_watch, watch_target_id } from '../../playback/watch_preload';
import { ProgressBar } from '../components/progress_bar';
import type { SavedPosition } from '../types';

export function PlayButton({ href, label, resume }: { href: string; label: string; resume: SavedPosition | null }) {
  const warm = () => {
    const target = watch_target_id(href);
    if (target) preload_watch(target, { prefetch_title: true });
  };
  return <div className="title-play">
    <a className="button primary wide" href={href} onPointerEnter={warm} onFocus={warm}><Play fill="currentColor" />{label}</a>
    {resume && <ProgressBar resume={resume} />}
  </div>;
}
