import { Bookmark, Check, CheckCheck, Copy, ExternalLink, EyeOff, Play, Trash2 } from 'lucide-react';
import { send } from '../../catalog/client';
import type { CatalogEntry, EpisodeEntry } from '../../catalog/types';
import type { LibraryItem } from '../../library/types';
import type { Library } from '../../library/use_library';
import { show_toast } from '../toast/toast_store';
import type { ContextMenuConfig, ContextMenuItem } from './use_context_menu';

function copy_text(value: string, label: string) {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    void navigator.clipboard.writeText(value).then(
      () => show_toast({ message: `Copied "${label}"` }),
      () => show_toast({ message: 'Could not copy to clipboard.', tone: 'error' }),
    );
    return;
  }
  show_toast({ message: `Copied "${label}"` });
}

function title_context_config(options: {
  entry: CatalogEntry;
  library: Library;
  on_status_menu?: () => void;
  on_remove_rating?: () => void;
}): ContextMenuConfig {
  const { entry, library, on_status_menu, on_remove_rating } = options;
  const current = library.entries[entry.id];
  const current_status = current?.status ?? null;
  const items: ContextMenuItem[] = [
    {
      id: 'play',
      label: 'Play',
      icon: <Play />,
      on_select: () => { window.location.hash = `#/watch/${entry.id}`; },
    },
    {
      id: 'details',
      label: 'Open details',
      icon: <ExternalLink />,
      on_select: () => { window.location.hash = `#/title/${entry.id}`; },
    },
  ];

  if (on_status_menu) {
    items.push({
      id: 'status',
      label: current_status ? 'Change status…' : 'Set status…',
      icon: <Bookmark />,
      disabled: !library.ready,
      on_select: on_status_menu,
    });
  }

  items.push({
    id: 'toggle-watched',
    label: current_status === 'watched' ? 'Mark unwatched' : 'Mark as watched',
    icon: current_status === 'watched' ? <EyeOff /> : <Check />,
    disabled: !library.ready,
    on_select: () => {
      const previous = current_status;
      const next = previous === 'watched' ? null : 'watched';
      void library.update(entry.id, { status: next });
      show_toast({
        message: next === 'watched' ? `Marked "${entry.title}" watched` : `Cleared watched status for "${entry.title}"`,
        action: {
          label: 'Undo',
          on_click: () => { void library.update(entry.id, { status: previous }); },
        },
      });
    },
  });

  if (current_status !== null) {
    items.push({
      id: 'clear-status',
      label: 'Remove from library',
      icon: <Trash2 />,
      danger: true,
      divider_before: true,
      disabled: !library.ready,
      on_select: () => {
        const previous = current_status;
        void library.update(entry.id, { status: null });
        show_toast({
          message: `Removed "${entry.title}" from library`,
          action: {
            label: 'Undo',
            on_click: () => { void library.update(entry.id, { status: previous }); },
          },
        });
      },
    });
  }

  if (on_remove_rating) {
    items.push({
      id: 'remove-rating',
      label: 'Remove from rankings',
      icon: <Trash2 />,
      danger: true,
      divider_before: current_status === null,
      disabled: !library.ready,
      on_select: on_remove_rating,
    });
  }

  items.push({
    id: 'copy-title',
    label: 'Copy title',
    icon: <Copy />,
    divider_before: true,
    on_select: () => copy_text(entry.title, entry.title),
  });

  return {
    title: entry.title,
    subtitle: entry.year ? String(entry.year) : undefined,
    items,
  };
}

