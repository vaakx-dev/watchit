import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent, type PointerEvent, type RefObject } from 'react';
import { FastForward, LockOpen, RotateCcw, RotateCw, Sun, Volume2 } from 'lucide-react';
import { read } from '../../catalog/client';
import { episode_code } from '../../catalog/episodes';
import type { EpisodeEntry, Title } from '../../catalog/types';
import type { Library } from '../../library/use_library';
import { register_back_handler } from '../../navigation/back_handler';
import {
  is_tv,
  native_get_brightness,
  native_get_volume,
  native_haptic,
  native_player_set_controls_visible,
  native_set_brightness,
  native_set_orientation_lock,
  native_set_volume,
  type ResizeMode,
} from '../../platform/android_player';
import { set_always_on_top } from '../../platform/desktop_bridge';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import { pc_media_stream_url } from '../../sync/api';
import { framed } from '../../title_bar/frame';
import type { SnapPointer } from '../../title_bar/use_snap_button';
import { WindowControls } from '../../title_bar/window_controls';
import { use_auto_next } from '../binge/use_auto_next';
import { use_next_preload } from '../binge/use_next_preload';
import { desktop } from '../engine/mpv_bridge';
import { use_engine } from '../engine/use_engine';
import type { Panel } from '../panels/panel';
import { PartyHud } from '../party/party_hud';
import type { PartyController } from '../party/use_party';
import { use_party_sync } from '../party/use_party_sync';
import { use_progress_report } from '../progress/use_progress_report';
import { should_show_ending, skip_segment_label } from '../segments/segments';
import { use_segments } from '../segments/use_segments';
import { use_session } from '../session/use_session';
import { source_key, source_label, type PlaySource } from '../sources/types';
import { use_file_source } from '../sources/use_file_source';
import { use_stall_fallback } from '../sources/use_stall_fallback';
import { external_subtitle_vtt_url, use_external_subtitles } from '../subtitles/external';
import { Bezel } from './bezel';
import { clock } from './clock';
import { ENDING_SECONDS, EndingCard } from './ending_card';
import { CustomOverlay, type EditorTarget } from './layout/custom_overlay';
import { LayoutEditor, type DragPayload } from './layout/layout_editor';
import { resolve_device_kind, set_active_layout, use_device_layout } from './layout/store';
import type { DeviceKind, DockZone, PlayerLayout, TimelinePlacement } from './layout/types';
import './layout/layout_editor.css';
import { is_touch_player } from './layout_controls';
import { SettingsMenu, type SettingsMenuPage } from './settings_menu';
import { resolve_stage_context_menu_action } from './stage_context_menu';
import { ShortcutsModal } from './shortcuts_modal';
import { use_sleep_timer } from './sleep_timer';
import { buffering_pill_text, stage_loading_layout, stage_locks_hud } from './stage_message';
import { StageStatus } from './stage_status';
import { StatsOverlay } from './stats_overlay';
import { subtitle_css_vars, use_subtitle_style } from './subtitle_style';
import { back_href } from './top_bar';
import { pointer_enters_rect, use_idle } from './use_idle';
import { use_media_session } from './use_media_session';
import { use_pip } from './use_pip';
import { next_speed_step, use_shortcuts } from './use_shortcuts';
import { use_show_prefs } from './use_show_prefs';
import { use_stage_load } from './use_stage_load';
import { use_surface_clicks } from './use_surface_clicks';
import { use_tracks } from './use_tracks';

type Props = {
  title: Title;
  source: PlaySource;
  start: number;
  position: RefObject<number>;
  next: EpisodeEntry | null;
  library: Library;
  panel: Panel | null;
  party: PartyController;
  has_episodes: boolean;
  fullscreen: { active: boolean; toggle: () => void };
  switched_from: PlaySource | null;
  on_stall: (() => void) | null;
  on_panel: (panel: Panel | null) => void;
};

const HOLD_SPEED = 2;

function use_transparent_window(active: boolean) {
  useEffect(() => {
    if (!active) return;
    document.documentElement.classList.add('mpv-layer');
    return () => document.documentElement.classList.remove('mpv-layer');
  }, [active]);
}

