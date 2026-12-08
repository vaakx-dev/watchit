import type { ReactNode } from 'react';
import { SettingsSearchContext, use_settings_search } from '../search';

export function SettingGroup({ title, intro, children }: { title?: string; intro?: string; children: ReactNode }) {
  const search = use_settings_search();
  return <SettingsSearchContext.Provider value={{ ...search, group_title: title ?? '' }}>
    <div className="setting-group">
      {title && <h2>{title}</h2>}
      {intro && !search.query && <p className="settings-intro">{intro}</p>}
      <div className="setting-rows">{children}</div>
    </div>
  </SettingsSearchContext.Provider>;
}
