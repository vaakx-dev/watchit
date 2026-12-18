import { add_season, search_url } from '../../torrents/api';
import type { TorrentResult, Transfer } from '../../torrents/types';
import { download_file } from '../../torrents/use_add_download';
import { SourcePicker } from '../picker/source_picker';
import { episode_ids, episode_number, series_id } from '../titles';

interface Props {
  transfer: Transfer;
  episode_id?: string;
  heading: string;
  on_close: () => void;
}

export function ReplaceSource({ transfer, episode_id, heading, on_close }: Props) {
  const ids = episode_ids(transfer);
  const seasons = new Set(ids.map(id => episode_number(id).season));
  const [season] = seasons;
  const series = series_id(transfer.title_id);
  const keep = transfer.pinned || seasons.size > 1;
  const replaces = keep ? undefined : transfer.info_hash;
  const picker = { exclude_hash: transfer.info_hash, on_close };

  if (ids.length > 1 && seasons.size === 1 && season !== undefined) {
    const scope = keep ? 'Keep the original pack.' : 'Replace only after all episodes finish.';
    return <SourcePicker {...picker} heading={`Season ${season} · ${ids.length} episodes. ${scope}`} season
      url={unfiltered => search_url(series, { season, unfiltered })}
      start={(result, notify_when_ready) => add_season(series, season, { info_hash: result?.info_hash, notify_when_ready, replaces })} />;
  }

  const title = episode_id ?? ids[0] ?? transfer.title_id;
  async function start(result: TorrentResult | null, notify_when_ready: boolean) {
    if (!result) throw new Error('No torrents were found for this title.');
    return download_file(result.info_hash, result.file_index, title, notify_when_ready, replaces);
  }

  const label = keep ? `${heading} · Keep the original download` : heading;
  return <SourcePicker {...picker} heading={label} season={false} url={unfiltered => search_url(title, { unfiltered })} start={start} />;
}
