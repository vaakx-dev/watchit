import { CardSkeleton } from '../../catalog/components/skeleton';
import { Card, type CardMeta } from '../../catalog/components/card';
import { use_catalog } from '../../catalog/api';
import type { CatalogQuery } from '../../catalog/types';
import type { Library } from '../../library/use_library';
import { NearEnd } from '../../ui/near_end';
import { PageRetry } from '../../ui/page_retry';

export function NextPage({ query, page, placeholders, last, meta, library, on_more }: {
  query: Omit<CatalogQuery, 'page'>;
  page: number;
  placeholders: number;
  last: boolean;
  meta: CardMeta;
  library: Library;
  on_more: () => void;
}) {
  const { resource, retry } = use_catalog({ ...query, page });
  if (resource.status === 'error') return <PageRetry error={resource.error} retry={retry} />;
  if (resource.status !== 'ready') return Array.from({ length: placeholders }, (_, index) => <CardSkeleton key={index} />);
  return <>
    {resource.data.items.map(entry => <Card entry={entry} key={entry.id} library={library} meta={meta} />)}
    {last && resource.data.has_next && <NearEnd on_reach={on_more} />}
  </>;
}
