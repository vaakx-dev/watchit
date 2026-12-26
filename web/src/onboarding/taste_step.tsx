import { useEffect, useRef, useState } from 'react';
import { Check, Globe, Shuffle } from 'lucide-react';
import { error_message } from '../catalog/client';
import type { CatalogEntry } from '../catalog/types';
import type { Library } from '../library/use_library';
import type { DeviceKind } from '../playback/player/layout/types';
import { shuffle_avatar, update_profile } from '../profiles/api';
import { ProfileAvatar } from '../profiles/avatar';
import { PROFILE_NAME_LIMIT, type Profile } from '../profiles/types';
import { REGIONS, type RegionCode } from '../region/regions';
import { show_toast } from '../ui/toast/toast_store';

interface TasteStepProps {
  profile: Profile;
  device: DeviceKind;
  library: Library;
  region: RegionCode;
  saving_region: boolean;
  on_region_change: (next: RegionCode) => void;
  items: readonly CatalogEntry[];
  loading: boolean;
  error: string | null;
  on_retry: () => void;
  on_profile_changed: () => void;
}

function poster_limit(device: DeviceKind): number {
  return device === 'mobile' ? 9 : 12;
}

export function TasteStep({
  profile,
  device,
  library,
  region,
  saving_region,
  on_region_change,
  items,
  loading,
  error,
  on_retry,
  on_profile_changed,
}: TasteStepProps) {
  const [name, set_name] = useState(profile.name);
  const [shuffling, set_shuffling] = useState(false);
  const [saving_name, set_saving_name] = useState(false);
  const saved_name = useRef(profile.name);

  useEffect(() => {
    set_name(profile.name);
    saved_name.current = profile.name;
  }, [profile.id, profile.name]);

  async function handle_shuffle() {
    if (shuffling) return;
    set_shuffling(true);
    try {
      await shuffle_avatar(profile.id);
      on_profile_changed();
    } catch (cause: unknown) {
      show_toast({ message: error_message(cause, 'Could not shuffle avatar.') });
    } finally {
      set_shuffling(false);
    }
  }

  async function commit_name() {
    const trimmed = name.trim();
    if (!trimmed) {
      set_name(saved_name.current);
      return;
    }
    if (trimmed === saved_name.current || saving_name) return;
    set_saving_name(true);
    try {
      const updated = await update_profile(profile.id, { name: trimmed });
      saved_name.current = updated.name;
      set_name(updated.name);
      on_profile_changed();
    } catch (cause: unknown) {
      set_name(saved_name.current);
      show_toast({ message: error_message(cause, 'Could not rename profile.') });
    } finally {
      set_saving_name(false);
    }
  }

  function toggle_favorite(entry: CatalogEntry) {
    const selected = Boolean((library.entries ?? {})[entry.id]?.favorite);
    void library.update(entry.id, { favorite: !selected });
  }

  const limit = poster_limit(device);
  const poster_items = items.slice(0, limit);

  return (
    <section className="ob-stage ob-stage-taste" aria-labelledby="ob-taste-heading">
      <div className="ob-heading-row">
        <div className="ob-heading-copy">
          <h1 id="ob-taste-heading">Pick a few favourites</h1>
          <p>Optional — helps tune Home right away.</p>
        </div>
        <div className="ob-identity-controls">
          <label className="ob-region-pill">
            <Globe className="ob-region-icon" aria-hidden="true" />
            <select
              className="ob-region-select"
              aria-label="Region"
              value={region}
              disabled={saving_region}
              onChange={event => on_region_change(event.target.value as RegionCode)}
            >
              {REGIONS.map(option => (
                <option key={option.code} value={option.code}>{option.label}</option>
              ))}
            </select>
          </label>
          <div className="ob-profile-pill">
            <button
              type="button"
              className="ob-avatar-btn"
              aria-label="Shuffle avatar"
              disabled={shuffling}
              onClick={() => void handle_shuffle()}
            >
              <ProfileAvatar profile={profile} />
              <span className="ob-avatar-shuffle" aria-hidden="true">
                <Shuffle />
              </span>
            </button>
            <input
              className="ob-name-input"
              type="text"
              value={name}
              disabled={saving_name}
              onChange={event => set_name(event.target.value)}
              onBlur={() => void commit_name()}
              onKeyDown={event => {
                if (event.key === 'Enter') event.currentTarget.blur();
              }}
              aria-label="Profile name"
              maxLength={PROFILE_NAME_LIMIT}
            />
          </div>
        </div>
      </div>

      {loading && poster_items.length === 0 ? (
        <div className="ob-poster-grid" aria-label="Loading catalog" aria-busy="true">
          {Array.from({ length: limit }, (_, index) => (
            <div key={index} className="ob-poster-card ob-poster-skeleton" />
          ))}
        </div>
      ) : error && poster_items.length === 0 ? (
        <div className="ob-stage-message" role="alert">
          <p>{error}</p>
          <button type="button" className="ob-btn-secondary" onClick={on_retry}>
            Try again
          </button>
        </div>
      ) : poster_items.length === 0 ? (
        <div className="ob-stage-message">
          <p>The catalog is still warming up. You can continue now and pick favourites later.</p>
          <button type="button" className="ob-btn-secondary" onClick={on_retry}>
            Refresh catalog
          </button>
        </div>
      ) : (
        <div className="ob-poster-grid" role="group" aria-label="Pick favourites">
          {poster_items.map(entry => {
            const selected = Boolean((library.entries ?? {})[entry.id]?.favorite);
            return (
              <button
                key={entry.id}
                type="button"
                className="ob-poster-card"
                aria-pressed={selected}
                onClick={() => toggle_favorite(entry)}
              >
                {entry.artwork ? (
                  <img src={entry.artwork} alt={entry.title} loading="lazy" />
                ) : (
                  <span className="ob-poster-fallback" aria-hidden="true" />
                )}
                <span className="ob-poster-scrim" aria-hidden="true" />
                <span className="ob-poster-title">{entry.title}</span>
                {selected && (
                  <span className="ob-poster-check" aria-hidden="true">
                    <Check />
                  </span>
                )}
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}
