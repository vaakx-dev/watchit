import { useEffect, useMemo, useState, type KeyboardEvent } from 'react';
import { Check } from 'lucide-react';
import { use_catalog, use_title } from '../catalog/api';
import { PRESET_LABELS, PRESET_META } from '../playback/player/layout/presets';
import type { DeviceKind, PresetId } from '../playback/player/layout/types';
import { use_onboarding_player_device } from './player_persistence';
import { PlayerPresetPreview, type PlayerPreviewMedia } from './player_preview';
import './player_step.css';

interface PlayerStepProps {
  preset: PresetId;
  on_select: (preset: PresetId) => void;
  device?: DeviceKind;
  preview_media?: PlayerPreviewMedia | null;
  preview_title_id?: string | null;
}

const COMPACT_MEDIA_QUERY = '(max-width: 759px)';
const FALLBACK_CATALOG_QUERY = { kind: 'all', sort: 'trending', page: 1 } as const;

function use_compact_viewport(): boolean {
  const [compact, set_compact] = useState(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
    return window.matchMedia(COMPACT_MEDIA_QUERY).matches;
  });

  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    const media = window.matchMedia(COMPACT_MEDIA_QUERY);
    const update = () => set_compact(media.matches);
    update();
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, []);

  return compact;
}

function use_resolved_preview_media(
  preview_media?: PlayerPreviewMedia | null,
  preview_title_id?: string | null,
): PlayerPreviewMedia | null {
  const has_backdrop = Boolean(preview_media?.backdrop?.trim());
  const needs_catalog = !has_backdrop && !preview_title_id;
  const catalog = use_catalog(needs_catalog ? FALLBACK_CATALOG_QUERY : null);
  const catalog_first = catalog.resource.status === 'ready' ? catalog.resource.data.items[0] : undefined;
  const target_id = has_backdrop ? undefined : (preview_title_id ?? catalog_first?.id);
  const detail = use_title(target_id);

  return useMemo(() => {
    if (has_backdrop) return preview_media ?? null;
    const hydrated = detail.resource.status === 'ready' && detail.resource.data.title.id === target_id
      ? detail.resource.data.title
      : null;
    if (hydrated) {
      return {
        backdrop: preview_media?.backdrop ?? (hydrated.backdrop || hydrated.artwork || null),
        title: preview_media?.title ?? hydrated.title,
        series_title: preview_media?.series_title ?? hydrated.series?.title ?? null,
        season: preview_media?.season ?? hydrated.season,
        episode: preview_media?.episode ?? hydrated.episode,
      };
    }
    if (catalog_first) {
      return {
        backdrop: preview_media?.backdrop ?? (catalog_first.artwork || null),
        title: preview_media?.title ?? catalog_first.title,
        series_title: preview_media?.series_title ?? null,
        season: preview_media?.season ?? null,
        episode: preview_media?.episode ?? null,
      };
    }
    return preview_media ?? null;
  }, [catalog_first, detail.resource, has_backdrop, preview_media, target_id]);
}

function handle_radio_keys(event: KeyboardEvent<HTMLDivElement>, current: PresetId, on_select: (preset: PresetId) => void) {
  const index = PRESET_META.findIndex(meta => meta.id === current);
  if (index < 0) return;

  let next_index: number | null = null;
  if (event.key === 'ArrowRight' || event.key === 'ArrowDown') {
    next_index = (index + 1) % PRESET_META.length;
  } else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') {
    next_index = (index - 1 + PRESET_META.length) % PRESET_META.length;
  }

  if (next_index === null) return;
  const next_meta = PRESET_META[next_index];
  if (!next_meta) return;
  event.preventDefault();
  on_select(next_meta.id);
}

function PlayerStep({ preset, on_select, device, preview_media, preview_title_id }: PlayerStepProps) {
  const detected_device = use_onboarding_player_device();
  const active_device = device ?? detected_device;
  const compact_viewport = use_compact_viewport();
  const mobile_layout = active_device === 'mobile' || compact_viewport;
  const active_meta = PRESET_META.find(meta => meta.id === preset) ?? PRESET_META[0];
  const resolved_media = use_resolved_preview_media(preview_media, preview_title_id);

  return (
    <section className="ob-stage ob-stage-player" aria-labelledby="ob-player-heading">
      <div className="ob-heading-copy">
        <h1 id="ob-player-heading">Choose your player</h1>
        <p>Pick a control layout. You can customise every control later.</p>
      </div>

      {mobile_layout ? (
        <div className="ob-player-mobile">
          <div className="ob-player-featured" data-active-preset={preset}>
            <PlayerPresetPreview preset={preset} device={active_device} preview_media={resolved_media} />
            <div className="ob-player-featured-meta">
              <strong>{PRESET_LABELS[preset]}</strong>
              <span>{active_meta?.summary ?? ''}</span>
            </div>
          </div>

          <div
            className="ob-player-grid ob-player-grid-mobile"
            role="radiogroup"
            aria-label="Player layout presets"
            onKeyDown={event => handle_radio_keys(event, preset, on_select)}
          >
            {PRESET_META.map(meta => {
              const selected = preset === meta.id;
              return (
                <button
                  key={meta.id}
                  type="button"
                  role="radio"
                  aria-checked={selected}
                  className="ob-preset-card ob-preset-card-compact"
                  data-selected={selected || undefined}
                  data-preset-card={meta.id}
                  onClick={() => on_select(meta.id)}
                >
                  <PlayerPresetPreview preset={meta.id} device={active_device} preview_media={resolved_media} />
                  <div className="ob-preset-bar">
                    <strong>{meta.label}</strong>
                    {selected && (
                      <span className="ob-preset-check" aria-hidden="true">
                        <Check />
                      </span>
                    )}
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      ) : (
        <div
          className="ob-player-grid"
          role="radiogroup"
          aria-label="Player layout presets"
          onKeyDown={event => handle_radio_keys(event, preset, on_select)}
        >
          {PRESET_META.map(meta => {
            const selected = preset === meta.id;
            return (
              <button
                key={meta.id}
                type="button"
                role="radio"
                aria-checked={selected}
                className="ob-preset-card"
                data-selected={selected || undefined}
                data-preset-card={meta.id}
                onClick={() => on_select(meta.id)}
              >
                <PlayerPresetPreview preset={meta.id} device={active_device} preview_media={resolved_media} />
                <div className="ob-preset-bar">
                  <div className="ob-preset-copy">
                    <strong>{meta.label}</strong>
                    <span>{meta.summary}</span>
                  </div>
                  <span className="ob-preset-check" data-checked={selected || undefined} aria-hidden="true">
                    {selected && <Check />}
                  </span>
                </div>
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}

export {
  PlayerStep,
  type PlayerStepProps,
};
