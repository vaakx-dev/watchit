import type { ReactNode } from 'react';
import { CatalogStatus } from '../../catalog/components/status';
import { SettingsSearchContext, use_settings_search } from '../search';
import { SaveStatus } from './save_status';
import type { Saving } from './use_saving';

type Props = { title: string; intro?: string; saving?: Saving; children: ReactNode };

export function SectionFrame({ title, intro, saving, children }: Props) {
  const search = use_settings_search();
  return <SettingsSearchContext.Provider value={{ ...search, section_title: title }}>
    <section className="settings-section" aria-label={title}>
      <header className="settings-section-head">
        <h1>{title}</h1>
        {saving && <SaveStatus saving={saving} />}
      </header>
      {intro && !search.query && <p className="settings-intro">{intro}</p>}
      {children}
    </section>
  </SettingsSearchContext.Provider>;
}

export function Loading({ error, retry }: { error: string | null; retry: () => void }) {
  return <CatalogStatus message="Loading settings." error={error ?? undefined} retry={retry} />;
}
