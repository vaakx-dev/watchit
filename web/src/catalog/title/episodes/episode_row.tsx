import { Play } from 'lucide-react';
import { Artwork } from '../../components/artwork';
import { ProgressBar } from '../../components/progress_bar';
import { runtime, time_left } from '../../format';
import type { EpisodeEntry, SavedPosition } from '../../types';
import { DownloadEpisodeButton } from '../../../downloads/actions/download_episode_button';
import { StatusEye } from '../../../library/components/eye';
import type { Library } from '../../../library/use_library';
import { PcMediaBar } from '../../../sync/pc_media_bar';
import { episode_context_config } from '../../../ui/context_menu/title_actions';
import { use_context_menu } from '../../../ui/context_menu/use_context_menu';

type Props = {
  episode: EpisodeEntry;
  series_id?: string;
  season?: number;
  minutes: number | null;
  up_next: boolean;
  resume: SavedPosition | null;
  library: Library;
};

function detail(minutes: number | null, watched: boolean, resume: SavedPosition | null) {
  const state = watched ? 'Watched' : resume ? time_left(resume) : null;
  return [runtime(minutes), state].filter(Boolean).join(' · ');
}

export function EpisodeRow({ episode, series_id, season, minutes, up_next, resume, library }: Props) {
  const watched = library.entries[episode.id]?.status === 'watched';
  const name = `${episode.episode ?? ''}. ${episode.title}`;
  const menu = use_context_menu(() => episode_context_config({ episode, series_id, season, watched, library }));

  return <li className="episode-row" data-up-next={up_next || undefined} data-watched={watched || undefined} {...menu}>
    <a className="episode-link" href={`#/watch/${episode.id}`} aria-label={`Play episode ${name}`}>
      <span className="episode-still">
        <Artwork src={episode.artwork} />
        {up_next && <span className="up-next-badge">Up next</span>}
        <span className="episode-play" aria-hidden="true"><Play fill="currentColor" /></span>
        {(watched || resume) && <ProgressBar resume={resume} watched={watched} />}
      </span>
      <span className="episode-copy">
        <span className="episode-name">{name}</span>
        <span className="episode-detail">{detail(minutes, watched, resume)}</span>
        {episode.synopsis && <span className="episode-synopsis">{episode.synopsis}</span>}
      </span>
    </a>
    <span className="episode-action">
      <PcMediaBar title_id={episode.id} compact />
      {!watched && <DownloadEpisodeButton episode={episode} />}
      <button type="button" className="icon-button small ghost" disabled={!library.ready} aria-pressed={watched}
        aria-label={watched ? `Watched episode ${name}. Mark unwatched` : `Mark episode ${name} watched`} title={watched ? 'Watched' : 'Mark watched'}
        onClick={() => { void library.update(episode.id, { status: watched ? null : 'watched' }); }}><StatusEye status={watched ? 'watched' : null} /></button>
    </span>
  </li>;
}
