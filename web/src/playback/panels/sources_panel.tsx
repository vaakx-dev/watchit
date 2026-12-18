import { useMemo, useState, type ReactNode } from 'react';
import { NotifySwitch } from '../../downloads/notify/notify_switch';
import { RunningNote } from '../../downloads/readiness/running_note';
import { PcMediaAction } from '../../sync/pc_media_bar';
import { DownloadResultButton } from '../../torrents/download_result_button';
import { FilterPanel } from '../../torrents/filters/filter_panel';
import { FilterToolbar } from '../../torrents/filters/filter_toolbar';
import { use_torrent_filters } from '../../torrents/filters/use_torrent_filters';
import { bytes, percent } from '../../torrents/format';
import {
  filter_quick_sources,
  local_headline,
  QUICK_SOURCE_FILTERS,
  recommended_reason,
  source_pills,
  speed_indicator,
  technical_details,
  torrent_headline,
  type QuickSourceFilter,
} from '../../torrents/source_display';
import { Choices } from '../../ui/choices';
import { source_key, type PlaySource } from '../sources/types';
import type { Sources } from '../sources/use_sources';
import { SourceRow } from './source_row';
import '../../torrents/source_display.css';

function Group({ title, note, children }: { title: string; note?: ReactNode; children: ReactNode[] }) {
  return <section className="source-group" aria-label={title}>
    <h3>{title}</h3>
    {children.length > 0 && <ul>{children}</ul>}
    {note}
  </section>;
}

function Row({ source, sources, title_id, recommended_key }: { source: PlaySource; sources: Sources; title_id: string; recommended_key: string | null }) {
  const key = source_key(source);
  const current = sources.selected !== undefined && source_key(sources.selected) === key;
  const is_recommended = recommended_key === key;
  const play = () => sources.choose(source);

  if (source.kind === 'local') {
    const { file } = source;
    const { quality, size } = local_headline(file);
    const complete = file.progress >= 1;
    return <SourceRow
      quality={quality}
      size={size}
      speed={{ tone: 'fast', label: complete ? (file.summary ?? 'Ready on this server') : `Downloading ${percent(file.progress)}` }}
      pills={source_pills({ hdr: file.hdr, downloaded: complete, tags: file.tags })}
      recommended={is_recommended ? recommended_reason({ local: true }) : null}
      raw_name={file.name}
      current={current}
      on_play={play}
      note={!complete && <RunningNote info_hash={file.info_hash} />}
    />;
  }

  if (source.kind === 'pc') {
    const { item } = source;
    return <SourceRow
      quality={item.resolution ?? (item.offline ? 'Phone' : 'PC')}
      size={item.size_bytes ? bytes(item.size_bytes) : null}
      speed={{ tone: 'fast', label: item.offline ? 'Saved to phone' : 'Ready on your PC' }}
      pills={[{ label: item.offline ? 'Offline' : 'PC', tone: 'ready' }]}
      recommended={!item.offline && is_recommended ? 'Stream directly from your PC' : null}
      raw_name={item.name}
      current={current}
      on_play={play}
      action={<PcMediaAction item={item} progress={sources.pc_progress_for(item.id)} on_download={() => sources.download_from_pc(item.id)} />}
    />;
  }

  if (source.kind === 'torrent') {
    const { result } = source;
    const { quality, size } = torrent_headline(result);
    return <SourceRow
      quality={quality}
      size={size}
      speed={speed_indicator(result.seeders, result.health)}
      pills={source_pills({ hdr: result.hdr, season_pack: result.season_pack, tags: result.tags })}
      recommended={is_recommended ? recommended_reason({ recommended_reason: result.recommended_reason, season_pack: result.season_pack, seeders: result.seeders, resolution: result.resolution }) : null}
      raw_name={result.filename ?? result.name}
      technical={technical_details(result)}
      current={current}
      on_play={play}
      note={<RunningNote info_hash={result.info_hash} />}
      action={<DownloadResultButton result={result} title_id={title_id} />}
    />;
  }

  return <li className="source-row">
    <button type="button" className="source-play" aria-current={current || undefined} onClick={play}>
      <span className="source-copy"><span className="source-res">{source.provider.name}</span></span>
    </button>
  </li>;
}

function TorrentNote({ sources, shown_count }: { sources: Sources; shown_count: number }) {
  if (sources.search_error) return <p className="watch-note" role="alert">
    Torrent search failed: {sources.search_error} <button type="button" className="button ghost small" onClick={sources.retry}>Try again</button>
  </p>;
  if (sources.searching) return <p className="watch-note" role="status">Searching for sources…</p>;
  if (!sources.torrents.length) return <p className="watch-note">No torrents were found for this title.</p>;
  if (!shown_count) return <p className="watch-note">No sources match this filter.</p>;
  return null;
}

function TorrentFilters({ quick, on_quick, filters }: {
  quick: QuickSourceFilter;
  on_quick: (next: QuickSourceFilter) => void;
  filters: ReturnType<typeof use_torrent_filters>;
}) {
  const [open, set_open] = useState(false);
  if (filters.total < 2) return null;
  return <div className="source-filters">
    <Choices look="chips" label="Quick filter" options={QUICK_SOURCE_FILTERS} value={quick} on_change={on_quick} />
    <FilterToolbar state={filters} open={open} on_toggle={() => set_open(!open)} />
    {open && <FilterPanel state={filters} />}
  </div>;
}

export function SourcesPanel({ sources, title_id }: { sources: Sources; title_id: string }) {
  const [quick, set_quick] = useState<QuickSourceFilter>('all');
  const quick_results = useMemo(() => filter_quick_sources(sources.results, quick), [sources.results, quick]);
  const filters = use_torrent_filters(quick_results);
  const recommended_source = sources.local[0] ?? sources.torrents[0] ?? null;
  const recommended_key = recommended_source ? source_key(recommended_source) : null;
  const rows = (list: PlaySource[]) => list.map(source =>
    <Row key={source_key(source)} source={source} sources={sources} title_id={title_id} recommended_key={recommended_key} />);
  const torrents: PlaySource[] = filters.shown.map(result => ({ kind: 'torrent', result }));

  return <div className="sources-panel">
    {sources.local.length > 0 && <Group title="On this server">{rows(sources.local)}</Group>}
    {sources.pc.length > 0 && <Group title="From your PC">{rows(sources.pc)}</Group>}
    <NotifySwitch />
    <TorrentFilters quick={quick} on_quick={set_quick} filters={filters} />
    <Group title="Streaming sources" note={<TorrentNote sources={sources} shown_count={torrents.length} />}>{rows(torrents)}</Group>
    {sources.embeds.length > 0 && <Group title="Embedded players">{rows(sources.embeds)}</Group>}
    <p className="watch-note" role={sources.save_error ? 'alert' : undefined}>
      {sources.save_error ? `Your source choice wasn't saved: ${sources.save_error}` : 'Your choice is remembered for this title.'}
    </p>
  </div>;
}
