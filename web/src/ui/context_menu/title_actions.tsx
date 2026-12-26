import { Bookmark, Check, CheckCheck, Copy, ExternalLink, EyeOff, Play, Trash2 } from 'lucide-react';
import { send } from '../../catalog/client';
import type { CatalogEntry, EpisodeEntry } from '../../catalog/types';
import type { LibraryItem, Status } from '../../library/types';
import type { Library } from '../../library/use_library';
import { show_toast } from '../toast/toast_store';
import type { ContextMenuConfig, ContextMenuItem } from './use_context_menu';

interface ProgressReading {
  position_seconds: number;
  duration_seconds: number;
}

interface EpisodeProgressSnapshot extends ProgressReading {
  id: string;
}

interface DismissedProgress {
  previous_resume: ProgressReading | null;
  previous_status: Status | null;
  previous_episode_progress: EpisodeProgressSnapshot[];
}

interface RestoreProgressBody {
  status?: Status;
  resume?: ProgressReading;
  episode_progress?: EpisodeProgressSnapshot[];
}

function build_restore_body(dismissed: DismissedProgress): RestoreProgressBody {
  const body: RestoreProgressBody = {};
  if (dismissed.previous_status) body.status = dismissed.previous_status;
  if (dismissed.previous_resume) {
    body.resume = {
      position_seconds: dismissed.previous_resume.position_seconds,
      duration_seconds: dismissed.previous_resume.duration_seconds,
    };
  }
  if (dismissed.previous_episode_progress.length > 0) {
    body.episode_progress = dismissed.previous_episode_progress.map(item => ({
      id: item.id,
      position_seconds: item.position_seconds,
      duration_seconds: item.duration_seconds,
    }));
  }
  return body;
}

function copy_text(value: string, label: string) {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    void navigator.clipboard.writeText(value).then(
      () => show_toast({ message: `Copied "${label}"` }),
      () => show_toast({ message: 'Could not copy to clipboard.', tone: 'error' }),
    );
    return;
  }
  show_toast({ message: 'Could not copy to clipboard.', tone: 'error' });
}

function update_status_with_undo(options: {
  library: Library;
  id: string;
  previous: Status | null;
  next: Status | null;
  message: string;
}) {
  const { library, id, previous, next, message } = options;
  void library.update(id, { status: next });
  show_toast({
    message,
    action: {
      label: 'Undo',
      on_click: () => { void library.update(id, { status: previous }); },
    },
  });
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
      const next = current_status === 'watched' ? null : 'watched';
      update_status_with_undo({
        library,
        id: entry.id,
        previous: current_status,
        next,
        message: next === 'watched' ? `Marked "${entry.title}" watched` : `Cleared watched status for "${entry.title}"`,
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
        update_status_with_undo({
          library,
          id: entry.id,
          previous: current_status,
          next: null,
          message: `Removed "${entry.title}" from library`,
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
        update_status_with_undo({
          library,
          id: title.id,
          previous: previous_status,
          next: 'watched',
          message: `Marked "${title.title}" watched`,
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
        try {
          const dismissed = await send<DismissedProgress>(`/api/progress/${encodeURIComponent(title.id)}/dismiss`, 'POST');
          const restore_body = build_restore_body(dismissed);
          library.refresh();
          on_removed();
          show_toast({
            message: `Removed "${title.title}" from Continue Watching`,
            action: {
              label: 'Undo',
              on_click: async () => {
                try {
                  await send(`/api/progress/${encodeURIComponent(title.id)}/restore`, 'POST', restore_body);
                  library.refresh();
                  on_removed();
                } catch {
                  show_toast({ message: `Could not restore "${title.title}".`, tone: 'error' });
                }
              },
            },
          });
        } catch {
          show_toast({ message: `Could not remove "${title.title}" from Continue Watching.`, tone: 'error' });
        }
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
        update_status_with_undo({
          library,
          id: episode.id,
          previous: watched ? 'watched' : null,
          next: watched ? null : 'watched',
          message: watched ? `Marked "${label}" unwatched` : `Marked "${label}" watched`,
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
        try {
          await send(`/api/library/${encodeURIComponent(series_id)}/seasons/${season}/watched-up-to`, 'POST', {
            episode: episode_number,
          });
          library.refresh();
          show_toast({ message: `Marked Season ${season} watched through Episode ${episode_number}` });
        } catch {
          show_toast({ message: `Could not mark Season ${season} watched.`, tone: 'error' });
        }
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
