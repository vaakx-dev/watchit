import type { ReactNode } from 'react';
import { matches_settings_query, use_settings_search } from '../search';

type Props = { id?: string; label: string; hint?: ReactNode; error?: string; wide?: boolean; keywords?: string; children: ReactNode };

export function SettingRow({ id, label, hint, error, wide = false, keywords, children }: Props) {
  const search = use_settings_search();
  if (search.query) {
    const hint_text = typeof hint === 'string' ? hint : '';
    const haystack = [search.section_title, search.section_keywords, search.group_title, label, hint_text, keywords ?? ''].join(' ');
    if (!matches_settings_query(haystack, search.query)) return null;
  }
  const hint_id = id ? `${id}-hint` : undefined;
  if (id && !wide) {
    return <label className="setting-row setting-row-clickable" htmlFor={id}>
      <div className="setting-text">
        <span className="setting-label">{label}</span>
        {(error || hint) && <p id={hint_id} className="setting-hint" data-invalid={error ? true : undefined}>{error || hint}</p>}
      </div>
      <div className="setting-control">{children}</div>
    </label>;
  }
  return <div className="setting-row" data-wide={wide || undefined}>
    <div className="setting-text">
      {id ? <label htmlFor={id}>{label}</label> : <span className="setting-label">{label}</span>}
      {(error || hint) && <p id={hint_id} className="setting-hint" data-invalid={error ? true : undefined}>{error || hint}</p>}
    </div>
    <div className="setting-control">{children}</div>
  </div>;
}
