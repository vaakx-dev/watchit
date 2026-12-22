import { useEffect, useState } from 'react';
import { ArrowDown, ArrowUp, Eye, EyeOff } from 'lucide-react';
import { use_catalog, use_title } from '../catalog/api';
import { move_home_row, toggle_home_row, type HomeRowConfig, type HomeRowId } from '../catalog/home_preferences';
import type { CatalogEntry } from '../catalog/types';
import { use_picked } from '../catalog/use_picked';
import { use_trending } from '../catalog/use_trending';
import type { DeviceKind } from '../playback/player/layout/types';
import { ProfileAvatar } from '../profiles/avatar';
import type { Profile } from '../profiles/types';
import { Brand } from '../shell/brand';
import './home_layout_step.css';

const PREVIEW_CARDS = 5;
const MOBILE_QUERY = '(max-width: 759px)';
const TOP_RATED_QUERY = { kind: 'all', sort: 'top_rated', page: 1 } as const;
const NEW_RELEASES_QUERY = { kind: 'all', sort: 'newest', page: 1 } as const;

export interface HomeLayoutStepProps {
  profile: Profile;
  device?: DeviceKind;
  featured_banner: boolean;
  rows: readonly HomeRowConfig[];
  favorite_ids: readonly string[];
  catalog_entries?: readonly CatalogEntry[];
  on_toggle_featured_banner: (next: boolean) => void;
  on_change_rows: (next: HomeRowConfig[]) => void;
}

function use_compact_preview(): boolean {
  const [compact, set_compact] = useState(() => (
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia(MOBILE_QUERY).matches
      : false
  ));

  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    const media = window.matchMedia(MOBILE_QUERY);
    const update = () => set_compact(media.matches);
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, []);

  return compact;
}

function slice_with_fallback(
  primary: readonly CatalogEntry[],
  fallback: readonly CatalogEntry[],
  offset: number,
): CatalogEntry[] {
  const seen = new Set<string>();
  const result: CatalogEntry[] = [];
  for (const entry of primary) {
    if (!entry.artwork || seen.has(entry.id)) continue;
    seen.add(entry.id);
    result.push(entry);
    if (result.length >= PREVIEW_CARDS) return result;
  }
  const rotated = fallback.length ? [...fallback.slice(offset), ...fallback.slice(0, offset)] : [];
  for (const entry of rotated) {
    if (!entry.artwork || seen.has(entry.id)) continue;
    seen.add(entry.id);
    result.push(entry);
    if (result.length >= PREVIEW_CARDS) return result;
  }
  return result;
}

