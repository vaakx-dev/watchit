import { useEffect, useMemo, useRef, useState } from 'react';
import { Sparkles, X } from 'lucide-react';
import { use_resource } from '../../catalog/api';
import { error_message } from '../../catalog/client';
import { use_dialog_back } from '../../navigation/use_dialog_back';
import { confirm_download_budget } from '../budget/budget_dialog_store';
import { FilterPanel } from '../../torrents/filters/filter_panel';
import { FilterToolbar } from '../../torrents/filters/filter_toolbar';
import { use_torrent_filters } from '../../torrents/filters/use_torrent_filters';
import { filter_quick_sources, QUICK_SOURCE_FILTERS, type QuickSourceFilter } from '../../torrents/source_display';
import type { TorrentResult, TorrentSearch, Transfer } from '../../torrents/types';
import { use_add_download } from '../../torrents/use_add_download';
import { Choices } from '../../ui/choices';
import { notify_wanted } from '../notify/notify_choice';
import './picker.css';
import { NotifySwitch } from '../notify/notify_switch';
import { PickerRow } from './picker_row';
import '../../torrents/source_display.css';

const NO_RESULTS: TorrentResult[] = [];

export type StartDownload = (result: TorrentResult | null, notify_when_ready: boolean) => Promise<Transfer | Transfer[]>;

type Props = {
  heading: string;
  url: (unfiltered: boolean) => string;
  season: boolean;
  exclude_hash?: string;
  start: StartDownload;
  on_close: () => void;
};

export function SourcePicker({ heading, url, season, start, on_close, exclude_hash }: Props) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [unfiltered, set_unfiltered] = useState(false);
  const [quick, set_quick] = useState<QuickSourceFilter>('all');
  const { resource, retry } = use_resource<TorrentSearch>(url(unfiltered), { cache: false });
  const hidden = resource.status === 'ready' && !unfiltered ? resource.data.hidden : 0;
  const found = resource.status === 'ready' ? resource.data.results : NO_RESULTS;
  const results = useMemo(() => found.filter(result => result.info_hash !== exclude_hash), [found, exclude_hash]);
  const quick_results = useMemo(() => filter_quick_sources(results, quick), [results, quick]);
  const filters = use_torrent_filters(quick_results, season);
  const [filters_open, set_filters_open] = useState(false);
  const [checking, set_checking] = useState(false);
  const [check_error, set_check_error] = useState<string | null>(null);
  const busy_ref = useRef(false);
  const { pending, error, run } = use_add_download(start);
  const busy = pending || checking;
  const shown_error = check_error ?? error;
  const best = season ? null : (results[0] ?? null);
  const recommended_hash = results[0]?.info_hash ?? null;
  const can_download_recommended = resource.status === 'ready' && results.length > 0;

  useEffect(() => { dialog.current?.showModal(); }, []);
  use_dialog_back(dialog);

  async function download(result: TorrentResult | null) {
    if (busy_ref.current) return;
    if (result === null && !can_download_recommended) return;
    busy_ref.current = true;
    set_check_error(null);
    try {
      const chosen = result ?? (season ? results.find(item => item.season_pack && (item.seeders === null || item.seeders > 0)) ?? null : null);
      if (chosen && chosen.size_bytes !== null) {
        set_checking(true);
        try {
          const proceed = await confirm_download_budget({
            label: heading,
            size_bytes: chosen.size_bytes,
            info_hash: chosen.info_hash,
          });
          if (!proceed) return;
        } catch (cause) {
          set_check_error(error_message(cause));
          return;
        } finally {
          set_checking(false);
        }
      }
      if (await run(result, notify_wanted())) dialog.current?.close();
    } finally {
      busy_ref.current = false;
    }
  }

  return <dialog ref={dialog} className="picker-dialog" aria-labelledby="picker-title" onClose={on_close}>
    <header className="picker-head">
      <div>
        <h2 id="picker-title">Choose a source</h2>
        <p className="meta">{heading}</p>
      </div>
      <button type="button" className="icon-button small ghost" aria-label="Close" onClick={() => dialog.current?.close()}><X /></button>
    </header>
    <div className="picker-filters">
      <Choices look="chips" label="Quick filter" options={QUICK_SOURCE_FILTERS} value={quick} on_change={set_quick} />
      <FilterToolbar state={filters} open={filters_open} on_toggle={() => set_filters_open(!filters_open)} />
      {filters_open && results.length > 0 && <FilterPanel state={filters} />}
      {hidden > 0 && <p className="picker-hidden">
        {hidden} hidden by your quality settings · <button type="button" className="button ghost small" onClick={() => set_unfiltered(true)}>Show all</button>
      </p>}
    </div>
    <div className="picker-body" aria-busy={resource.status === 'loading'}>
      {resource.status === 'loading' && <p className="picker-note" role="status">Searching for sources…</p>}
      {resource.status === 'error' && <p className="picker-note" role="alert">
        Search failed: {resource.error} <button type="button" className="button ghost small" onClick={retry}>Try again</button>
      </p>}
      {resource.status === 'ready' && !results.length && <p className="picker-note">No torrents were found for this title.</p>}
      {resource.status === 'ready' && results.length > 0 && !filters.shown.length && <p className="picker-note">No sources match your filters.</p>}
      {filters.shown.length > 0 && <ul className="picker-rows">
        {filters.shown.map((result, index) => <PickerRow key={`${result.info_hash}/${result.file_index ?? ''}/${index}`} result={result} season={season}
          recommended={result.info_hash === recommended_hash && result.file_index === results[0]?.file_index}
          disabled={busy} on_download={() => void download(result)} />)}
      </ul>}
    </div>
    <footer className="picker-foot">
      {shown_error && <p className="picker-error" role="alert">{shown_error}</p>}
      <NotifySwitch />
      <div className="picker-actions">
        <button type="button" className="button secondary" onClick={() => dialog.current?.close()}>Cancel</button>
        {(season || best) && <button type="button" className="button primary" disabled={busy || !can_download_recommended}
          onClick={() => void download(best)}>
          <Sparkles />Download recommended
        </button>}
      </div>
    </footer>
  </dialog>;
}
