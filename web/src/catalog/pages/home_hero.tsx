import { useRef, useState, type FocusEvent, type TouchEvent } from 'react';
import { Hero } from '../components/hero';
import { HeroSkeleton } from '../components/skeleton';
import { CatalogStatus } from '../components/status';
import { awaiting_items, use_title, use_visible } from '../api';
import { use_picked } from '../use_picked';
import { use_rotation } from '../use_rotation';
import { use_trending } from '../use_trending';
import type { CatalogEntry, TrendingEntry } from '../types';
import { STATUSES } from '../../library/types';
import type { Library } from '../../library/use_library';

const PICKS = 5;
const SWIPE_THRESHOLD_PX = 42;
export const HERO_QUERY = { hide: [...STATUSES], hero: true };

type HeroCandidate = CatalogEntry & { rank?: number; backdrop?: string; synopsis?: string };

function is_trending_entry(entry: HeroCandidate): entry is TrendingEntry {
  return typeof entry.rank === 'number';
}

function Reason({ pick, personalized, profile_name }: { pick: HeroCandidate; personalized: boolean; profile_name?: string }) {
  if (personalized) {
    return <><strong>Picked for {profile_name?.trim() || 'you'}</strong></>;
  }
  if (is_trending_entry(pick)) {
    return <><strong>#{pick.rank} trending</strong> in {pick.kind === 'movie' ? 'Movies' : 'Series'}</>;
  }
  return <><strong>Featured</strong> in {pick.kind === 'movie' ? 'Movies' : 'Series'}</>;
}

function Failure({ error, retry }: { error: string; retry: () => void }) {
  return <div className="home-loading"><CatalogStatus error={error} retry={retry} /></div>;
}

export function needs_hero_title(pick: HeroCandidate | undefined): boolean {
  if (!pick) return false;
  return pick.kind === 'series' || !pick.backdrop || !pick.synopsis;
}

export interface TrendingHeroProps {
  library: Library;
  favorite_ids?: readonly string[];
  profile_name?: string;
}

export function TrendingHero({ library, favorite_ids = [], profile_name }: TrendingHeroProps) {
  const trending = use_trending(HERO_QUERY);
  const picked = use_picked(favorite_ids, library, [], PICKS);
  const personalized = picked.has_favorites && picked.items.length > 0;
  const trending_picks: HeroCandidate[] = trending.resource.status === 'ready' ? trending.resource.data.items.slice(0, PICKS) : [];
  const picks: HeroCandidate[] = personalized ? picked.items.slice(0, PICKS) : trending_picks;

  const [held, set_held] = useState(false);
  const [still] = useState(() => window.matchMedia('(prefers-reduced-motion: reduce)').matches);
  const visible = use_visible();
  const [index, show] = use_rotation(picks.length, held || still || !visible);
  const pick = picks.at(index);
  const next_pick = picks.length > 1 ? picks.at((index + 1) % picks.length) : undefined;
  const { resource } = use_title(needs_hero_title(pick) ? pick?.id : undefined);
  const swipe = useRef<{ x: number; y: number } | null>(null);
  use_title(needs_hero_title(next_pick) ? next_pick?.id : undefined);

  function release(event: FocusEvent) {
    if (!event.currentTarget.contains(event.relatedTarget)) set_held(false);
  }

  function on_touch_start(event: TouchEvent<HTMLDivElement>) {
    if (picks.length <= 1 || event.touches.length !== 1) return;
    const touch = event.touches[0];
    if (touch) swipe.current = { x: touch.clientX, y: touch.clientY };
  }

  function on_touch_end(event: TouchEvent<HTMLDivElement>) {
    const start = swipe.current;
    swipe.current = null;
    if (!start || picks.length <= 1) return;
    const touch = event.changedTouches[0];
    if (!touch) return;
    const dx = touch.clientX - start.x;
    const dy = touch.clientY - start.y;
    if (Math.abs(dx) < SWIPE_THRESHOLD_PX || Math.abs(dx) <= Math.abs(dy) * 1.2) return;
    const next = dx < 0 ? (index + 1) % picks.length : (index - 1 + picks.length) % picks.length;
    show(next);
  }

  if (!personalized && trending.resource.status === 'error') {
    return <Failure error={trending.resource.error} retry={trending.retry} />;
  }
  if (!picks.length && (picked.loading || awaiting_items(trending.resource))) {
    return <HeroSkeleton />;
  }
  if (!pick) return null;

  const hydrated = resource.status === 'ready' && resource.data.title.id === pick.id ? resource.data : null;
  const title = hydrated?.title ?? pick;
  const progress = hydrated?.progress ?? null;

  return <div className="trending-hero" onPointerEnter={() => set_held(true)} onPointerLeave={() => set_held(false)}
    onFocus={() => set_held(true)} onBlur={release} onTouchStart={on_touch_start} onTouchEnd={on_touch_end} onTouchCancel={() => { swipe.current = null; }}>
    <Hero key={pick.id} title={title} progress={progress} reason={<Reason pick={pick} personalized={personalized} profile_name={profile_name} />} library={library}>
      {picks.length > 1 && <div className="hero-picks" role="group" aria-label={personalized ? 'Picked for you' : 'Trending picks'}>
        {picks.map((item, position) => <button type="button" key={item.id} aria-label={item.title} aria-pressed={position === index}
          onClick={() => show(position)} />)}
      </div>}
    </Hero>
  </div>;
}
