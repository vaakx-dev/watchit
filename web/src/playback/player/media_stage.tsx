import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent, type PointerEvent, type RefObject } from 'react';
import { FastForward, LockOpen, RotateCcw, RotateCw, Sun, Volume2 } from 'lucide-react';
import { read } from '../../catalog/client';
import { episode_code } from '../../catalog/episodes';
import type { EpisodeEntry, Title } from '../../catalog/types';
import type { Library } from '../../library/use_library';
import { register_back_handler } from '../../navigation/back_handler';
import { native_player_set_controls_visible, type ResizeMode } from '../../platform/android_player';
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
import { Bezel } from './bezel';
import { clock } from './clock';
import { ENDING_SECONDS, EndingCard } from './ending_card';
import { CustomOverlay } from './layout/custom_overlay';
import { LayoutEditor } from './layout/layout_editor';
import './layout/layout_editor.css';
import { SettingsMenu, type SettingsMenuPage } from './settings_menu';
import { ShortcutsModal } from './shortcuts_modal';
import { use_sleep_timer } from './sleep_timer';
import { resolve_stage_context_menu_action } from './stage_context_menu';
import { buffering_pill_text, stage_loading_layout, stage_locks_hud } from './stage_message';
import { StageStatus } from './stage_status';
import { StatsOverlay } from './stats_overlay';
import { subtitle_css_vars, use_subtitle_style } from './subtitle_style';
import { back_href } from './top_bar';
import { pointer_enters_rect, use_idle } from './use_idle';
import { use_layout_editor_session } from './use_layout_editor_session';
import { use_media_session } from './use_media_session';
import { use_pip } from './use_pip';
import { next_speed_step, use_shortcuts } from './use_shortcuts';
import { use_show_prefs } from './use_show_prefs';
import { use_stage_chrome, use_transparent_window } from './use_stage_chrome';
import { HOLD_SPEED, use_stage_gestures } from './use_stage_gestures';
import { use_stage_load } from './use_stage_load';
import { use_track_menus } from './use_track_menus';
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