function continue_context_config(options: {
  item: LibraryItem;
  play_href: string | null;
  library: Library;
  on_removed: () => void;
}): ContextMenuConfig {
  const { item, play_href, library, on_removed } = options;
  const { title } = item;
  const progress_id = item.progress?.next?.id ?? title.id;
  const previous_status = library.entries[title.id]?.status ?? 'watching';

  const items: ContextMenuItem[] = [
    {
      id: 'resume',
      label: 'Resume',
      icon: <Play />,
      on_select: () => { window.location.hash = play_href ?? `#/watch/${title.id}`; },
    },
    {
      id: 'show',
      label: 'Go to show',
      icon: <ExternalLink />,
      on_select: () => { window.location.hash = `#/title/${title.id}`; },
    },
    {
      id: 'watched',
      label: 'Mark as watched',
      icon: <Check />,
      disabled: !library.ready,
      on_select: () => {
        void library.update(title.id, { status: 'watched' });
        show_toast({
          message: `Marked "${title.title}" watched`,
          action: {
            label: 'Undo',
            on_click: () => { void library.update(title.id, { status: previous_status }); },
          },
        });
      },
    },
    {
      id: 'remove-cw',
      label: 'Remove from Continue Watching',
      icon: <Trash2 />,
      danger: true,
      divider_before: true,
      on_select: async () => {
        await send(`/api/progress/${encodeURIComponent(progress_id)}`, 'DELETE').catch(() => undefined);
        if (title.id !== progress_id) {
          await send(`/api/progress/${encodeURIComponent(title.id)}`, 'DELETE').catch(() => undefined);
        }
        await library.update(title.id, { status: null });
        on_removed();
        show_toast({
          message: `Removed "${title.title}" from Continue Watching`,
          action: {
            label: 'Undo',
            on_click: async () => {
              await library.update(title.id, { status: previous_status });
              on_removed();
            },
          },
        });
      },
    },
    {
      id: 'copy-title',
      label: 'Copy title',
      icon: <Copy />,
      divider_before: true,
      on_select: () => copy_text(title.title, title.title),
    },
  ];

  return { title: title.title, items };
}

function episode_context_config(options: {
  episode: EpisodeEntry;
  series_id?: string;
  season?: number;
  watched: boolean;
  library: Library;
  on_pick_source?: () => void;
}): ContextMenuConfig {
  const { episode, series_id, season, watched, library, on_pick_source } = options;
  const label = `${episode.episode ?? ''}. ${episode.title}`;
  const items: ContextMenuItem[] = [
    {
      id: 'play',
      label: 'Play episode',
      icon: <Play />,
      on_select: () => { window.location.hash = `#/watch/${episode.id}`; },
    },
    {
      id: 'toggle-watched',
      label: watched ? 'Mark unwatched' : 'Mark watched',
      icon: watched ? <EyeOff /> : <Check />,
      disabled: !library.ready,
      on_select: () => {
        void library.update(episode.id, { status: watched ? null : 'watched' });
        show_toast({
          message: watched ? `Marked "${label}" unwatched` : `Marked "${label}" watched`,
          action: {
            label: 'Undo',
            on_click: () => { void library.update(episode.id, { status: watched ? 'watched' : null }); },
          },
        });
      },
    },
  ];

  if (series_id && season !== undefined && episode.episode !== null) {
    const episode_number = episode.episode;
    items.push({
      id: 'watched-up-to',
      label: 'Mark watched up to here',
      icon: <CheckCheck />,
      disabled: !library.ready,
      on_select: async () => {
        await send(`/api/library/${encodeURIComponent(series_id)}/seasons/${season}/watched-up-to`, 'POST', {
          episode: episode_number,
        }).catch(() => undefined);
        library.refresh();
        show_toast({ message: `Marked Season ${season} watched through Episode ${episode_number}` });
      },
    });
  }

  if (on_pick_source) {
    items.push({
      id: 'pick-source',
      label: 'Choose source / Download…',
      icon: <ExternalLink />,
      divider_before: true,
      on_select: on_pick_source,
    });
  }

  items.push({
    id: 'copy-title',
    label: 'Copy episode title',
    icon: <Copy />,
    divider_before: true,
    on_select: () => copy_text(episode.title, episode.title),
  });

  return { title: label, items };
}

export {
  continue_context_config,
  episode_context_config,
  title_context_config,
};
