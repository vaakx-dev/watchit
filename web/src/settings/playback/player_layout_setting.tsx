import { useEffect, useMemo, useRef, useState } from 'react';
import { Check, RotateCcw, SlidersHorizontal } from 'lucide-react';
import {
  build_preview_title,
  FULLSCREEN_STUB,
  PIP_STUB,
  PlayerPresetPreview,
  PREVIEW_ENGINE_STATE,
} from '../../onboarding/player_preview';
import { is_tv } from '../../platform/android_player';
import { IS_ANDROID_TAURI } from '../../platform/platform';
import { CustomOverlay, type EditorTarget } from '../../playback/player/layout/custom_overlay';
import { LayoutEditor, type DragPayload } from '../../playback/player/layout/layout_editor';
import '../../playback/player/layout/layout_editor.css';
import { build_preset_layout, PRESET_META } from '../../playback/player/layout/presets';
import { reset_device_layout, resolve_device_kind, set_active_layout, use_device_layout } from '../../playback/player/layout/store';
import type { DeviceKind, DockZone, PlayerLayout, PresetId, TimelinePlacement } from '../../playback/player/layout/types';
import { is_touch_player } from '../../playback/player/layout_controls';
import '../../playback/player/player.css';
import './player_layout_setting.css';

const NOOP = () => {};
const EMPTY_HOVER = {};

function use_current_device(): { device: DeviceKind; touch: boolean } {
  const [tv, set_tv] = useState(false);

  useEffect(() => {
    let alive = true;
    void is_tv().then(value => {
      if (alive) set_tv(value);
    });
    return () => { alive = false; };
  }, []);

  const touch = useMemo(() => is_touch_player(tv), [tv]);
  const device = useMemo(() => resolve_device_kind({ touch, tv, android: IS_ANDROID_TAURI }), [touch, tv]);
  return { device, touch };
}

function is_default_layout(layout: PlayerLayout, device: DeviceKind): boolean {
  if (layout.preset !== 'default') return false;
  return JSON.stringify(layout) === JSON.stringify(build_preset_layout('default', device));
}

