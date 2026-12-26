import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { install_back_handler } from './navigation/back_handler';
import { parse_deep_link } from './navigation/deep_link';
import { ensure_navigation_listeners, restore_navigation_scroll, use_navigation_entry } from './navigation/scroll';
import { use_history_shortcuts } from './navigation/use_history_shortcuts';
import { listen_deep_link, take_pending_deep_link } from './platform/android_player';
import { listen_desktop_file_drop, listen_desktop_open_url, take_pending_launch_args, type DesktopFileDropPayload } from './platform/desktop_bridge';
import { framed } from './title_bar/frame';
import { TitleSkeleton } from './catalog/title/title_skeleton';
import { DiscoverPage, discover_catalog } from './discover/discover_page';
import { Home } from './catalog/pages/home';
import { play_target } from './catalog/pages/home_progress';
import { CatalogStatus } from './catalog/components/status';
import { HERO_QUERY } from './catalog/pages/home_hero';
import { trending_url } from './catalog/use_trending';
import { catalog_url, use_title } from './catalog/api';
import { use_saved_title } from './sync/use_pc_media';
import { preload_page, read } from './catalog/client';
import type { EpisodePage, TitleResult } from './catalog/types';
import { BudgetHost } from './downloads/budget/budget_host';
import { ReadyNotifications } from './downloads/notify/ready_notifications';
import type { ContinuePage } from './library/types';
import { use_library } from './library/use_library';
import { use_library_refresh } from './library/use_library_refresh';
import { parse_route, use_route } from './navigation/route';
import { complete_onboarding, is_onboarding_pending } from './onboarding/state';
import { subscribe_region_changed } from './region/regions';
import { ProfilePicker } from './profiles/profile_picker';
import type { Profile } from './profiles/types';
import { Header } from './shell/header';
import { TabBar } from './shell/tab_bar';
import { load_watch_page, preload_watch } from './playback/watch_preload';
import { AppBanners } from './ui/banners/app_banners';
import { ContextMenuHost } from './ui/context_menu/context_menu';
import { EmptyState } from './ui/empty_state';
import { ToastHost } from './ui/toast/toast_host';
import { show_toast } from './ui/toast/toast_store';
import { typing } from './ui/typing';

const SearchPage = lazy(() => import('./search/search_page').then(module => ({ default: module.SearchPage })));
const TitlePage = lazy(() => import('./catalog/title/title_page').then(module => ({ default: module.TitlePage })));
const DownloadsPage = lazy(() => import('./downloads/downloads_page').then(module => ({ default: module.DownloadsPage })));
const MyShows = lazy(() => import('./library/my_shows/my_shows').then(module => ({ default: module.MyShows })));
const QuickRatePage = lazy(() => import('./library/rankings/rate/quick_rate_page').then(module => ({ default: module.QuickRatePage })));
const RankingsPage = lazy(() => import('./library/rankings/rankings_page').then(module => ({ default: module.RankingsPage })));
const WatchPage = lazy(() => load_watch_page().then(module => ({ default: module.WatchPage })));
const SettingsPage = lazy(() => import('./settings/settings_page').then(module => ({ default: module.SettingsPage })));
const OnboardingFlow = lazy(() => import('./onboarding/onboarding_flow').then(module => ({ default: module.OnboardingFlow })));
const CommandPalette = lazy(() => import('./ui/command_palette/command_palette').then(module => ({ default: module.CommandPalette })));
const ShortcutsModal = lazy(() => import('./ui/shortcuts/shortcuts_modal').then(module => ({ default: module.ShortcutsModal })));

const SUBTITLE_EXTENSIONS = new Set(['srt', 'ass', 'ssa', 'vtt', 'sub', 'sup']);
const VIDEO_EXTENSIONS = new Set(['mp4', 'mkv', 'webm', 'mov', 'avi', 'm4v', 'ts', 'm2ts']);

function classify_file_paths(paths: string[]): DesktopFileDropPayload {
  const subtitles: string[] = [];
  const torrents: string[] = [];
  const videos: string[] = [];
  for (const path of paths) {
    const ext = path.split('.').pop()?.toLowerCase() ?? '';
    if (ext === 'torrent') torrents.push(path);
    else if (SUBTITLE_EXTENSIONS.has(ext)) subtitles.push(path);
    else if (VIDEO_EXTENSIONS.has(ext)) videos.push(path);
  }
  return { paths, subtitles, torrents, videos };
}

function handle_file_drop(payload: DesktopFileDropPayload) {
  const first = payload.subtitles[0] ?? payload.paths[0];
  if (!first) return;
  const name = first.split(/[\\/]/).pop() ?? first;
  const message = payload.subtitles.length > 0 ? `Loaded subtitle "${name}"` : `Dropped "${name}"`;
  show_toast({ message });
}

type Props = { profile: Profile; profiles: Profile[]; on_profiles_changed: () => void };

export function preload_route() {
  const route = parse_route(window.location.hash);
  if (route.view === 'discover') preload_page(catalog_url(discover_catalog(route.query)));
  if (route.view === 'tonight') {
    preload_page(trending_url(HERO_QUERY));
    preload_page(trending_url({}));
  }
}

