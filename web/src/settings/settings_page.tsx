import { useEffect, useMemo, useRef, useState } from 'react';
import { ChevronLeft } from 'lucide-react';
import { register_back_handler } from '../navigation/back_handler';
import { matches_settings_query, SettingsSearchContext } from './search';
import { SectionNav } from './section_nav';
import { SECTIONS, type SettingsContext } from './sections';
import './settings.css';

export function SettingsPage({ section, ...context }: SettingsContext & { section: string | null }) {
  const [query, set_query] = useState('');
  const index_scroll = useRef(0);
  const current = SECTIONS.find(item => item.id === section) ?? SECTIONS[0]!;
  const trimmed = query.trim();

  const matching_sections = useMemo(() => {
    if (!trimmed) return [];
    return SECTIONS.filter(item => matches_settings_query(`${item.label} ${item.keywords}`, trimmed));
  }, [trimmed]);

  useEffect(() => {
    if (section === null) {
      window.scrollTo(0, index_scroll.current);
      return;
    }
    return register_back_handler(() => {
      if (window.matchMedia('(max-width: 860px)').matches) {
        window.location.hash = '#/settings';
        return true;
      }
      return false;
    });
  }, [section]);

  function select_section() {
    if (section === null) index_scroll.current = window.scrollY;
    set_query('');
  }

  return <div className="settings" data-picked={section !== null} data-searching={trimmed.length > 0}>
    <aside className="settings-side">
      <h1 className="page-title">Settings</h1>
      <SectionNav current={current.id} query={query} context={context} on_query={set_query} on_select_section={select_section} />
    </aside>
    <div className="settings-content">
      <div className="settings-canvas">
        <a className="settings-back button ghost" href="#/settings" onClick={() => set_query('')}><ChevronLeft />Settings</a>
        {trimmed ? (
          matching_sections.length > 0 ? (
            <div className="settings-search-results">
              {matching_sections.map(item => (
                <SettingsSearchContext.Provider
                  key={item.id}
                  value={{ query: trimmed, section_title: item.label, section_keywords: item.keywords, group_title: '' }}
                >
                  <div className="settings-search-section">
                    {item.render(context)}
                  </div>
                </SettingsSearchContext.Provider>
              ))}
            </div>
          ) : (
            <div className="settings-empty-search" role="status">
              <p>No settings match &ldquo;{trimmed}&rdquo;.</p>
              <p className="setting-hint">Try a shorter or different word, like &ldquo;theme&rdquo;, &ldquo;subtitles&rdquo;, or &ldquo;cache&rdquo;.</p>
              <button type="button" className="button secondary small" onClick={() => set_query('')}>Clear search</button>
            </div>
          )
        ) : (
          <div key={current.id} className="settings-drill">
            {current.render(context)}
          </div>
        )}
      </div>
    </div>
  </div>;
}
