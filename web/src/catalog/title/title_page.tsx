import type { TitleResult } from '../types';
import { DownloadTitleButton } from '../../downloads/actions/download_title_button';
import type { Library } from '../../library/use_library';
import { PcMediaBar } from '../../sync/pc_media_bar';
import { PlayButton } from './play_button';
import { SeriesPage } from './series_page';
import { TitleInfo } from './title_info';
import { TitleRelated } from './title_related';

export function TitlePage({ result, library }: { result: TitleResult; library: Library }) {
  const { title, resume } = result;
  if (title.kind === 'series') return <SeriesPage result={result} library={library} />;

  return <>
    <TitleInfo title={title} seasons={0} library={library}
      play={<PlayButton href={`#/watch/${title.id}`} label="Play" resume={resume} />}
      download={<DownloadTitleButton title={title} />} />
    <div className="page-gutter title-sections">
      <PcMediaBar title_id={title.id} />
      <TitleRelated id={title.id} library={library} />
    </div>
  </>;
}