export function MediaStage({ title, source, start, position, next, library, panel, party, has_episodes, fullscreen, switched_from, on_stall, on_panel }: Props) {
  const video = useRef<HTMLVideoElement>(null);
  const stage_ref = useRef<HTMLDivElement>(null);
  const maximize_button = useRef<HTMLButtonElement>(null);

  const { style: subtitle_style, update: update_subtitle_style } = use_subtitle_style();
  const { file, transfer, error: source_error, error_transient: source_error_transient, retry: retry_source } = use_file_source(title.id, source);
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
  }, [pc_id, stream_url]);
  const session = pc_session ?? playback.session;

  const { engine, state } = use_engine(video, session);
  const video_key = session ? JSON.stringify([session.id, session.url]) : undefined;
  const pip = use_pip(video, video_key);
  const show_prefs = use_show_prefs(title.series?.id ?? title.id, engine);
  const load_start = pc_session ? start : playback.start;
  const restart = (tracks: typeof playback.tracks) => playback.restart(position.current, tracks);
  const { audio, subtitles, text_subtitle } = use_tracks(engine, state, { session, tracks: playback.tracks, restart });

  const chrome = use_stage_chrome();
  const editor = use_layout_editor_session(chrome.touch, chrome.tv);

  const [menu, set_menu] = useState<SettingsMenuPage | null>(null);
  const [dragging, set_dragging] = useState(false);
  const [dismissed, set_dismissed] = useState(false);
  const [resize_mode, set_resize_mode] = useState<ResizeMode>('fit');
  const [loop, set_loop] = useState(false);
  const [stats_open, set_stats_open] = useState(false);
  const [shortcuts_open, set_shortcuts_open] = useState(false);

  const duration = session?.duration_seconds ?? state.duration;
  const max_volume = engine?.max_volume ?? 100;
  const info_hash = source.kind === 'local' ? source.file.info_hash : source.kind === 'torrent' ? source.result.info_hash : null;
  const active_source_key = source_key(source);
  const native_engine = engine?.kind === 'mpv' || engine?.kind === 'android';
  const has_file = file !== null || pc_session !== null;
  const error = source_error ?? playback.error ?? state.error;
  const playing_ready = engine !== null && !state.waiting && !state.error;
  const next_id = next?.id ?? null;

  const seek = useCallback((seconds: number) => {
    const clamped = Math.min(Math.max(seconds, 0), duration ?? seconds);
    engine?.seek(clamped);
    if (party.state && party.can_control) party.send_intent('seek', clamped);
  }, [duration, engine, party]);

  const pause_action = useCallback(() => {
    engine?.pause();
    if (party.state && party.can_control) party.send_intent('pause', state.time);
  }, [engine, party, state.time]);

  const play_action = () => {
    engine?.play();
    if (party.state && party.can_control) party.send_intent('play', state.time);
  };

  const toggle_play = () => {
    if (state.paused) play_action();
    else pause_action();
  };

  const stop_playback = useCallback(() => {
    pause_action();
    seek(0);
  }, [pause_action, seek]);

  const party_follower = party.state !== null && !party.can_control;
  const { segments, skip, undo_skip, undo_auto_skip } = use_segments(title.id, session?.id ?? null, state.time, seek, {
    auto_skip_disabled: party_follower || dragging,
  });
  const ending = !loop && should_show_ending({ dismissed, ended: state.ended, time: state.time, duration, segments, fallback_seconds: ENDING_SECONDS });
  const loading_hud = stage_locks_hud({
    has_file,
    session,
    state,
    touch: chrome.touch,
    ending,
    error,
    source_kind: source.kind,
    start: playback.start,
  });
  const idle = use_idle(!chrome.locked && (state.paused || menu !== null || panel !== null || dragging || ending || loading_hud || shortcuts_open || editor.editing));

  const captioned = framed && !fullscreen.active;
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
    if (!chrome.locked) return;
    snap_hovered.current = false;
    idle.clear_regions();
  }, [chrome.locked, idle.clear_regions]);

  useEffect(() => {
    if (captioned) return;
    snap_hovered.current = false;
    idle.leave_region('window-controls');
    idle.leave_region('snap-button');
  }, [captioned, idle.leave_region]);

  const controls_visible = !chrome.locked && idle.shown;
  useEffect(() => {
    if (!IS_ANDROID_TAURI) return;
    void native_player_set_controls_visible(controls_visible);
  }, [controls_visible]);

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

  const sleep_expire = useRef<() => void>(() => undefined);
  const trigger_sleep_expire = useCallback(() => { sleep_expire.current(); }, []);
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

  useEffect(() => register_back_handler(() => {
    if (editor.editing) {
      editor.close();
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
    if (chrome.locked) {
      chrome.reveal_unlock_hint();
      return true;
    }
    window.location.hash = back_href(title);
    return true;
  }), [chrome.locked, chrome.reveal_unlock_hint, editor.close, editor.editing, menu, on_panel, panel, shortcuts_open, title]);

  const stalled_source = on_stall !== null && !session ? JSON.stringify([title.id, active_source_key]) : null;
  use_stall_fallback(stalled_source, transfer, () => on_stall?.(), source_error, source_error_transient);

  const stage_title = title.series ? `${title.series.title} · ${episode_code(title)}` : title.title;
  const stage_subtitle = title.series ? title.title : (title.year ? String(title.year) : undefined);
  const stage_artwork = title.artwork ?? title.backdrop ?? undefined;

  use_stage_load(engine, session, load_start, text_subtitle, {
    title: stage_title,
    subtitle_text: stage_subtitle,
    artwork_url: stage_artwork,
  });

  const gestures = use_stage_gestures({
    locked: chrome.locked,
    tv: chrome.tv,
    paused: state.paused,
    time: state.time,
    duration,
    preferred_speed: show_prefs.speed,
    engine,
    on_locked_tap: chrome.reveal_unlock_hint,
    on_toggle_play: toggle_play,
    on_toggle_fullscreen: fullscreen.toggle,
    on_toggle_controls: () => { if (idle.shown) idle.sleep(); else idle.wake(); },
    on_seek: seek,
    on_resize: set_resize_mode,
  });

  use_party_sync({
    party,
    engine,
    engine_state: state,
    session_ready: session !== null,
    title_id: title.id,
    info_hash,
    duration,
    user_speed: gestures.holding_speed ? HOLD_SPEED : show_prefs.speed,
  });

  use_progress_report(title.id, { time: state.time, duration, paused: state.paused, ready: playing_ready }, saved => {
    if (saved.entry.status !== (library.entries[title.id]?.status ?? null)) library.refresh();
  });

  useEffect(() => { if (playing_ready) position.current = state.time; }, [position, playing_ready, state.time]);

  const track_menus = use_track_menus({
    title_id: title.id,
    reset_key: `${title.id}\0${active_source_key}`,
    subtitles_menu_open: menu === 'subtitles',
    engine,
    native_engine,
    session,
    state,
    audio,
    subtitles,
    prefs: show_prefs,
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

  const open_menu = useCallback((next_menu: SettingsMenuPage | null) => {
    if (next_menu) on_panel(null);
    set_menu(next_menu);
  }, [on_panel]);

  const open_panel = useCallback((next_panel: Panel | null) => {
    if (next_panel) set_menu(null);
    on_panel(next_panel);
  }, [on_panel]);

  const open_editor = useCallback(() => {
    set_menu(null);
    on_panel(null);
    set_shortcuts_open(false);
    editor.open();
  }, [editor.open, on_panel]);

  use_shortcuts({
    toggle_play: gestures.toggle_play_with_bezel,
    seek_by: seconds => seek(state.time + seconds),
    seek_to: fraction => { if (duration) seek(duration * fraction); },
    volume_by: adjust_volume,
    toggle_mute: () => engine?.set_muted(!state.muted),
    toggle_fullscreen: fullscreen.toggle,
    toggle_pip: pip.supported ? pip.toggle : undefined,
    step_speed: direction => show_prefs.set_speed(next_speed_step(show_prefs.speed, direction)),
    nudge_subtitle: show_prefs.nudge_subtitle_offset,
    toggle_stats: () => set_stats_open(open => !open),
    toggle_shortcuts: () => { set_menu(null); set_shortcuts_open(open => !open); },
    toggle_editor: () => {
      if (chrome.locked) return;
      if (editor.editing) editor.close();
      else open_editor();
    },
    open_menu: name => { if (!chrome.locked && !shortcuts_open && !editor.editing) open_menu(menu === name ? null : name); },
    toggle_subtitles: track_menus.toggle_subtitles,
    next: next ? go_next : null,
    escape: () => {
      if (chrome.locked) chrome.reveal_unlock_hint();
      else if (editor.editing) editor.close();
      else if (shortcuts_open) set_shortcuts_open(false);
      else if (menu) set_menu(null);
      else if (panel) on_panel(null);
      else if (fullscreen.active) fullscreen.toggle();
      else window.location.hash = back_href(title);
    },
    activity: idle.wake,
  }, { disabled: editor.editing || chrome.locked });

  const stage_vars = useMemo(() => subtitle_css_vars(subtitle_style) as CSSProperties, [subtitle_style]);

  useEffect(() => {
    set_menu(null);
    set_dismissed(false);
    set_loop(false);
  }, [title.id, active_source_key]);

  useEffect(() => {
    if (panel) set_menu(null);
  }, [panel]);

  const loading = stage_loading_layout({
    has_file,
    session,
    state,
    touch: chrome.touch,
    hud_shown: idle.shown && !chrome.locked,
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
      locked: chrome.locked,
      editing: editor.active_edit_mode,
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

  return <div ref={stage_ref} className="stage" style={stage_vars} data-idle={(!idle.shown || chrome.locked) || undefined} data-desktop={desktop || undefined}
    data-editing={editor.active_edit_mode || undefined}
    onPointerMove={idle.move} onPointerLeave={leave_stage}
    onContextMenu={handle_stage_context_menu}
    onWheel={event => {
      if (editor.editing || chrome.locked) return;
      const target = event.target as HTMLElement | null;
      if (target?.closest('.settings-menu, .stats-overlay, .panel-drawer, .shortcuts-backdrop, .sheet, .le-layer, [role="dialog"]')) return;
      adjust_volume(event.deltaY < 0 ? 5 : -5);
    }}>
    {!desktop && !IS_ANDROID_TAURI && <video key={video_key} ref={video} className="stage-video" data-resize={resize_mode} playsInline aria-label={`${title.title} video`} />}
    <div className="stage-surface" {...(editor.active_edit_mode ? {} : gestures.clicks)} onPointerDown={event => {
      if (editor.active_edit_mode) {
        editor.set_selected_target({ kind: 'global' });
        return;
      }
      if (event.button === 0) set_menu(null);
      gestures.clicks.onPointerDown(event);
    }} />
    {loading.show_status_card && <StageStatus message={loading.message} error={error} transfer={transfer}
      switched={switched_note}
      starting={loading.message !== null}
      on_sources={() => open_panel('sources')}
      on_retry={retry} />}
    {gestures.bezel && <Bezel key={gestures.bezel.count} paused={gestures.bezel.paused} />}
    {gestures.holding_speed && <div className="speed-hold-pill" role="status" aria-live="polite">
      <FastForward aria-hidden="true" />
      <span>2x</span>
    </div>}
    {gestures.scrub && <div className="gesture-osd scrub-osd" role="status" aria-live="polite">
      <span>{gestures.scrub.delta >= 0 ? `+${clock(gestures.scrub.delta)}` : `-${clock(Math.abs(gestures.scrub.delta))}`}</span>
      <span className="scrub-osd-arrow" aria-hidden="true">→</span>
      <span>{clock(gestures.scrub.target)}</span>
    </div>}
    {gestures.osd && <div className="gesture-osd" role="status" aria-live="polite">
      {gestures.osd.kind === 'brightness' ? <Sun aria-hidden="true" /> : <Volume2 aria-hidden="true" />}
      <div className="gesture-osd-track"><span style={{ width: `${Math.round(gestures.osd.level * 100)}%` }} /></div>
      <span>{Math.round(gestures.osd.level * 100)}%</span>
    </div>}
    {gestures.seek_ripple && <div key={gestures.seek_ripple.count} className="seek-ripple" data-zone={gestures.seek_ripple.zone} aria-hidden="true">
      {gestures.seek_ripple.zone === 'left' ? <RotateCcw /> : <RotateCw />}
      <span>{gestures.seek_ripple.delta > 0 ? `+${gestures.seek_ripple.delta}s` : `${gestures.seek_ripple.delta}s`}</span>
    </div>}
    {chrome.locked && chrome.unlock_hint && <button type="button" className="unlock-pill" onPointerDown={event => event.stopPropagation()}
      onClick={chrome.unlock_screen}>
      <LockOpen aria-hidden="true" />
      <span>Tap to unlock</span>
    </button>}
    {stats_open && <StatsOverlay engine_kind={engine?.kind} state={state} session={session} transfer={transfer} on_close={() => set_stats_open(false)} />}
    {party.state && <PartyHud state={party.state} on_open={() => open_panel(panel === 'party' ? null : 'party')} />}
    {!chrome.locked && <div className="player-overlay" data-shown={(idle.shown || editor.editing) || undefined}
      onPointerDown={idle.wake}
      onPointerMove={event => { if (event.pointerType === 'touch') idle.wake(); }}
      onFocus={event => { if (event.target.matches(':focus-visible')) idle.enter_region('keyboard'); }}
      onBlur={() => idle.leave_region('keyboard')}>
      <CustomOverlay
        layout={editor.active_layout}
        title={title}
        state={state}
        max_volume={max_volume}
        duration={duration}
        segments={segments}
        subtitles_active={track_menus.subtitles_active}
        sleep_badge={sleep_timer.badge}
        speed={show_prefs.speed}
        has_episodes={has_episodes}
        has_next={next !== null}
        menu={menu}
        panel={panel}
        party_active={party.state !== null}
        fullscreen={fullscreen}
        pip={pip}
        always_on_top={chrome.always_on_top}
        captioned={captioned}
        editing={editor.editing}
        previewing={editor.previewing}
        selected={editor.selected_target}
        dragging_id={editor.drag_meta.dragging_id}
        hover_zone={editor.drag_meta.hover_zone}
        hover_group_id={editor.drag_meta.hover_group_id}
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
        on_lock_screen={() => { set_menu(null); chrome.lock_screen(); }}
        on_toggle_always_on_top={IS_DESKTOP ? chrome.toggle_always_on_top : undefined}
        on_open_editor={open_editor}
        on_select_target={editor.set_selected_target}
        on_drag_start={(event, payload) => editor.drag_trigger_ref.current?.(event, payload)}
      >
        {loading.inline_buffering && loading.message && !editor.active_edit_mode && <div className="stage-buffering-pill" role="status">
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
    {editor.editing && !chrome.locked && (
      <LayoutEditor
        device={editor.active_device}
        initial_layout={editor.stored_layout}
        touch={chrome.touch}
        stage_ref={stage_ref}
        on_change_device={editor.change_device}
        on_live_layout={editor.set_draft_layout}
        on_preview_change={editor.set_previewing}
        on_done={editor.commit}
        on_cancel={editor.close}
        selected={editor.selected_target}
        on_select={editor.set_selected_target}
        on_drag_meta={editor.set_drag_meta}
        drag_trigger_ref={editor.drag_trigger_ref}
      />
    )}
    {menu && !chrome.locked && <SettingsMenu
      page={menu}
      audio={track_menus.audio_menu}
      audio_devices={state.audio_devices}
      audio_device={state.audio_device}
      subtitles={track_menus.subtitle_menu}
      external_subtitles={track_menus.external_menu}
      speed={show_prefs.speed}
      subtitle_timing={{ offset: show_prefs.subtitle_offset, earlier: show_prefs.nudge_earlier, later: show_prefs.nudge_later, reset: show_prefs.reset_subtitle_offset }}
      subtitle_style={subtitle_style}
      resize_mode={resize_mode}
      sleep_mode={sleep_timer.mode}
      stats_open={stats_open}
      source_label={source_label(source)}
      playback_mode={session?.mode}
      touch={chrome.touch}
      on_speed={show_prefs.set_speed}
      on_audio_device={name => engine?.select_audio_device?.(name)}
      on_subtitle_style={update_subtitle_style}
      on_resize={set_resize_mode}
      orientation_locked={chrome.orientation_locked}
      on_toggle_orientation={IS_ANDROID_TAURI && !chrome.tv ? chrome.toggle_orientation_lock : undefined}
      loop={loop}
      on_toggle_loop={() => {
        if (sleep_timer.mode === 'episode') sleep_timer.set_mode('off');
        set_loop(current => !current);
      }}
      pip={pip}
      always_on_top={chrome.always_on_top}
      on_toggle_pin={IS_DESKTOP ? chrome.toggle_always_on_top : undefined}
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
    {skip && !ending && !chrome.locked && <button type="button" className="skip-pill" onClick={() => seek(skip.end_secs)} onPointerDown={event => event.stopPropagation()}>
      <FastForward aria-hidden="true" />
      <span>{skip_segment_label(skip.kind === 'recap' ? 'recap' : 'intro')}</span>
    </button>}
    {ending && !auto_next.pending && !chrome.locked && <EndingCard title={title} next={next} ended={state.ended} preload={preload} library={library} on_next={go_next} on_dismiss={() => set_dismissed(true)} />}
    {shortcuts_open && <ShortcutsModal pip_supported={pip.supported} on_close={() => set_shortcuts_open(false)} />}
  </div>;
}