function LayoutEditorModal({
  initial_device,
  touch,
  on_close,
}: {
  initial_device: DeviceKind;
  touch: boolean;
  on_close: () => void;
}) {
  const stage_ref = useRef<HTMLDivElement>(null);
  const drag_trigger_ref = useRef<((event: React.PointerEvent, payload: DragPayload) => void) | null>(null);
  const [device, set_device] = useState<DeviceKind>(initial_device);
  const stored = use_device_layout(device);
  const [draft_layout, set_draft_layout] = useState<PlayerLayout | null>(null);
  const [previewing, set_previewing] = useState(false);
  const [selected, set_selected] = useState<EditorTarget>({ kind: 'global' });
  const [drag_meta, set_drag_meta] = useState<{
    dragging_id: string | null;
    hover_zone: DockZone | TimelinePlacement | null;
    hover_group_id: string | null;
  }>({ dragging_id: null, hover_zone: null, hover_group_id: null });

  const title = useMemo(() => build_preview_title({ title: 'Now Playing' }), []);
  const active_layout = draft_layout ?? stored.active;

  return (
    <div className="player-layout-modal" role="dialog" aria-modal="true" aria-label="Customize player layout">
      <div ref={stage_ref} className="stage player-layout-modal-stage" data-desktop={device !== 'mobile' || undefined}>
        <div className="player-preview-backdrop" />
        <div className="player-preview-scrim" aria-hidden="true" />
        <div className="player-overlay" data-shown="">
          <CustomOverlay
            layout={active_layout}
            title={title}
            state={PREVIEW_ENGINE_STATE}
            max_volume={100}
            duration={3250}
            segments={[]}
            subtitles_active={true}
            sleep_badge={null}
            speed={1}
            has_episodes={true}
            has_next={true}
            menu={null}
            panel={null}
            party_active={false}
            fullscreen={FULLSCREEN_STUB}
            pip={PIP_STUB}
            captioned={false}
            editing={true}
            previewing={previewing}
            selected={selected}
            dragging_id={drag_meta.dragging_id}
            hover_zone={drag_meta.hover_zone}
            hover_group_id={drag_meta.hover_group_id}
            top_bar_hover={EMPTY_HOVER}
            bottom_bar_hover={EMPTY_HOVER}
            on_menu={NOOP}
            on_panel={NOOP}
            on_toggle_play={NOOP}
            on_seek={NOOP}
            on_seek_by={NOOP}
            on_stop={NOOP}
            on_next={NOOP}
            on_drag={NOOP}
            on_volume={NOOP}
            on_mute={NOOP}
            on_lock_screen={NOOP}
            on_toggle_always_on_top={device === 'desktop' ? NOOP : undefined}
            on_open_editor={NOOP}
            on_select_target={set_selected}
            on_drag_start={(event, payload) => drag_trigger_ref.current?.(event, payload)}
          />
        </div>
        <LayoutEditor
          device={device}
          initial_layout={stored.active}
          touch={touch}
          stage_ref={stage_ref}
          on_change_device={next_device => {
            set_device(next_device);
            set_selected({ kind: 'global' });
          }}
          on_live_layout={set_draft_layout}
          on_preview_change={set_previewing}
          on_done={(committed, extra_commits) => {
            if (extra_commits) {
              for (const [dev, dev_layout] of Object.entries(extra_commits)) {
                if (dev !== device && dev_layout) {
                  set_active_layout(dev as DeviceKind, dev_layout);
                }
              }
            }
            set_active_layout(device, committed);
            on_close();
          }}
          on_cancel={on_close}
          selected={selected}
          on_select={set_selected}
          on_drag_meta={set_drag_meta}
          drag_trigger_ref={drag_trigger_ref}
        />
      </div>
    </div>
  );
}

function PlayerLayoutSetting() {
  const { device, touch } = use_current_device();
  const device_state = use_device_layout(device);
  const [editor_open, set_editor_open] = useState(false);

  const active = device_state.active;
  const active_preset = active.preset;
  const is_default = useMemo(() => is_default_layout(active, device), [active, device]);
  const active_meta = PRESET_META.find(meta => meta.id === active_preset) ?? PRESET_META[0];

  function select_preset(preset: PresetId) {
    reset_device_layout(device, preset);
  }

  return (
    <div className="player-layout-setting">
      <div className="player-layout-preview-shell">
        <PlayerPresetPreview preset={active_preset} device={device} layout={active} />
      </div>

      <div className="player-layout-presets" role="radiogroup" aria-label="Player layout presets">
        {PRESET_META.map(meta => {
          const selected = active_preset === meta.id;
          return (
            <button
              key={meta.id}
              type="button"
              role="radio"
              aria-checked={selected}
              className="player-layout-preset"
              data-selected={selected || undefined}
              onClick={() => select_preset(meta.id)}
            >
              <span className="player-layout-preset-name">{meta.label}</span>
              {selected && <Check aria-hidden="true" />}
            </button>
          );
        })}
      </div>

      <div className="player-layout-footer">
        <span className="player-layout-summary">{active_meta?.summary ?? ''}</span>
        <div className="player-layout-actions">
          <button
            type="button"
            className="button secondary small"
            onClick={() => set_editor_open(true)}
          >
            <SlidersHorizontal aria-hidden="true" />
            Customize
          </button>
          <button
            type="button"
            className="button ghost small"
            disabled={is_default}
            onClick={() => reset_device_layout(device, 'default')}
          >
            <RotateCcw aria-hidden="true" />
            Reset
          </button>
        </div>
      </div>

      {editor_open && (
        <LayoutEditorModal
          initial_device={device}
          touch={touch}
          on_close={() => set_editor_open(false)}
        />
      )}
    </div>
  );
}

export { PlayerLayoutSetting };
