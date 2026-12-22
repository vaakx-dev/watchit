import { useState } from 'react';
import { Card } from '../components/card';
import { RankedCard } from '../components/ranked_card';
import { Shelf } from '../components/shelf';
import { ShelfSkeleton } from '../components/skeleton';
import { CatalogStatus } from '../components/status';
import { awaiting_items, use_catalog } from '../api';
import { active_home_profile_id, use_home_preferences, type HomeRowId } from '../home_preferences';
import type { CatalogQuery } from '../types';
import { use_picked } from '../use_picked';
import { use_trending } from '../use_trending';
import { discover_href } from '../../navigation/discover';
import { discover_route, mine_route } from '../../navigation/route';
import { use_library_titles } from '../../library/use_library_titles';
import type { Library } from '../../library/use_library';
import type { Profile } from '../../profiles/types';
import { use_downloaded_title_ids } from '../../torrents/transfer_store';
import { OfflineBar } from '../../ui/offline/offline_bar';
import { PullToRefresh } from '../../ui/pull_to_refresh';
import { ContinueRow } from './home_continue';
import { TrendingHero } from './home_hero';

const SHELF_COUNT = 12;
const TRENDING_COUNT = 10;
const WANT_QUERY = { shelf: 'want', kind: 'all', sort: 'recent', page: 1 } as const;
const TOP_RATED_QUERY: Partial<CatalogQuery> = { kind: 'all', sort: 'top_rated', page: 1 };
const NEW_RELEASES_QUERY: Partial<CatalogQuery> = { kind: 'all', sort: 'newest', page: 1 };

function PickedRow({
  favorite_ids,
  library,
  only_ids,
}: {
  favorite_ids: readonly string[];
  library: Library;
  only_ids?: ReadonlySet<string> | null;
}) {
  const { items, loading } = use_picked(favorite_ids, library, [], SHELF_COUNT);
  if (loading) return <ShelfSkeleton title="Picked for you" />;
  const filtered = only_ids ? items.filter(entry => only_ids.has(entry.id)) : items;
  if (!filtered.length) return null;

  return <Shelf title="Picked for you" link={{ href: discover_route('all'), label: 'Discover' }}>
    {filtered.slice(0, SHELF_COUNT).map(entry => <Card entry={entry} key={entry.id} library={library} />)}
  </Shelf>;
}

function TrendingRow({ library, only_ids }: { library: Library; only_ids?: ReadonlySet<string> | null }) {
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

function CatalogRow({
  title,
  query,
  link,
  library,
  only_ids,
}: {
  title: string;
  query: Partial<CatalogQuery>;
  link: { href: string; label: string };
  library: Library;
  only_ids?: ReadonlySet<string> | null;
}) {
  const { resource, retry } = use_catalog(query);
  if (awaiting_items(resource)) return <ShelfSkeleton title={title} />;
  if (resource.status === 'error') return <CatalogStatus error={resource.error} retry={retry} />;
  if (resource.status !== 'ready') return null;
  const filtered = only_ids ? resource.data.items.filter(entry => only_ids.has(entry.id)) : resource.data.items;
  if (!filtered.length) return null;

  return <Shelf title={title} link={link}>
    {filtered.slice(0, SHELF_COUNT).map(entry => <Card entry={entry} key={entry.id} library={library} />)}
  </Shelf>;
}

function WantRow({ library, only_ids }: { library: Library; only_ids?: ReadonlySet<string> | null }) {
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

function HomeShelf({
  id,
  favorite_ids,
  library,
  only_ids,
}: {
  id: HomeRowId;
  favorite_ids: readonly string[];
  library: Library;
  only_ids?: ReadonlySet<string> | null;
}) {
  switch (id) {
    case 'picked':
      return <PickedRow favorite_ids={favorite_ids} library={library} only_ids={only_ids} />;
    case 'trending':
      return <TrendingRow library={library} only_ids={only_ids} />;
    case 'top_rated':
      return <CatalogRow
        title="Top rated"
        query={TOP_RATED_QUERY}
        link={{ href: discover_href({ sort: 'top_rated' }), label: 'All top rated' }}
        library={library}
        only_ids={only_ids}
      />;
    case 'new_releases':
      return <CatalogRow
        title="New releases"
        query={NEW_RELEASES_QUERY}
        link={{ href: discover_href({ sort: 'newest' }), label: 'All new releases' }}
        library={library}
        only_ids={only_ids}
      />;
    case 'want':
      return <WantRow library={library} only_ids={only_ids} />;
  }
}

export function Home({ library, profile }: { library: Library; profile?: Profile }) {
  const [downloaded_only, set_downloaded_only] = useState(false);
  const [refresh_key, set_refresh_key] = useState(0);
  const filter_ids = use_downloaded_title_ids(downloaded_only);
  const profile_id = active_home_profile_id(profile);
  const preferences = use_home_preferences(profile_id);
  const visible_rows = preferences.rows.filter(row => row.visible);

  return <PullToRefresh on_refresh={() => { library.refresh(); set_refresh_key(count => count + 1); }}>
    {preferences.featured_banner && (
      <TrendingHero
        key={`hero:${profile_id}:${refresh_key}`}
        library={library}
        favorite_ids={preferences.favorite_ids}
        profile_name={profile?.name}
      />
    )}
    <div className="home-shelves page-gutter" key={`shelves:${profile_id}:${refresh_key}`}>
      <OfflineBar
        downloaded_only={downloaded_only}
        on_toggle_downloaded={() => set_downloaded_only(value => !value)}
      />
      <ContinueRow library={library} only_ids={filter_ids} />
      {visible_rows.map(row => (
        <HomeShelf
          key={row.id}
          id={row.id}
          favorite_ids={preferences.favorite_ids}
          library={library}
          only_ids={filter_ids}
        />
      ))}
    </div>
  </PullToRefresh>;
}
