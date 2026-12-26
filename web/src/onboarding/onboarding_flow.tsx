import { useEffect, useMemo, useRef, useState } from 'react';
import { Check } from 'lucide-react';
import { awaiting_items, use_title } from '../catalog/api';
import { error_message } from '../catalog/client';
import {
  create_onboarding_home_preferences,
  save_home_preferences,
  type HomeRowConfig,
} from '../catalog/home_preferences';
import { use_trending } from '../catalog/use_trending';
import type { Library } from '../library/use_library';
import type { PresetId } from '../playback/player/layout/types';
import { update_profile } from '../profiles/api';
import type { Profile } from '../profiles/types';
import { effective_region, notify_region_changed, type RegionCode } from '../region/regions';
import { Brand } from '../shell/brand';
import { framed } from '../title_bar/frame';
import { WindowStrip } from '../title_bar/window_strip';
import { show_toast } from '../ui/toast/toast_store';
import { HomeLayoutStep } from './home_layout_step';
import {
  commit_onboarding_player_preset,
  initial_onboarding_preset,
  use_onboarding_player_device,
} from './player_persistence';
import type { PlayerPreviewMedia } from './player_preview';
import { PlayerStep } from './player_step';
import { STEP_LABELS, type StepId } from './state';
import { TasteStep } from './taste_step';
import { use_device_kind } from './use_device';
import './onboarding.css';

export interface OnboardingFlowProps {
  profile: Profile;
  library: Library;
  on_profile_changed: () => void;
  on_complete: () => void;
}

