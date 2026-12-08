import { useEffect, useRef, useState } from 'react';
import { Layers, ListVideo } from 'lucide-react';
import { read } from '../catalog/client';
import type { TitleResult } from '../catalog/types';
import { use_season_navigation } from '../catalog/use_season_navigation';
import type { Library } from '../library/use_library';
import { framed } from '../title_bar/frame';
import { EpisodesPanel } from './panels/episodes_panel';
import type { Panel } from './panels/panel';
import { PanelDrawer } from './panels/panel_drawer';
import { SourcesPanel } from './panels/sources_panel';
import { PartyPanel } from './party/party_panel';
import { use_party } from './party/use_party';
import { EmbedStage } from './player/embed_stage';
import { MediaStage } from './player/media_stage';
import { PlayerButton } from './player/player_button';
import { EmbedBar } from './player/top_bar';
import { use_fullscreen } from './player/use_fullscreen';
import { resume_at } from './progress/resume';
import { use_sources } from './sources/use_sources';
import './playback.css';
import './player/player.css';

type LoadError = { message: string; retry: () => void };

export function WatchPage({ result, library, profile_name, initial_pc_id, load_error }: {
  result: TitleResult;
  library: Library;
  profile_name: string;
  initial_pc_id?: string;
  load_error?: LoadError | null;
}) {
  const { title } = result;
  const root = useRef<HTMLDivElement>(null);
  const position = useRef(resume_at(result.resume));
  const active_id = useRef(title.id);
  if (active_id.current !== title.id) {
    active_id.current = title.id;
    position.current = resume_at(result.resume);
  }
  const sources = use_sources(title, result.playback_source, initial_pc_id);
  const seasons = use_season_navigation(title.series ? title.id : null);
  const fullscreen = use_fullscreen(root);
  const party = use_party(title.id);
  const [panel, set_panel] = useState<Panel | null>(null);
  const has_episodes = title.series !== null;
  const { selected } = sources;
  const info_hash = selected?.kind === 'local' ? selected.file.info_hash : selected?.kind === 'torrent' ? selected.result.info_hash : null;
  const playable = sources.selected !== undefined || sources.searching;
  const next_id = seasons.navigation?.next?.id ?? null;

  useEffect(() => {
    if (playable) void library.remember(title.id);
  }, [library.remember, title.id, playable]);

  useEffect(() => {
    if (!next_id) return;
    const controller = new AbortController();
    void read(`/api/titles/${encodeURIComponent(next_id)}`, controller.signal).catch(() => undefined);
    return () => controller.abort();
  }, [next_id]);

  function fallback_actions() {
    return <div className="player-pill top-utility-pill">
      <PlayerButton label="Sources" pressed={panel === 'sources'} on_click={() => set_panel(panel === 'sources' ? null : 'sources')}><Layers /></PlayerButton>
      {has_episodes && <PlayerButton label="Episodes" pressed={panel === 'episodes'} on_click={() => set_panel(panel === 'episodes' ? null : 'episodes')}><ListVideo /></PlayerButton>}
    </div>;
  }

  function stage() {
    if (load_error) {
      return <div className="stage embed-stage">
        <EmbedBar title={title}>{fallback_actions()}</EmbedBar>
        <div className="stage-status" role="alert">
          <p>{load_error.message}</p>
          <div className="stage-status-actions">
            <button type="button" className="button primary small" onClick={load_error.retry}>Retry</button>
            <button type="button" className="button secondary small" onClick={() => set_panel('sources')}>Sources</button>
            {has_episodes && <button type="button" className="button secondary small" onClick={() => set_panel('episodes')}>Episodes</button>}
          </div>
        </div>
      </div>;
    }
    if (selected?.kind === 'embed') return <EmbedStage title={title} provider={selected.provider} library={library} panel={panel} has_episodes={has_episodes} on_panel={set_panel} />;
    if (selected) return <MediaStage title={title} source={selected} start={position.current} position={position}
      next={seasons.navigation?.next ?? null} library={library} panel={panel} party={party} has_episodes={has_episodes} fullscreen={fullscreen}
      switched_from={sources.switched_from} on_stall={sources.automatic_pick ? () => sources.skip_stalled(selected) : null} on_panel={set_panel} />;
    return <div className="stage embed-stage">
      <EmbedBar title={title}>{fallback_actions()}</EmbedBar>
      <div className="stage-status" role={sources.searching ? 'status' : 'alert'}>
        {sources.searching && <span className="spinner" aria-hidden="true" />}
        <p>{sources.searching ? 'Looking for sources…' : 'No playback sources are available for this title.'}</p>
        <div className="stage-status-actions">
          {!sources.searching && <button type="button" className="button primary small" onClick={sources.retry}>Retry</button>}
          <button type="button" className="button secondary small" onClick={() => set_panel('sources')}>Choose source</button>
          {has_episodes && <button type="button" className="button secondary small" onClick={() => set_panel('episodes')}>Episodes</button>}
        </div>
      </div>
    </div>;
  }

  return <div ref={root} className="watch-player" aria-labelledby="watch-title" data-panel={panel ?? undefined} data-captioned={(framed && !fullscreen.active) || undefined}>
    {stage()}
    {panel && <PanelDrawer panel={panel} on_close={() => set_panel(null)}>
      {panel === 'sources' && <SourcesPanel sources={sources} title_id={title.id} />}
      {panel === 'episodes' && <EpisodesPanel episode={title} seasons={seasons} library={library} />}
      {panel === 'party' && <PartyPanel party={party} title_id={title.id} info_hash={info_hash} duration={result.resume?.duration_seconds ?? null} default_name={profile_name} />}
    </PanelDrawer>}
  </div>;
}
