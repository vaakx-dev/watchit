import { Search, X } from 'lucide-react';
import { Card, type CardMeta } from '../../catalog/components/card';
import { GridSkeleton } from '../../catalog/components/skeleton';
import { CatalogStatus } from '../../catalog/components/status';
import { awaiting_items, type use_catalog } from '../../catalog/api';
import type { CatalogQuery } from '../../catalog/types';
import type { Library } from '../../library/use_library';
import { use_entry_state } from '../../navigation/scroll';
import { EmptyState } from '../../ui/empty_state';
import { NextPage } from './next_page';

export function Results({ first, query, meta, library, on_reset }: {
  first: ReturnType<typeof use_catalog>;
  query: Omit<CatalogQuery, 'page'>;
  meta: CardMeta;
  library: Library;
  on_reset: (() => void) | null;
}) {
  const [pages, set_pages] = use_entry_state('discover:pages', 2);
  const { resource, retry } = first;
  if (resource.status === 'error') return <CatalogStatus error={resource.error} retry={retry} />;
  if (resource.status !== 'ready' || awaiting_items(resource)) return <GridSkeleton />;
  const { items, has_next, imports, total } = resource.data;
  if (!items.length && imports.error) return <CatalogStatus error={imports.error} retry={retry} />;
  if (!items.length) return <EmptyState icon={Search} title="No titles found">
    <p>{on_reset ? 'Change or reset the filters.' : 'The catalog is still empty.'}</p>
    {on_reset && <button className="button secondary" onClick={on_reset}><X />Reset filters</button>}
  </EmptyState>;

  const more = () => set_pages(count => count + 1);
  return <div className="title-grid">
    {items.map(entry => <Card entry={entry} key={entry.id} library={library} meta={meta} />)}
    {has_next && Array.from({ length: pages - 1 }, (_, index) => {
      const page = index + 2;
      const remaining = total - (page - 1) * items.length;
      const placeholders = Math.max(0, Math.min(items.length, remaining));
      return <NextPage key={page} query={query} page={page} last={page === pages}
        meta={meta} placeholders={placeholders} library={library} on_more={more} />;
    })}
  </div>;
}