export function OnboardingFlow({
  profile,
  library,
  on_profile_changed,
  on_complete,
}: OnboardingFlowProps) {
  const layout_device = use_device_kind();
  const player_device = use_onboarding_player_device();
  const [step, set_step] = useState<StepId>(1);
  const [featured_banner, set_featured_banner] = useState(true);
  const [rows, set_rows] = useState<HomeRowConfig[]>(() =>
    create_onboarding_home_preferences().rows.map(row => ({ ...row })),
  );
  const [selected_preset, set_selected_preset] = useState<PresetId | null>(null);
  const [region, set_region] = useState<RegionCode>(() => effective_region(profile.region));
  const [saving_region, set_saving_region] = useState(false);
  const [finishing, set_finishing] = useState(false);
  const previous_profile_id = useRef(profile.id);
  const preset = selected_preset ?? initial_onboarding_preset(player_device);

  useEffect(() => {
    if (previous_profile_id.current === profile.id) return;
    previous_profile_id.current = profile.id;
    set_step(1);
    set_featured_banner(true);
    set_rows(create_onboarding_home_preferences().rows.map(row => ({ ...row })));
    set_selected_preset(null);
    set_saving_region(false);
    set_finishing(false);
  }, [profile.id]);

  useEffect(() => {
    set_region(effective_region(profile.region));
  }, [profile.id, profile.region]);

  async function handle_region_change(next: RegionCode) {
    if (saving_region || next === region) return;
    const previous = region;
    set_region(next);
    set_saving_region(true);
    try {
      await update_profile(profile.id, { region: next });
      notify_region_changed();
      on_profile_changed();
    } catch (cause: unknown) {
      set_region(previous);
      show_toast({ message: error_message(cause, 'Could not update region.') });
    } finally {
      set_saving_region(false);
    }
  }

  const trending = use_trending({});
  const catalog_items = trending.resource.status === 'ready' ? trending.resource.data.items : [];
  const catalog_loading = awaiting_items(trending.resource);
  const catalog_error = trending.resource.status === 'error' ? trending.resource.error : null;

  const favorite_ids = useMemo(
    () => Object.entries(library.entries ?? {})
      .filter(([, entry]) => Boolean(entry.favorite))
      .map(([id]) => id),
    [library.entries],
  );

  const preview_candidate = useMemo(() => {
    const favored = favorite_ids.length > 0
      ? catalog_items.find(item => favorite_ids.includes(item.id))
      : undefined;
    return favored ?? catalog_items[0];
  }, [catalog_items, favorite_ids]);

  const preview_detail = use_title(preview_candidate?.id);
  const preview_media = useMemo<PlayerPreviewMedia | null>(() => {
    const hydrated = preview_detail.resource.status === 'ready'
      && preview_detail.resource.data.title.id === preview_candidate?.id
      ? preview_detail.resource.data.title
      : null;
    const backdrop = hydrated?.backdrop || hydrated?.artwork || preview_candidate?.artwork || null;
    const title = hydrated?.title ?? preview_candidate?.title ?? null;
    if (!backdrop && !title) return null;
    return { backdrop, title };
  }, [preview_candidate, preview_detail.resource]);

  async function finish(commit_player: boolean) {
    if (finishing) return;
    set_finishing(true);
    try {
      if (commit_player && profile.region !== region) {
        await update_profile(profile.id, { region });
        notify_region_changed();
        on_profile_changed();
      }
      save_home_preferences(profile.id, {
        featured_banner,
        rows,
        favorite_ids,
      });
      if (commit_player && selected_preset !== null) {
        await commit_onboarding_player_preset(selected_preset, player_device);
      }
      on_complete();
    } catch (cause: unknown) {
      show_toast({ message: error_message(cause, 'Could not finish setup.') });
    } finally {
      set_finishing(false);
    }
  }

  function handle_next() {
    if (step < 3) {
      set_step((step + 1) as StepId);
      return;
    }
    void finish(true);
  }

  function handle_back() {
    if (step > 1) set_step((step - 1) as StepId);
  }

  return (
    <div
      className="ob-shell"
      data-step={step}
      data-device={layout_device}
      data-framed={framed || undefined}
    >
      {framed && <WindowStrip />}
      <header className="ob-header">
        <div className="ob-brand">
          <Brand />
        </div>
        <nav className="ob-steps" aria-label="Setup steps">
          {STEP_LABELS.map(item => {
            const active = step === item.id;
            const done = step > item.id;
            return (
              <button
                key={item.id}
                type="button"
                className="ob-step-pill"
                disabled={finishing}
                aria-current={active ? 'step' : undefined}
                data-active={active || undefined}
                data-done={done || undefined}
                onClick={() => { if (!finishing) set_step(item.id); }}
              >
                <span className="ob-step-num">
                  {done ? <Check aria-hidden="true" /> : item.id}
                </span>
                <span>{item.label}</span>
              </button>
            );
          })}
        </nav>
        <button
          type="button"
          className="ob-skip"
          disabled={finishing}
          onClick={() => void finish(false)}
        >
          Skip
        </button>
      </header>

      <main className="ob-main">
        {step === 1 && (
          <TasteStep
            profile={profile}
            device={layout_device}
            library={library}
            region={region}
            saving_region={saving_region}
            on_region_change={next => void handle_region_change(next)}
            items={catalog_items}
            loading={catalog_loading}
            error={catalog_error}
            on_retry={trending.retry}
            on_profile_changed={on_profile_changed}
          />
        )}

        {step === 2 && (
          <HomeLayoutStep
            profile={profile}
            featured_banner={featured_banner}
            rows={rows}
            favorite_ids={favorite_ids}
            catalog_entries={catalog_items}
            on_toggle_featured_banner={set_featured_banner}
            on_change_rows={set_rows}
          />
        )}

        {step === 3 && (
          <PlayerStep
            preset={preset}
            on_select={set_selected_preset}
            device={player_device}
            preview_media={preview_media}
          />
        )}
      </main>

      <footer className="ob-footer">
        <div className="ob-footer-left">
          {step > 1 && (
            <button
              type="button"
              className="ob-btn-secondary"
              disabled={finishing}
              onClick={handle_back}
            >
              Back
            </button>
          )}
        </div>
        <div className="ob-footer-right">
          <button
            type="button"
            className="ob-btn-primary"
            disabled={finishing}
            onClick={handle_next}
          >
            {step === 3 ? 'Finish' : 'Continue'}
          </button>
        </div>
      </footer>
    </div>
  );
}
