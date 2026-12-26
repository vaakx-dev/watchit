import { useEffect, useMemo, useRef, useState } from 'react';
import {
  Bookmark,
  Compass,
  Download,
  Film,
  Home,
  Keyboard,
  RefreshCw,
  Search,
  Settings,
  Trash2,
  Trophy,
  Users,
  type LucideIcon,
} from 'lucide-react';
import { responses } from '../../cache/responses';
import { catalog_url } from '../../catalog/api';
import { clear_all_caches, read, send } from '../../catalog/client';
import type { CatalogEntry, CatalogPage } from '../../catalog/types';
import { register_back_handler } from '../../navigation/back_handler';
import { check_for_app_updates } from '../../settings/about/updater_store';
import { trap_tab_key } from '../focus_trap';
import { close_open_sheets } from '../sheet/sheet';
import { show_toast } from '../toast/toast_store';
import './command_palette.css';

interface CommandItem {
  id: string;
  label: string;
  hint?: string;
  group: 'Navigate' | 'Titles' | 'Commands';
  icon: LucideIcon;
  keywords: string;
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  on_close: () => void;
  on_open_shortcuts: () => void;
}

function CommandPalette({ open, on_close, on_open_shortcuts }: CommandPaletteProps) {
  const [query, set_query] = useState('');
  const [selected, set_selected] = useState(0);
  const [results, set_results] = useState<CatalogEntry[]>([]);
  const frame_ref = useRef<HTMLDivElement>(null);
  const input_ref = useRef<HTMLInputElement>(null);
  const list_ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    close_open_sheets();
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    set_query('');
    set_selected(0);
    set_results([]);
    const frame = requestAnimationFrame(() => input_ref.current?.focus({ preventScroll: true }));
    return () => {
      cancelAnimationFrame(frame);
      previous?.focus({ preventScroll: true });
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    return register_back_handler(() => {
      on_close();
      return true;
    }, 'dialog');
  }, [open, on_close]);

  useEffect(() => {
    if (!open) return;
    set_results([]);
    const trimmed = query.trim();
    if (trimmed.length < 2) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      void read<CatalogPage>(catalog_url({ query: trimmed, sort: 'relevance', page: 1 }), controller.signal)
        .then(data => {
          if (!controller.signal.aborted) set_results(data.items.slice(0, 6));
        })
        .catch(() => {
          if (!controller.signal.aborted) set_results([]);
        });
    }, 180);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [open, query]);

  const items = useMemo<CommandItem[]>(() => {
    const go = (hash: string) => () => {
      on_close();
      window.location.hash = hash;
    };
    const base: CommandItem[] = [
      { id: 'nav-tonight', label: 'Home', hint: 'Featured & shelves', group: 'Navigate', icon: Home, keywords: 'home page tonight continue', run: go('#/') },
      { id: 'nav-discover', label: 'Discover', hint: 'Browse catalog', group: 'Navigate', icon: Compass, keywords: 'discover browse genres', run: go('#/discover') },
      { id: 'nav-mine', label: 'My Shows', hint: 'Library', group: 'Navigate', icon: Bookmark, keywords: 'my shows library watching', run: go('#/mine') },
      { id: 'nav-rankings', label: 'Rankings', hint: 'Ratings & duels', group: 'Navigate', icon: Trophy, keywords: 'rankings ratings duels tiers', run: go('#/rankings') },
      { id: 'nav-downloads', label: 'Downloads', hint: 'Transfers & offline', group: 'Navigate', icon: Download, keywords: 'downloads transfers cache offline', run: go('#/downloads') },
      { id: 'nav-settings', label: 'Settings', hint: 'Preferences', group: 'Navigate', icon: Settings, keywords: 'settings preferences config', run: go('#/settings') },
      { id: 'nav-profiles', label: 'Switch Profile', hint: 'Profiles', group: 'Navigate', icon: Users, keywords: 'profiles account switch', run: go('#/profiles') },
      {
        id: 'cmd-shortcuts',
        label: 'Keyboard shortcuts',
        hint: '?',
        group: 'Commands',
        icon: Keyboard,
        keywords: 'shortcuts keys help hotkeys',
        run: () => { on_close(); on_open_shortcuts(); },
      },
      {
        id: 'cmd-updates',
        label: 'Check for updates',
        hint: 'App updates',
        group: 'Commands',
        icon: RefreshCw,
        keywords: 'update version release',
        run: () => {
          on_close();
          void check_for_app_updates();
          show_toast({ message: 'Checking for updates…' });
        },
      },
      {
        id: 'cmd-clear-cache',
        label: 'Clear cache',
        hint: 'Storage & Data',
        group: 'Commands',
        icon: Trash2,
        keywords: 'clear cache storage posters',
        run: () => {
          on_close();
          void send<unknown>('/api/cache/clear', 'POST')
            .then(() => {
              responses.clear();
              clear_all_caches();
              show_toast({ message: 'Cache cleared.' });
            })
            .catch(() => show_toast({ message: 'Could not clear cache.', tone: 'error' }));
        },
      },
    ];

    const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const filtered = terms.length === 0
      ? base
      : base.filter(item => {
          const text = `${item.label} ${item.hint ?? ''} ${item.keywords}`.toLowerCase();
          return terms.every(term => text.includes(term));
        });

    const title_items: CommandItem[] = results.map(entry => ({
      id: `title-${entry.id}`,
      label: entry.title,
      hint: entry.year ? String(entry.year) : entry.kind,
      group: 'Titles',
      icon: Film,
      keywords: entry.title,
      run: go(`#/title/${encodeURIComponent(entry.id)}`),
    }));

    return [...title_items, ...filtered];
  }, [on_close, on_open_shortcuts, query, results]);

  const active_index = Math.min(selected, Math.max(0, items.length - 1));

  useEffect(() => {
    if (!open) return;
    const active = list_ref.current?.querySelector<HTMLElement>('[aria-selected="true"]');
    active?.scrollIntoView?.({ block: 'nearest' });
  }, [open, active_index, items.length]);

  if (!open) return null;

  return <div className="palette-backdrop" role="presentation" onPointerDown={event => {
    if (event.target === event.currentTarget) on_close();
  }}>
    <div
      ref={frame_ref}
      className="palette-frame"
      role="dialog"
      aria-modal="true"
      aria-label="Command palette"
      tabIndex={-1}
      onKeyDown={event => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === 'Escape') {
          event.preventDefault();
          event.stopPropagation();
          on_close();
          return;
        }
        if (event.key === 'Tab' && frame_ref.current) {
          trap_tab_key(frame_ref.current, event);
        }
      }}
    >
      <div className="palette-input-row">
        <Search className="palette-search-icon" aria-hidden="true" />
        <input
          ref={input_ref}
          type="search"
          value={query}
          placeholder="Jump to a title, screen, or command…"
          aria-label="Command palette search"
          onChange={event => { set_query(event.target.value); set_selected(0); set_results([]); }}
          onKeyDown={event => {
            if (event.nativeEvent.isComposing) return;
            if (event.key === 'ArrowDown') {
              event.preventDefault();
              set_selected(index => Math.min(index + 1, Math.max(0, items.length - 1)));
            } else if (event.key === 'ArrowUp') {
              event.preventDefault();
              set_selected(index => Math.max(index - 1, 0));
            } else if (event.key === 'Enter' && items[active_index]) {
              event.preventDefault();
              items[active_index].run();
            }
          }}
        />
        <kbd className="keycap">Esc</kbd>
      </div>
      <div ref={list_ref} className="palette-list" role="listbox">
        {items.length === 0 ? (
          <p className="palette-empty">No matching commands or titles.</p>
        ) : items.map((item, index) => {
          const Icon = item.icon;
          return <button
            key={item.id}
            type="button"
            role="option"
            aria-selected={index === active_index}
            className="palette-row"
            onMouseEnter={() => set_selected(index)}
            onClick={item.run}>
            <Icon className="palette-row-icon" aria-hidden="true" />
            <span className="palette-row-label">{item.label}</span>
            {item.hint && <span className="palette-row-hint">{item.hint}</span>}
          </button>;
        })}
      </div>
    </div>
  </div>;
}

export { CommandPalette };
