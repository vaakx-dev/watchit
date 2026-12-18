import { useMemo, useState } from 'react';
import { Download, Search } from 'lucide-react';
import { discover_route } from '../navigation/route';
import { PhoneCopy } from '../sync/pc_media_bar';
import { use_pc_media } from '../sync/use_pc_media';
import { refresh_transfers, use_disk_polling, use_transfers } from '../torrents/transfer_store';
import { Choices } from '../ui/choices';
import { EmptyState } from '../ui/empty_state';
import { PullToRefresh } from '../ui/pull_to_refresh';
import { CacheLine } from './cache/cache_line';
import { DownloadedSection } from './downloaded/downloaded_section';
import { DownloadingSection } from './downloading/downloading_section';
import { filter_and_sort_transfers, type DownloadsFilter, type DownloadsSort } from './filter';
import { ShowScreen } from './show/show_screen';
import { sections, waiting_places } from './states';
import { StatusLine } from './status_line';
import './downloads.css';

const FILTER_OPTIONS: readonly { value: DownloadsFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'downloading', label: 'Active' },
  { value: 'downloaded', label: 'Ready' },
  { value: 'movies', label: 'Movies' },
  { value: 'shows', label: 'Shows' },
];

function Notice({ live, error }: { live: boolean; error: string | null }) {
  if (live || !error) return null;
  return <p className="downloads-notice" role="alert">Live updates paused: {error} Reconnecting…</p>;
}

function DownloadsList() {
  use_disk_polling();
  const { transfers, disks, live, error } = use_transfers();
  const [query, set_query] = useState('');
  const [filter, set_filter] = useState<DownloadsFilter>('all');
  const [sort, set_sort] = useState<DownloadsSort>('recent');
  const base = useMemo(() => sections(transfers), [transfers]);
  const phone = use_pc_media();
  const copies = phone.downloads.filter(copy => {
    const ready = copy.state === 'completed';
    const episode = copy.title_id?.includes(':');
    if (filter === 'downloading' && ready || filter === 'downloaded' && !ready) return false;
    if (filter === 'movies' && episode || filter === 'shows' && !episode) return false;
    return `${copy.file_name} ${copy.title_id}`.toLowerCase().includes(query.trim().toLowerCase());
  });
  if (sort === 'name') copies.sort((left, right) => left.file_name.localeCompare(right.file_name));
  if (sort === 'size') copies.sort((left, right) => right.total_bytes - left.total_bytes);
  const has_downloads = base.downloading.length > 0 || base.downloaded.length > 0 || phone.downloads.length > 0;
  const filtered_downloads = useMemo(
    () => filter_and_sort_transfers([...base.downloading, ...base.downloaded], { query, filter, sort }),
    [base.downloaded, base.downloading, filter, query, sort],
  );
  const shown = useMemo(() => sections(filtered_downloads), [filtered_downloads]);

  return <PullToRefresh on_refresh={refresh_transfers}>
    <section className="page page-gutter downloads" aria-labelledby="page-title">
      <header className="downloads-head">
        <h1 id="page-title">Downloads</h1>
        <StatusLine transfers={transfers} disks={disks} />
      </header>
      <Notice live={live} error={error} />
      {has_downloads && <div className="downloads-controls">
        <label className="downloads-search">
          <Search aria-hidden="true" />
          <input type="search" value={query} placeholder="Search downloads…" aria-label="Search downloads"
            onChange={event => set_query(event.target.value)} />
        </label>
        <Choices label="Filter downloads" look="quiet" options={FILTER_OPTIONS} value={filter} on_change={set_filter} />
        <label className="downloads-sort">
          <span className="sr-only">Sort downloads</span>
          <select value={sort} aria-label="Sort downloads" onChange={event => set_sort(event.target.value as DownloadsSort)}>
            <option value="recent">Recent</option>
            <option value="name">Name</option>
            <option value="size">Size</option>
          </select>
        </label>
      </div>}
      {has_downloads ? (
        shown.downloading.length || shown.downloaded.length || copies.length ? <>
          {phone.error && <p className="downloads-notice" role="alert">{phone.error}</p>}
          {copies.map(copy => <PhoneCopy key={copy.id} copy={copy} download={phone.download} remove={phone.remove} />)}
          <DownloadingSection transfers={shown.downloading} places={waiting_places(base.downloading)} />
          <DownloadedSection transfers={shown.downloaded} />
        </> : <EmptyState icon={Search} title="No matching downloads">
          <p>Try a different search or filter.</p>
          <button type="button" className="button secondary" onClick={() => { set_query(''); set_filter('all'); }}>Clear filters</button>
        </EmptyState>
      ) : <EmptyState icon={Download} title="No downloads yet">
        <p>Open a movie or show and choose Download to keep a copy on this server. You can watch while it downloads.</p>
        <a className="button secondary" href={discover_route('movie')}>Browse movies</a>
      </EmptyState>}
      <CacheLine cached={base.cached} />
    </section>
  </PullToRefresh>;
}

export function DownloadsPage({ show }: { show: string | null }) {
  return show ? <ShowScreen id={show} /> : <DownloadsList />;
}