function RouteFallback({ view }: { view: string }) {
  if (view === 'title') return <TitleSkeleton />;
  if (view === 'watch') return <div className="watch-fallback" role="status" aria-label="Loading player" />;
  if (view === 'downloads' || view === 'settings') {
    return <div className="route-skeleton page page-gutter" role="status" aria-label={`Loading ${view}`}>
      <div className="route-skeleton-title" />
      <div className="route-skeleton-list">
        {Array.from({ length: 4 }, (_, index) => <div key={index} className="route-skeleton-row" />)}
      </div>
    </div>;
  }
  return null;
}

export function App({ profile, profiles, on_profiles_changed }: Props) {
  const route = use_route();
  const navigation_entry = use_navigation_entry();
  use_history_shortcuts(framed);
  const library = use_library();
  const main = useRef<HTMLElement>(null);
  const { resource, retry } = use_title('id' in route ? route.id : undefined);
  use_library_refresh(library, retry);
  useEffect(() => subscribe_region_changed(() => {
    library.retry();
  }), [library.retry]);
  const [last_watch, set_last_watch] = useState<TitleResult | null>(null);
  const [palette_open, set_palette_open] = useState(false);
  const [shortcuts_open, set_shortcuts_open] = useState(false);
  const [onboarding, set_onboarding] = useState(() => is_onboarding_pending(profile.id));
  const close_palette = useCallback(() => set_palette_open(false), []);
  const open_shortcuts = useCallback(() => set_shortcuts_open(true), []);
  const close_shortcuts = useCallback(() => set_shortcuts_open(false), []);

  useEffect(() => {
    set_onboarding(is_onboarding_pending(profile.id));
  }, [profile.id]);

  function finish_onboarding() {
    complete_onboarding(profile.id);
    set_onboarding(false);
    if (window.location.hash !== '#/') window.location.hash = '#/';
  }
  const saved_title = use_saved_title(route.view === 'watch' ? route.id : undefined, route.view === 'watch' ? route.pc : undefined);
  const failed = resource.status === 'error' && !resource.missing && !saved_title;
  const result = resource.status === 'ready' ? resource.data : saved_title;
  const title = result?.title;
  const watch_ready = route.view === 'watch' && result !== undefined && result.title.kind !== 'series' ? result : null;
  if (watch_ready && watch_ready !== last_watch) set_last_watch(watch_ready);
  if (route.view !== 'watch' && last_watch !== null) set_last_watch(null);
  const watch_load_error = route.view === 'watch' && failed && resource.status === 'error' ? { message: resource.error, retry } : null;
  const active_watch = watch_ready ?? (route.view === 'watch' && (resource.status === 'loading' || failed) ? last_watch : null);
  const watching = active_watch !== null;
  const resolving_series = route.view === 'watch' && result !== undefined && result.title.kind === 'series';

  useEffect(() => {
    if (route.view !== 'watch') return;
    preload_watch(route.id.includes(':') ? route.id : null);
  }, [route]);

  useEffect(() => {
    if (!resolving_series || !result) return;
    const direct = result.progress?.next?.id ?? result.progress?.last?.id;
    if (direct) {
      window.location.replace(`#/watch/${encodeURIComponent(direct)}`);
      return;
    }
    const controller = new AbortController();
    void read<EpisodePage>(`/api/titles/${encodeURIComponent(result.title.id)}/episodes`, controller.signal)
      .then(page => {
        const first = page.items[0]?.id;
        window.location.replace(first ? `#/watch/${encodeURIComponent(first)}` : `#/title/${encodeURIComponent(result.title.id)}`);
      })
      .catch(() => {
        if (!controller.signal.aborted) window.location.replace(`#/title/${encodeURIComponent(result.title.id)}`);
      });
    return () => controller.abort();
  }, [resolving_series, result]);
  const name = (active_watch?.title ?? title)?.title;
  const route_key = 'id' in route ? `${route.view}/${route.id}` : route.view === 'settings' ? `settings/${route.section}` : route.view === 'downloads' ? `downloads/${route.show ?? ''}` : route.view;
  const searching = route.view === 'search';

  useEffect(() => {
    ensure_navigation_listeners();
    return install_back_handler();
  }, []);

  useEffect(() => {
    const handle_deep_link = (url: string) => {
      const action = parse_deep_link(url);
      if (!action) return;
      if (action.kind === 'navigate') {
        window.location.hash = action.hash;
        return;
      }
      if (action.kind === 'magnet') {
        window.location.hash = '#/downloads';
        show_toast({ message: 'Magnet link opened — select a title to download.' });
        return;
      }
      void read<ContinuePage>('/api/library/continue')
        .then(page => {
          const first = page.items[0];
          const target = first ? (play_target(first) ?? `#/title/${first.title.id}`) : '#/';
          window.location.hash = target;
        })
        .catch(() => { window.location.hash = '#/'; });
    };
    const unlisten_android = listen_deep_link(handle_deep_link);
    const unlisten_desktop = listen_desktop_open_url(handle_deep_link);
    void take_pending_deep_link().then(url => {
      if (url) handle_deep_link(url);
    });
    void take_pending_launch_args().then(args => {
      const files: string[] = [];
      for (const arg of args) {
        if (parse_deep_link(arg)) handle_deep_link(arg);
        else if (arg.trim()) files.push(arg);
      }
      if (files.length > 0) handle_file_drop(classify_file_paths(files));
    });
    return () => {
      unlisten_android();
      unlisten_desktop();
    };
  }, []);

  useEffect(() => {
    if (onboarding || watching) {
      set_palette_open(false);
      set_shortcuts_open(false);
      return;
    }
    const on_key = (event: KeyboardEvent) => {
      if (event.isComposing || event.defaultPrevented) return;
      if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        set_shortcuts_open(false);
        set_palette_open(open => !open);
        return;
      }
      if (event.key === '?' && !event.ctrlKey && !event.metaKey && !event.altKey) {
        if (typing(event.target)) return;
        event.preventDefault();
        set_palette_open(false);
        set_shortcuts_open(open => !open);
      }
    };
    window.addEventListener('keydown', on_key);
    return () => window.removeEventListener('keydown', on_key);
  }, [onboarding, watching]);

  useEffect(() => listen_desktop_file_drop(handle_file_drop), []);

  useLayoutEffect(() => {
    if (watching) return;
    return restore_navigation_scroll(navigation_entry);
  }, [navigation_entry.id, navigation_entry.kind, watching]);

  useEffect(() => {
    if (watching) return;
    const target = searching ? document.getElementById('search-input') : main.current;
    target?.focus({ preventScroll: true });
  }, [route_key, searching, watching]);

  useEffect(() => {
    document.title = name ? `${name} | Watchit` : 'Watchit';
  }, [name]);

  if (onboarding) {
    return <>
      <Suspense fallback={null}>
        <OnboardingFlow
          profile={profile}
          library={library}
          on_profile_changed={on_profiles_changed}
          on_complete={finish_onboarding}
        />
      </Suspense>
      <ToastHost />
    </>;
  }

  return <>
    <a className="skip-link" href="#main-content" onClick={event => { event.preventDefault(); main.current?.focus(); }}>Skip to content</a>
    {!watching && <Header route={route} profile={profile} />}
    {!watching && <AppBanners />}
    <main id="main-content" ref={main} tabIndex={-1}>
      {library.error && <div className="library-notice" role="alert"><p>Your library request failed: {library.error} Changes are not confirmed until the server saves them.</p><button className="button secondary small" disabled={library.pending || library.loading} onClick={library.retry}>Reload library</button></div>}
      <Suspense fallback={<RouteFallback view={route.view} />}>
        {route.view === 'tonight' && <Home library={library} profile={profile} />}
        {route.view === 'discover' && <DiscoverPage query={route.query} library={library} />}
        {route.view === 'search' && <SearchPage query={route.query} library={library} />}
        {route.view === 'mine' && <MyShows shelf={route.shelf} library={library} />}
        {route.view === 'rankings' && <RankingsPage query={route.query} library={library} />}
        {route.view === 'rate' && <QuickRatePage query={route.query} library={library} />}
        {route.view === 'title' && result && <TitlePage key={result.title.id} result={result} library={library} />}
        {resolving_series && <div className="watch-fallback" role="status" aria-label="Loading episode" />}
        {watching && <WatchPage result={active_watch} library={library} profile_name={profile.name} initial_pc_id={route.view === 'watch' ? route.pc : undefined} load_error={watch_load_error} />}
        {'id' in route && !title && !watching && !resolving_series && (route.view === 'title' && !failed
          ? <TitleSkeleton /> : <CatalogStatus error={failed && resource.status === 'error' ? resource.error : undefined} retry={retry} />)}
        {route.view === 'downloads' && <DownloadsPage show={route.show} />}
        {route.view === 'settings' && <SettingsPage section={route.section} profile={profile} profiles={profiles} on_profiles_changed={on_profiles_changed} />}
        {route.view === 'profiles' && <div className="page-gutter"><ProfilePicker profiles={profiles} current={profile} on_changed={on_profiles_changed} /></div>}
        {route.view === 'missing' && <div className="not-found"><EmptyState title="That page is not in the catalog."><a className="button primary" href="#/">Back to Home</a></EmptyState></div>}
      </Suspense>
    </main>
    {!watching && <TabBar route={route} />}
    <ReadyNotifications />
    <BudgetHost route={route} />
    <ContextMenuHost />
    {(palette_open || shortcuts_open) && <Suspense fallback={null}>
      {palette_open && <CommandPalette open={palette_open} on_close={close_palette} on_open_shortcuts={open_shortcuts} />}
      {shortcuts_open && <ShortcutsModal open={shortcuts_open} on_close={close_shortcuts} />}
    </Suspense>}
    <ToastHost />
  </>;
}