export function HomeLayoutStep({
  profile,
  device,
  featured_banner,
  rows,
  favorite_ids,
  catalog_entries = [],
  on_toggle_featured_banner,
  on_change_rows,
}: HomeLayoutStepProps) {
  const detected_compact = use_compact_preview();
  const compact = device ? device === 'mobile' : detected_compact;
  const trending = use_trending({});
  const top_rated = use_catalog(TOP_RATED_QUERY);
  const new_releases = use_catalog(NEW_RELEASES_QUERY);
  const picked = use_picked(favorite_ids, null, catalog_entries, PREVIEW_CARDS + 2);

  const trending_items = trending.resource.status === 'ready' ? trending.resource.data.items : [];
  const top_rated_items = top_rated.resource.status === 'ready' ? top_rated.resource.data.items : [];
  const new_release_items = new_releases.resource.status === 'ready' ? new_releases.resource.data.items : [];
  const fallback_pool = catalog_entries.length ? catalog_entries : (trending_items.length ? trending_items : top_rated_items);

  const hero_candidate = (favorite_ids.length > 0 ? picked.items[0] : undefined)
    ?? trending_items[0]
    ?? picked.items[0]
    ?? fallback_pool[0];
  const hero_detail = use_title(hero_candidate?.id);
  const hydrated_hero = hero_detail.resource.status === 'ready' && hero_detail.resource.data.title.id === hero_candidate?.id
    ? hero_detail.resource.data.title
    : null;
  const hero_image = hydrated_hero?.backdrop || hydrated_hero?.artwork || hero_candidate?.artwork || '';
  const hero_title = hydrated_hero?.title ?? hero_candidate?.title ?? '';

  function entries_for_row(id: HomeRowId, index: number): CatalogEntry[] {
    switch (id) {
      case 'picked':
        return slice_with_fallback(picked.items, fallback_pool, index * 2);
      case 'trending':
        return slice_with_fallback(trending_items, fallback_pool, index * 2);
      case 'top_rated':
        return slice_with_fallback(top_rated_items, fallback_pool, index * 2);
      case 'new_releases':
        return slice_with_fallback(new_release_items, fallback_pool, index * 2);
      case 'want':
        return slice_with_fallback([], fallback_pool, index * 2);
    }
  }

  const max_shelves = compact ? (featured_banner ? 1 : 2) : (featured_banner ? 3 : 4);
  const visible_rows = rows.filter(row => row.visible).slice(0, max_shelves);
  const profile_label = profile.name.trim() || 'you';

  return (
    <section className="ob-stage ob-stage-home" aria-labelledby="ob-home-heading">
      <div className="ob-heading-copy">
        <h1 id="ob-home-heading">Arrange your Home page</h1>
        <p>Reorder or hide rows. Everything updates live.</p>
      </div>

      <div className="ob-home-split">
        <div className="ob-mini-home" aria-label="Live Home page preview">
          <div className="ob-mini-chrome">
            <Brand icon_only={true} />
            <span className="ob-mini-nav" aria-hidden="true">
              <span className="ob-mini-dot active" />
              <span className="ob-mini-dot" />
              <span className="ob-mini-dot" />
            </span>
            <span className="ob-mini-avatar">
              <ProfileAvatar profile={profile} />
            </span>
          </div>

          {featured_banner && (
            <div className="ob-mini-hero">
              {hero_image ? <img src={hero_image} alt="" /> : <div className="ob-mini-hero-placeholder" />}
              <div className="ob-mini-hero-copy">
                <span className="ob-mini-eyebrow">Picked for {profile_label}</span>
                <strong>{hero_title || 'Featured pick'}</strong>
              </div>
            </div>
          )}

          <div className="ob-mini-shelves">
            {visible_rows.map((row, row_index) => {
              const items = entries_for_row(row.id, row_index);
              return (
                <div key={row.id} className="ob-mini-shelf">
                  <span className="ob-mini-shelf-title">{row.label}</span>
                  <div className="ob-mini-cards">
                    {items.length > 0
                      ? items.map(entry => <img key={entry.id} src={entry.artwork} alt="" />)
                      : Array.from({ length: PREVIEW_CARDS }, (_, slot) => (
                        <span key={slot} className="ob-mini-card-placeholder" aria-hidden="true" />
                      ))}
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className="ob-home-controls">
          <div className="ob-toggle-row">
            <div>
              <strong>Featured banner</strong>
              <span>Show a spotlight pick at the top of your Home page</span>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={featured_banner}
              aria-label="Featured banner"
              className="ob-switch"
              onClick={() => on_toggle_featured_banner(!featured_banner)}
            >
              <span className="ob-switch-thumb" />
            </button>
          </div>

          <div className="ob-row-list" role="list" aria-label="Home page rows">
            {rows.map((row, index) => (
              <div key={row.id} className="ob-row-item" role="listitem" data-hidden={!row.visible || undefined}>
                <span className="ob-row-name">{row.label}</span>
                <div className="ob-row-actions">
                  <button
                    type="button"
                    className="ob-icon-btn"
                    aria-label={`Move ${row.label} up`}
                    disabled={index === 0}
                    onClick={() => on_change_rows(move_home_row(rows, index, -1))}
                  >
                    <ArrowUp />
                  </button>
                  <button
                    type="button"
                    className="ob-icon-btn"
                    aria-label={`Move ${row.label} down`}
                    disabled={index === rows.length - 1}
                    onClick={() => on_change_rows(move_home_row(rows, index, 1))}
                  >
                    <ArrowDown />
                  </button>
                  <button
                    type="button"
                    className="ob-icon-btn"
                    aria-label={row.visible ? `Hide ${row.label}` : `Show ${row.label}`}
                    aria-pressed={row.visible}
                    onClick={() => on_change_rows(toggle_home_row(rows, row.id))}
                  >
                    {row.visible ? <Eye /> : <EyeOff />}
                  </button>
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>
    </section>
  );
}