export function MediaStage({ title, source, start, position, next, library, panel, party, has_episodes, fullscreen, switched_from, on_stall, on_panel }: Props) {
  const video = useRef<HTMLVideoElement>(null);
  const stage_ref = useRef<HTMLDivElement>(null);
  const drag_trigger_ref = useRef<((event: PointerEvent, payload: DragPayload) => void) | null>(null);
  const { style: subtitle_style, update: update_subtitle_style } = use_subtitle_style();
  const { file, transfer, error: source_error, retry: retry_source } = use_file_source(title.id, source);
  const playback = use_session(title.id, source.kind === 'pc' ? null : file, start);
  const pc_id = source.kind === 'pc' ? source.item.id : null;
  const stream_url = source.kind === 'pc' ? source.item.stream_url : null;
  const pc_session = useMemo(() => pc_id === null ? null : {
    id: `pc:${pc_id}`,
    mode: 'direct' as const,
    protocol: 'file' as const,
    url: stream_url || pc_media_stream_url(pc_id),
    duration_seconds: null,
    video: null,
    audio_tracks: [],
    subtitle_tracks: [],
  }, [pc_id]);
  const session = pc_session ?? playback.session;
  const { engine, state } = use_engine(video, session);
  const video_key = session ? JSON.stringify([session.id, session.url]) : undefined;
  const pip = use_pip(video, video_key);
  const show_prefs = use_show_prefs(title.series?.id ?? title.id, engine);
  const load_start = pc_session ? start : playback.start;
  const restart = (tracks: typeof playback.tracks) => playback.restart(position.current, tracks);
  const { audio, subtitles, text_subtitle } = use_tracks(engine, state, { session, tracks: playback.tracks, restart });
  const [menu, set_menu] = useState<SettingsMenuPage | null>(null);
  const [bezel, set_bezel] = useState<{ paused: boolean; count: number } | null>(null);
  const [seek_ripple, set_seek_ripple] = useState<{ zone: 'left' | 'right'; delta: number; count: number } | null>(null);
  const [dragging, set_dragging] = useState(false);
  const [dismissed, set_dismissed] = useState(false);
  const [locked, set_locked] = useState(false);
  const [unlock_hint, set_unlock_hint] = useState(false);
  const [holding_speed, set_holding_speed] = useState(false);
  const [resize_mode, set_resize_mode] = useState<ResizeMode>('fit');
  const [orientation_locked, set_orientation_locked] = useState(false);
  const [always_on_top, set_always_on_top_state] = useState(false);
  const [loop, set_loop] = useState(false);
  const [stats_open, set_stats_open] = useState(false);
  const [shortcuts_open, set_shortcuts_open] = useState(false);
  const [editing_layout, set_editing_layout] = useState(false);
  const [editor_device, set_editor_device] = useState<DeviceKind | null>(null);
  const [draft_layout, set_draft_layout] = useState<PlayerLayout | null>(null);
  const [previewing_layout, set_previewing_layout] = useState(false);
  const [selected_target, set_selected_target] = useState<EditorTarget>({ kind: 'global' });
  const [drag_meta, set_drag_meta] = useState<{
    dragging_id: string | null;
    hover_zone: DockZone | TimelinePlacement | null;
    hover_group_id: string | null;
  }>({ dragging_id: null, hover_zone: null, hover_group_id: null });
  const [tv, set_tv] = useState(false);
  const [osd, set_osd] = useState<{ kind: 'brightness' | 'volume'; level: number } | null>(null);
  const [scrub, set_scrub] = useState<{ delta: number; target: number } | null>(null);
  const drag_base = useRef(0.5);
  const scrub_base = useRef(0);
  const scrub_target = useRef(0);
  const unlock_timer = useRef(0);
  const applied_audio = useRef<string | null>(null);
  const applied_sub = useRef<string | null>(null);
  const duration = session?.duration_seconds ?? state.duration;
  const max_volume = engine?.max_volume ?? 100;
  const info_hash = source.kind === 'local' ? source.file.info_hash : source.kind === 'torrent' ? source.result.info_hash : null;
  const seek = (seconds: number) => {
    const clamped = Math.min(Math.max(seconds, 0), duration ?? seconds);
    engine?.seek(clamped);
    if (party.state && party.can_control) party.send_intent('seek', clamped);
  };
  const { segments, skip, undo_skip, undo_auto_skip } = use_segments(title.id, session?.id ?? null, state.time, seek);
  const external_subtitles = use_external_subtitles(title.id, menu === 'subtitles');
  const has_file = file !== null || pc_session !== null;
  const error = source_error ?? playback.error ?? state.error;
  const touch = useMemo(() => is_touch_player(tv), [tv]);
  const detected_device = useMemo(() => resolve_device_kind({ touch, tv, android: IS_ANDROID_TAURI }), [touch, tv]);
  const active_device = editing_layout && editor_device ? editor_device : detected_device;
  const stored_device_layout = use_device_layout(active_device);
  const active_layout = editing_layout && draft_layout ? draft_layout : stored_device_layout.active;
  const active_edit_mode = editing_layout && !previewing_layout;
  const ending = !loop && should_show_ending({ dismissed, ended: state.ended, time: state.time, duration, segments, fallback_seconds: ENDING_SECONDS });
  const loading_hud = stage_locks_hud({
    has_file,
    session,
    state,
    touch,
    ending,
    error,
    source_kind: source.kind,
    start: playback.start,
  });
  const idle = use_idle(!locked && (state.paused || menu !== null || panel !== null || dragging || ending || loading_hud || shortcuts_open || editing_layout));
  const captioned = framed && !fullscreen.active;
  const maximize_button = useRef<HTMLButtonElement>(null);
  const captioned_ref = useRef(captioned);
  captioned_ref.current = captioned;
  const snap_hovered = useRef(false);
  const top_bar_hover = useMemo(() => idle.region('top-bar'), [idle.region]);
  const bottom_bar_hover = useMemo(() => idle.region('bottom-bar'), [idle.region]);
  const window_controls_hover = useMemo(() => idle.region('window-controls'), [idle.region]);

  const sync_snap_pointer = useCallback((pointer: SnapPointer) => {
    if (pointer === 'hover' || pointer === 'press') {
      snap_hovered.current = true;
      idle.enter_region('snap-button');
      return;
    }
    if (!snap_hovered.current) return;
    snap_hovered.current = false;
    idle.leave_region('snap-button');
    if (captioned_ref.current) idle.leave_stage();
  }, [idle.enter_region, idle.leave_region, idle.leave_stage]);

  const leave_stage = useCallback((event: PointerEvent<HTMLDivElement>) => {
    if (event.pointerType === 'touch') return;
    if (captioned && maximize_button.current) {
      const rect = maximize_button.current.getBoundingClientRect();
      if (pointer_enters_rect({ x: event.clientX, y: event.clientY }, rect)) return;
    }
    idle.leave_stage();
  }, [captioned, idle.leave_stage]);

  useEffect(() => {
    if (!locked) return;
    snap_hovered.current = false;
    idle.clear_regions();
  }, [locked, idle.clear_regions]);

  useEffect(() => {
    if (captioned) return;
    snap_hovered.current = false;
    idle.leave_region('window-controls');
    idle.leave_region('snap-button');
  }, [captioned, idle.leave_region]);
  const playing_ready = engine !== null && !state.waiting && !state.error;
  const next_id = next?.id ?? null;
  const preload = use_next_preload({
    next_id,
    time: state.time,
    duration,
    ready: playing_ready,
    paused: state.paused,
  });

  useEffect(() => {
    if (!next_id || !playing_ready) return;
    const controller = new AbortController();
    void read(`/api/titles/${encodeURIComponent(next_id)}`, controller.signal).catch(() => undefined);
    return () => controller.abort();
  }, [next_id, playing_ready]);

  const native_engine = engine?.kind === 'mpv' || engine?.kind === 'android';
  const stage_title = title.series ? `${title.series.title} · ${episode_code(title)}` : title.title;
  const stage_subtitle = title.series ? title.title : (title.year ? String(title.year) : undefined);
  const stage_artwork = title.artwork ?? title.backdrop ?? undefined;
  const controls_visible = !locked && idle.shown;

  useEffect(() => {
    if (!IS_ANDROID_TAURI) return;
    let active = true;
    void is_tv().then(value => { if (active) set_tv(value); });
    return () => { active = false; };
  }, []);

  useEffect(() => {
    if (!IS_ANDROID_TAURI) return;
    void native_player_set_controls_visible(controls_visible);
  }, [controls_visible]);

  const pause_action = useCallback(() => {
    engine?.pause();
    if (party.state && party.can_control) party.send_intent('pause', state.time);
  }, [engine, party, state.time]);

  const sleep_expire = useRef<() => void>(() => undefined);
  const trigger_sleep_expire = useCallback(() => {
    sleep_expire.current();
  }, []);
  const sleep_timer = use_sleep_timer(state.ended, trigger_sleep_expire);

  const advance_to_next = useCallback((target_id: string) => {
    engine?.pause();
    window.location.hash = `#/watch/${target_id}`;
  }, [engine]);

  const auto_next = use_auto_next({
    title_id: title.id,
    session_id: engine && session ? session.id : null,
    next_id,
    time: state.time,
    ended: state.ended,
    paused: state.paused,
    waiting: state.waiting,
    dragging,
    error: error !== null,
    loop,
    sleep_at_end: sleep_timer.mode === 'episode',
    party_follower: party.state !== null && !party.can_control,
    segments,
    on_advance: advance_to_next,
  });

  sleep_expire.current = () => {
    auto_next.suppress();
    pause_action();
  };

  const go_next = () => {
    if (!next || next.id === title.id) return;
    auto_next.suppress();
    window.location.hash = `#/watch/${next.id}`;
  };

  useEffect(() => {
    if (!loop || !state.ended || !engine) return;
    engine.seek(0);
    engine.play();
  }, [engine, loop, state.ended]);

  use_transparent_window(native_engine);

  useEffect(() => {
    engine?.set_subtitle_style?.(subtitle_style);
  }, [engine, subtitle_style]);

  useEffect(() => {
    engine?.set_resize_mode?.(resize_mode);
  }, [engine, resize_mode]);

  useEffect(() => () => {
    window.clearTimeout(unlock_timer.current);
    if (IS_ANDROID_TAURI) {
      void native_set_orientation_lock(false);
      void native_player_set_controls_visible(false);
    }
    if (IS_DESKTOP) void set_always_on_top(false);
  }, []);

  useEffect(() => register_back_handler(() => {
    if (editing_layout) {
      set_editing_layout(false);
      set_previewing_layout(false);
      set_draft_layout(null);
      return true;
    }
    if (shortcuts_open) {
      set_shortcuts_open(false);
      return true;
    }
    if (menu) {
      set_menu(null);
      return true;
    }
    if (panel) {
      on_panel(null);
      return true;
    }
    if (locked) {
      reveal_unlock_hint();
      return true;
    }
    window.location.hash = back_href(title);
    return true;
  }), [editing_layout, locked, menu, on_panel, panel, shortcuts_open, title]);

  const active_source_key = source_key(source);
  const stalled_source = on_stall !== null && !session ? JSON.stringify([title.id, active_source_key]) : null;
  use_stall_fallback(stalled_source, transfer, () => on_stall?.(), source_error);
  use_stage_load(engine, session, load_start, text_subtitle, {
    title: stage_title,
    subtitle_text: stage_subtitle,
    artwork_url: stage_artwork,
  });
  use_party_sync({
    party,
    engine,
    engine_state: state,
    session_ready: session !== null,
    title_id: title.id,
    info_hash,
    duration,
    user_speed: holding_speed ? HOLD_SPEED : show_prefs.speed,
  });
  use_progress_report(title.id, { time: state.time, duration, paused: state.paused, ready: playing_ready }, saved => {
    if (saved.entry.status !== (library.entries[title.id]?.status ?? null)) library.refresh();
  });
  useEffect(() => { if (playing_ready) position.current = state.time; }, [position, playing_ready, state.time]);

  useEffect(() => {
    if (!engine || !session || !show_prefs.audio_lang || applied_audio.current === session.id) return;
    const lang = show_prefs.audio_lang.toLowerCase();
    const native_match = native_engine ? state.audio_tracks.find(track => track.language?.toLowerCase() === lang)?.id : undefined;
    const web_match = !native_engine ? session.audio_tracks.find(track => track.language?.toLowerCase() === lang)?.index : undefined;
    const match = native_match ?? web_match;
    if (match === undefined) return;
    applied_audio.current = session.id;
    if (match !== audio.selected) audio.select(match);
  }, [audio, native_engine, session, show_prefs.audio_lang, state.audio_tracks]);

  useEffect(() => {
    if (!engine || !session || !show_prefs.subtitle_lang || applied_sub.current === session.id) return;
    const lang = show_prefs.subtitle_lang.toLowerCase();
    const native_match = native_engine ? state.subtitle_tracks.find(track => track.language?.toLowerCase() === lang)?.id : undefined;
    const web_match = !native_engine ? session.subtitle_tracks.find(track => track.language?.toLowerCase() === lang)?.index : undefined;
    const match = native_match ?? web_match;
    if (match === undefined) return;
    applied_sub.current = session.id;
    if (match !== subtitles.selected) subtitles.select(match);
  }, [native_engine, session, show_prefs.subtitle_lang, state.subtitle_tracks, subtitles]);

  const play_action = () => {
    engine?.play();
    if (party.state && party.can_control) party.send_intent('play', state.time);
  };
  const toggle_play = () => { if (state.paused) play_action(); else pause_action(); };
  const audio_menu = {
    ...audio,
    select: (id: number | null) => {
      if (session) applied_audio.current = session.id;
      audio.select(id);
      const chosen = state.audio_tracks.find(track => track.id === id)?.language
        ?? session?.audio_tracks.find(track => track.index === id)?.language
        ?? null;
      if (chosen) show_prefs.remember_audio_lang(chosen);
    },
  };
  const subtitle_menu = {
    ...subtitles,
    select: (id: number | null) => {
      if (session) applied_sub.current = session.id;
      external_subtitles.set_selected_id(null);
      subtitles.select(id);
      const chosen = id === null ? null : (
        state.subtitle_tracks.find(track => track.id === id)?.language
        ?? session?.subtitle_tracks.find(track => track.index === id)?.language
        ?? null
      );
      show_prefs.remember_subtitle_lang(chosen);
    },
  };
  const external_menu = {
    items: external_subtitles.items,
    loading: external_subtitles.loading,
    selected_id: external_subtitles.selected_id,
    select: (sub: { id: string; lang: string; label: string; url: string }) => {
      if (session) applied_sub.current = session.id;
      external_subtitles.set_selected_id(sub.id);
      engine?.load_external_subtitle({ label: sub.label, lang: sub.lang, url: external_subtitle_vtt_url(sub.url) });
      show_prefs.remember_subtitle_lang(sub.lang);
    },
  };
  const toggle_play_with_bezel = () => {
    set_bezel(current => ({ paused: !state.paused, count: (current?.count ?? 0) + 1 }));
    toggle_play();
  };
  const subtitles_active = subtitle_menu.selected !== null || external_menu.selected_id !== null;
  const toggle_subtitles = () => subtitle_menu.select(subtitles_active ? null : subtitles.options[0]?.id ?? null);

  const toggle_orientation_lock = () => {
    set_orientation_locked(current => {
      const next_locked = !current;
      void native_set_orientation_lock(next_locked);
      return next_locked;
    });
  };

  const toggle_always_on_top = () => {
    const next_value = !always_on_top;
    set_always_on_top_state(next_value);
    void set_always_on_top(next_value);
  };

  const reveal_unlock_hint = () => {
    set_unlock_hint(true);
    window.clearTimeout(unlock_timer.current);
    unlock_timer.current = window.setTimeout(() => set_unlock_hint(false), 2600);
  };

  const clicks = use_surface_clicks({
    locked,
    vertical_gestures: IS_ANDROID_TAURI && !tv,
    horizontal_scrub: true,
    on_locked_tap: reveal_unlock_hint,
    on_click: toggle_play_with_bezel,
    on_double_click: fullscreen.toggle,
    on_tap_toggle_controls: () => { if (idle.shown) idle.sleep(); else idle.wake(); },
    on_double_tap_seek: (delta, zone, total) => {
      void native_haptic('light');
      seek(state.time + delta);
      set_seek_ripple(current => ({ zone, delta: total, count: (current?.count ?? 0) + 1 }));
    },
    on_hold_speed_start: () => {
      if (state.paused) return;
      void native_haptic('medium');
      set_holding_speed(true);
      engine?.set_speed(HOLD_SPEED);
    },
    on_hold_speed_end: () => {
      set_holding_speed(false);
      engine?.set_speed(show_prefs.speed);
    },
    on_horizontal_drag_start: () => {
      scrub_base.current = state.time;
      scrub_target.current = state.time;
      set_scrub({ delta: 0, target: state.time });
    },
    on_horizontal_drag_delta: delta => {
      const target = Math.min(Math.max(scrub_base.current + delta, 0), duration ?? scrub_base.current + delta);
      scrub_target.current = target;
      set_scrub({ delta: Math.round(target - scrub_base.current), target });
    },
    on_horizontal_drag_end: commit => {
      const target = scrub_target.current;
      set_scrub(null);
      if (commit && Math.abs(target - scrub_base.current) >= 1) {
        void native_haptic('light');
        seek(target);
      }
    },
    on_vertical_drag_start: side => {
      const loader = side === 'left' ? native_get_brightness() : native_get_volume();
      void loader.then(level => {
        drag_base.current = level;
        set_osd({ kind: side === 'left' ? 'brightness' : 'volume', level });
      });
    },
    on_vertical_drag_delta: (side, delta) => {
      const level = Math.min(Math.max(drag_base.current + delta, 0), 1);
      if (side === 'left') {
        void native_set_brightness(level);
        set_osd({ kind: 'brightness', level });
      } else {
        void native_set_volume(level);
        set_osd({ kind: 'volume', level });
      }
    },
    on_vertical_drag_end: () => set_osd(null),
    on_pinch_resize: mode => {
      void native_haptic('light');
      set_resize_mode(mode);
    },
  });

  use_media_session({
    title,
    playing: session !== null && !state.paused && !state.ended,
    ended: state.ended,
    time: state.time,
    duration,
    speed: state.speed,
    has_next: next !== null,
    on_play: play_action,
    on_pause: pause_action,
    on_seek: seek,
    on_next: go_next,
  });

  function set_volume(level: number) {
    if (level <= 0) return engine?.set_muted(true);
    engine?.set_volume(Math.min(level, max_volume));
  }

  function adjust_volume(step: number) {
    set_volume((state.muted ? 0 : state.volume) + step);
  }

  const open_editor = useCallback(() => {
    set_menu(null);
    on_panel(null);
    set_shortcuts_open(false);
    if (editing_layout) {
      set_previewing_layout(false);
      return;
    }
    set_editor_device(detected_device);
    set_draft_layout(null);
    set_previewing_layout(false);
    set_selected_target({ kind: 'global' });
    set_editing_layout(true);
  }, [detected_device, editing_layout, on_panel]);

  const stop_playback = useCallback(() => {
    pause_action();
    seek(0);
  }, [pause_action, seek]);

  use_shortcuts({
    toggle_play: toggle_play_with_bezel,
    seek_by: seconds => seek(state.time + seconds),
    seek_to: fraction => { if (duration) seek(duration * fraction); },
    volume_by: adjust_volume,
    toggle_mute: () => engine?.set_muted(!state.muted),
    toggle_fullscreen: fullscreen.toggle,
    toggle_pip: pip.supported ? pip.toggle : undefined,
    step_speed: direction => show_prefs.set_speed(next_speed_step(show_prefs.speed, direction)),
    nudge_subtitle: delta => show_prefs.set_subtitle_offset(show_prefs.subtitle_offset + delta),
    toggle_stats: () => set_stats_open(open => !open),
    toggle_shortcuts: () => { set_menu(null); set_shortcuts_open(open => !open); },
    toggle_editor: () => {
      if (locked) return;
      if (editing_layout) {
        set_editing_layout(false);
        set_previewing_layout(false);
        set_draft_layout(null);
      } else {
        open_editor();
      }
    },
    open_menu: name => { if (!locked && !shortcuts_open && !editing_layout) open_menu(menu === name ? null : name); },
    toggle_subtitles,
    next: next ? go_next : null,
    escape: () => {
      if (editing_layout) {
        set_editing_layout(false);
        set_previewing_layout(false);
        set_draft_layout(null);
      } else if (shortcuts_open) set_shortcuts_open(false);
      else if (menu) set_menu(null);
      else if (panel) on_panel(null);
      else if (fullscreen.active) fullscreen.toggle();
      else window.location.hash = back_href(title);
    },
    activity: idle.wake,
  }, { disabled: editing_layout });

  const stage_vars = useMemo(() => subtitle_css_vars(subtitle_style) as CSSProperties, [subtitle_style]);

  const open_menu = useCallback((next_menu: SettingsMenuPage | null) => {
    if (next_menu) on_panel(null);
    set_menu(next_menu);
  }, [on_panel]);

  const open_panel = useCallback((next_panel: Panel | null) => {
    if (next_panel) set_menu(null);
    on_panel(next_panel);
  }, [on_panel]);

  useEffect(() => {
    set_menu(null);
    set_dismissed(false);
    set_loop(false);
    applied_audio.current = null;
    applied_sub.current = null;
  }, [title.id, active_source_key]);

  useEffect(() => {
    if (panel) set_menu(null);
  }, [panel]);

  const loading = stage_loading_layout({
    has_file,
    session,
    state,
    touch,
    hud_shown: idle.shown && !locked,
    ending,
    error,
    source_kind: source.kind,
    start: playback.start,
  });
  const retry = source.kind === 'pc' ? undefined : source_error ? retry_source : () => restart({});
  const switched_note = switched_from && `Switched to ${source_label(source)} · ${source_label(switched_from)} stalled`;

  const handle_stage_context_menu = (event: MouseEvent<HTMLDivElement>) => {
    const pointer_type = 'pointerType' in event.nativeEvent && typeof event.nativeEvent.pointerType === 'string'
      ? event.nativeEvent.pointerType
      : undefined;
    const action = resolve_stage_context_menu_action({
      default_prevented: event.defaultPrevented,
      target: event.target,
      pointer_type,
      locked,
      editing: active_edit_mode,
      menu,
    });
    if (action === 'allow_default') return;
    event.preventDefault();
    if (action === 'close_advanced') {
      set_menu(null);
      return;
    }
    if (action === 'open_advanced') {
      idle.wake();
      open_menu('advanced');
    }
  };

  return <div ref={stage_ref} className="stage" style={stage_vars} data-idle={(!idle.shown || locked) || undefined} data-desktop={desktop || undefined}
    data-editing={active_edit_mode || undefined}
    onPointerMove={idle.move} onPointerLeave={leave_stage}
    onContextMenu={handle_stage_context_menu}
    onWheel={event => {
      if (editing_layout) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('.settings-menu, .stats-overlay, .panel-drawer, .shortcuts-backdrop, .sheet, .le-layer, [role="dialog"]')) return;
      adjust_volume(event.deltaY < 0 ? 5 : -5);
    }}>
    {!desktop && !IS_ANDROID_TAURI && <video key={video_key} ref={video} className="stage-video" data-resize={resize_mode} playsInline aria-label={`${title.title} video`} />}
    <div className="stage-surface" {...(active_edit_mode ? {} : clicks)} onPointerDown={event => {
      if (active_edit_mode) {
        set_selected_target({ kind: 'global' });
        return;
      }
      if (event.button === 0) set_menu(null);
      clicks.onPointerDown(event);
    }} />
    {loading.show_status_card && <StageStatus message={loading.message} error={error} transfer={transfer}
      switched={switched_note}
      starting={loading.message !== null}
      on_sources={() => open_panel('sources')}
      on_retry={retry} />}
    {bezel && <Bezel key={bezel.count} paused={bezel.paused} />}
    {holding_speed && <div className="speed-hold-pill" role="status" aria-live="polite">
      <FastForward aria-hidden="true" />
      <span>2x</span>
    </div>}
    {scrub && <div className="gesture-osd scrub-osd" role="status" aria-live="polite">
      <span>{scrub.delta >= 0 ? `+${clock(scrub.delta)}` : `-${clock(Math.abs(scrub.delta))}`}</span>
      <span className="scrub-osd-arrow" aria-hidden="true">→</span>
      <span>{clock(scrub.target)}</span>
    </div>}
    {osd && <div className="gesture-osd" role="status" aria-live="polite">
      {osd.kind === 'brightness' ? <Sun aria-hidden="true" /> : <Volume2 aria-hidden="true" />}
      <div className="gesture-osd-track"><span style={{ width: `${Math.round(osd.level * 100)}%` }} /></div>
      <span>{Math.round(osd.level * 100)}%</span>
    </div>}
    {seek_ripple && <div key={seek_ripple.count} className="seek-ripple" data-zone={seek_ripple.zone} aria-hidden="true">
      {seek_ripple.zone === 'left' ? <RotateCcw /> : <RotateCw />}
      <span>{seek_ripple.delta > 0 ? `+${seek_ripple.delta}s` : `${seek_ripple.delta}s`}</span>
    </div>}
    {locked && unlock_hint && <button type="button" className="unlock-pill" onPointerDown={event => event.stopPropagation()}
      onClick={() => { void native_haptic('medium'); set_locked(false); set_unlock_hint(false); }}>
      <LockOpen aria-hidden="true" />
      <span>Tap to unlock</span>
    </button>}
    {stats_open && <StatsOverlay engine_kind={engine?.kind} state={state} session={session} transfer={transfer} on_close={() => set_stats_open(false)} />}
    {party.state && <PartyHud state={party.state} on_open={() => open_panel(panel === 'party' ? null : 'party')} />}
    {!locked && <div className="player-overlay" data-shown={(idle.shown || editing_layout) || undefined}
      onPointerDown={idle.wake}
      onPointerMove={event => { if (event.pointerType === 'touch') idle.wake(); }}
      onFocus={event => { if (event.target.matches(':focus-visible')) idle.enter_region('keyboard'); }}
      onBlur={() => idle.leave_region('keyboard')}>
      <CustomOverlay
        layout={active_layout}
        title={title}
        state={state}
        max_volume={max_volume}
        duration={duration}
        segments={segments}
        subtitles_active={subtitles_active}
        sleep_badge={sleep_timer.badge}
        speed={show_prefs.speed}
        has_episodes={has_episodes}
        has_next={next !== null}
        menu={menu}
        panel={panel}
        party_active={party.state !== null}
        fullscreen={fullscreen}
        pip={pip}
        always_on_top={always_on_top}
        captioned={captioned}
        editing={editing_layout}
        previewing={previewing_layout}
        selected={selected_target}
        dragging_id={drag_meta.dragging_id}
        hover_zone={drag_meta.hover_zone}
        hover_group_id={drag_meta.hover_group_id}
        top_bar_hover={top_bar_hover}
        bottom_bar_hover={bottom_bar_hover}
        on_menu={open_menu}
        on_panel={open_panel}
        on_toggle_play={toggle_play}
        on_seek={seek}
        on_seek_by={seconds => seek(state.time + seconds)}
        on_stop={stop_playback}
        on_next={go_next}
        on_drag={set_dragging}
        on_volume={set_volume}
        on_mute={muted => engine?.set_muted(muted)}
        on_lock_screen={() => { void native_haptic('medium'); set_menu(null); set_locked(true); reveal_unlock_hint(); }}
        on_toggle_always_on_top={IS_DESKTOP ? toggle_always_on_top : undefined}
        on_open_editor={open_editor}
        on_select_target={set_selected_target}
        on_drag_start={(event, payload) => drag_trigger_ref.current?.(event, payload)}
      >
        {loading.inline_buffering && loading.message && !active_edit_mode && <div className="stage-buffering-pill" role="status">
          <span className="stage-buffering-text">{buffering_pill_text({ message: loading.message, transfer, switched: switched_note })}</span>
        </div>}
      </CustomOverlay>
      {captioned && <WindowControls
        active={idle.shown}
        maximize_ref={maximize_button}
        on_pointer_enter={window_controls_hover.onPointerEnter}
        on_pointer_leave={window_controls_hover.onPointerLeave}
        on_snap_pointer={sync_snap_pointer}
      />}
    </div>}
    {editing_layout && !locked && (
      <LayoutEditor
        device={active_device}
        initial_layout={stored_device_layout.active}
        touch={touch}
        stage_ref={stage_ref}
        on_change_device={next_device => {
          set_editor_device(next_device);
          set_selected_target({ kind: 'global' });
        }}
        on_live_layout={set_draft_layout}
        on_preview_change={set_previewing_layout}
        on_done={(committed, extra_commits) => {
          if (extra_commits) {
            for (const [dev, dev_layout] of Object.entries(extra_commits)) {
              if (dev !== active_device && dev_layout) {
                set_active_layout(dev as typeof active_device, dev_layout);
              }
            }
          }
          set_active_layout(active_device, committed);
          set_editing_layout(false);
          set_previewing_layout(false);
          set_draft_layout(null);
        }}
        on_cancel={() => {
          set_editing_layout(false);
          set_previewing_layout(false);
          set_draft_layout(null);
        }}
        selected={selected_target}
        on_select={set_selected_target}
        on_drag_meta={set_drag_meta}
        drag_trigger_ref={drag_trigger_ref}
      />
    )}
    {menu && !locked && <SettingsMenu
      page={menu}
      audio={audio_menu}
      audio_devices={state.audio_devices}
      audio_device={state.audio_device}
      subtitles={subtitle_menu}
      external_subtitles={external_menu}
      speed={show_prefs.speed}
      subtitle_timing={{ offset: show_prefs.subtitle_offset, earlier: show_prefs.nudge_earlier, later: show_prefs.nudge_later, reset: show_prefs.reset_subtitle_offset }}
      subtitle_style={subtitle_style}
      resize_mode={resize_mode}
      sleep_mode={sleep_timer.mode}
      stats_open={stats_open}
      source_label={source_label(source)}
      playback_mode={session?.mode}
      touch={touch}
      on_speed={show_prefs.set_speed}
      on_audio_device={name => engine?.select_audio_device?.(name)}
      on_subtitle_style={update_subtitle_style}
      on_resize={set_resize_mode}
      orientation_locked={orientation_locked}
      on_toggle_orientation={IS_ANDROID_TAURI && !tv ? toggle_orientation_lock : undefined}
      loop={loop}
      on_toggle_loop={() => {
        if (sleep_timer.mode === 'episode') sleep_timer.set_mode('off');
        set_loop(current => !current);
      }}
      pip={pip}
      always_on_top={always_on_top}
      on_toggle_pin={IS_DESKTOP ? toggle_always_on_top : undefined}
      on_retry={retry}
      on_undo_skip={undo_skip ? () => { undo_auto_skip(); set_menu(null); } : undefined}
      on_sleep_mode={mode => {
        if (mode === 'episode') set_loop(false);
        sleep_timer.set_mode(mode);
      }}
      on_toggle_stats={() => set_stats_open(open => !open)}
      on_open_shortcuts={() => { set_menu(null); set_shortcuts_open(true); }}
      on_page={open_menu}
      on_sources={() => open_panel(panel === 'sources' ? null : 'sources')}
    />}
    {skip && !ending && !locked && <button type="button" className="skip-pill" onClick={() => seek(skip.end_secs)} onPointerDown={event => event.stopPropagation()}>
      <FastForward aria-hidden="true" />
      <span>{skip_segment_label(skip.kind === 'recap' ? 'recap' : 'intro')}</span>
    </button>}
    {ending && !auto_next.pending && !locked && <EndingCard title={title} next={next} ended={state.ended} preload={preload} library={library} on_next={go_next} on_dismiss={() => set_dismissed(true)} />}
    {shortcuts_open && <ShortcutsModal pip_supported={pip.supported} on_close={() => set_shortcuts_open(false)} />}
  </div>;
}
