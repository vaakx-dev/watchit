import { ChevronRight, Search, X } from 'lucide-react';
import { use_has_update } from './about/updater_store';
import { GROUPS, type SettingsContext } from './sections';

interface SectionNavProps {
  current: string;
  query: string;
  context: SettingsContext;
  on_query: (query: string) => void;
  on_select_section: () => void;
}

export function SectionNav({ current, query, context, on_query, on_select_section }: SectionNavProps) {
  const has_update = use_has_update();
  return <div className="settings-rail-body">
    <div className="settings-search">
      <Search className="settings-search-icon" aria-hidden="true" />
      <input
        type="search"
        value={query}
        placeholder="Search settings"
        aria-label="Search settings"
        onChange={event => on_query(event.target.value)}
        onKeyDown={event => {
          if (event.key === 'Escape' && query) {
            event.preventDefault();
            event.stopPropagation();
            on_query('');
          }
        }}
      />
      {query && <button type="button" className="settings-search-clear" aria-label="Clear search" onClick={() => on_query('')}>
        <X aria-hidden="true" />
      </button>}
    </div>
    <nav className="settings-nav" aria-label="Settings sections">
      {GROUPS.map((group, index) => <div key={group.label} className="settings-nav-group">
        {index > 0 && <div className="rail-divider" aria-hidden="true" />}
        <h2>{group.label}</h2>
        <ul>
          {group.sections.map(section => <li key={section.id}>
            <a
              href={`#/settings/${section.id}`}
              aria-current={!query && section.id === current ? 'page' : undefined}
              onClick={on_select_section}>
              <section.icon className="settings-nav-icon" aria-hidden="true" />
              <span className="settings-nav-text">
                <span className="settings-nav-label">{section.label}</span>
                <span className="settings-nav-summary">{section.summary(context)}</span>
              </span>
              {section.id === 'about' && has_update && <span className="settings-nav-badge">Update</span>}
              <ChevronRight className="settings-nav-open" aria-hidden="true" />
            </a>
          </li>)}
        </ul>
      </div>)}
    </nav>
  </div>;
}
