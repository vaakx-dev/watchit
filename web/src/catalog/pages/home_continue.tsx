import { Zap } from 'lucide-react';
import type { LibraryItem } from '../../library/types';
import type { Library } from '../../library/use_library';
import { mine_route } from '../../navigation/route';
import { Artwork } from '../components/artwork';
import { ProgressBar } from '../components/progress_bar';
import { Shelf } from '../components/shelf';
import { CatalogStatus } from '../components/status';
import { use_continue } from '../use_continue';
import { use_home_prewarm } from './home_prewarm';
import { item_resume, play_target, progress_line } from './home_progress';

function target_id_of(item: LibraryItem): string | null {
  if (item.progress?.next) return item.progress.next.id;
  return item.title.kind === 'movie' ? item.title.id : null;
}

function ContinueCard({ item, ready }: { item: LibraryItem; ready: boolean }) {
  const { title, progress } = item;
  const line = progress_line(item);
  const play = play_target(item);
  const resume = item_resume(item);

  return <article className="continue-card">
    <a className="continue-image" href={play ?? `#/title/${title.id}`} aria-label={`${play ? 'Play ' : ''}${title.title}, ${line}`}>
      <Artwork src={progress?.next?.artwork || title.artwork} label={title.title} />
      {ready && <span className="continue-ready"><Zap aria-hidden="true" />Instant play</span>}
      {resume && <ProgressBar resume={resume} />}
    </a>
    <h3><a href={`#/title/${title.id}`}>{title.title}</a></h3>
    <p className="card-meta">{line}</p>
  </article>;
}

export function ContinueRow({ library }: { library: Library }) {
  const { resource, retry } = use_continue(library);
  const items = resource.status === 'ready' ? resource.data.items : [];
  const ready_id = use_home_prewarm(items);
  if (resource.status === 'error') return <CatalogStatus error={resource.error} retry={retry} />;
  if (resource.status !== 'ready' || !items.length) return null;

  return <Shelf title="Continue watching" link={{ href: mine_route('watching'), label: 'My shows' }}>
    {items.map(item => <ContinueCard item={item} ready={ready_id !== null && target_id_of(item) === ready_id} key={item.title.id} />)}
  </Shelf>;
}
