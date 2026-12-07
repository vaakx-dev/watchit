import { useMemo, useState } from 'react';
import { Card } from '../components/card';
import { RankedCard } from '../components/ranked_card';
import { Shelf } from '../components/shelf';
import { ShelfSkeleton } from '../components/skeleton';
import { CatalogStatus } from '../components/status';
import { awaiting_items } from '../api';
import { use_trending } from '../use_trending';
import { discover_route, mine_route } from '../../navigation/route';
import { use_library_titles } from '../../library/use_library_titles';
import type { Library } from '../../library/use_library';
import { use_transfers } from '../../torrents/transfer_store';
import { OfflineBar } from '../../ui/offline/offline_bar';
import { downloaded_title_ids } from '../../ui/offline/use_online';
import { PullToRefresh } from '../../ui/pull_to_refresh';
import { ContinueRow } from './home_continue';
import { TrendingHero } from './home_hero';

const TRENDING_COUNT = 10;
const WANT_QUERY = { shelf: 'want', kind: 'all', sort: 'recent', page: 1 } as const;

function TrendingRow({ library, only_ids }: { library: Library; only_ids?: Set<string> | null }) {
  const { resource, retry } = use_trending({});
  if (awaiting_items(resource)) return <ShelfSkeleton title="Trending now" />;
  if (resource.status === 'error') return <CatalogStatus error={resource.error} retry={retry} />;
  if (resource.status !== 'ready') return null;
  const filtered = only_ids ? resource.data.items.filter(entry => only_ids.has(entry.id)) : resource.data.items;
  if (!filtered.length) return null;

  return <Shelf title="Trending now" link={{ href: discover_route('all'), label: 'All trending' }}>
    {filtered.slice(0, TRENDING_COUNT).map((entry, index) => <RankedCard rank={index + 1} entry={entry} key={entry.id} library={library} />)}
  </Shelf>;
}

function WantRow({ library, only_ids }: { library: Library; only_ids?: Set<string> | null }) {
  const { resource, retry } = use_library_titles(WANT_QUERY, library);
  if (resource.status === 'error') return <CatalogStatus error={resource.error} retry={retry} />;
  if (resource.status !== 'ready') return null;
  const items = only_ids ? resource.data.items.filter(item => only_ids.has(item.title.id)) : resource.data.items;
  if (!items.length) return null;
  const total = only_ids ? items.length : resource.data.total;

  return <Shelf title="Want to watch" link={{ href: mine_route('want'), label: total === 1 ? '1 title' : `${total} titles` }}>
    {items.map(item => <Card entry={item.title} key={item.title.id} library={library} />)}
  </Shelf>;
}

export function Home({ library }: { library: Library }) {
  const { transfers } = use_transfers();
  const [downloaded_only, set_downloaded_only] = useState(false);
  const [refresh_key, set_refresh_key] = useState(0);
  const downloaded_ids = useMemo(() => downloaded_title_ids(transfers), [transfers]);
  const filter_ids = downloaded_only ? downloaded_ids : null;

  return <PullToRefresh on_refresh={() => { library.refresh(); set_refresh_key(count => count + 1); }}>
    <TrendingHero key={`hero:${refresh_key}`} library={library} />
    <div className="home-shelves page-gutter" key={`shelves:${refresh_key}`}>
      <OfflineBar
        downloaded_only={downloaded_only}
        downloaded_count={downloaded_ids.size}
        on_toggle_downloaded={() => set_downloaded_only(value => !value)}
      />
      <ContinueRow library={library} only_ids={filter_ids} />
      <TrendingRow library={library} only_ids={filter_ids} />
      <WantRow library={library} only_ids={filter_ids} />
    </div>
  </PullToRefresh>;
}
