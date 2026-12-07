import { ChevronRight } from 'lucide-react';
import { use_has_update } from './about/updater_store';
import { GROUPS } from './sections';

export function SectionNav({ current }: { current: string }) {
  const has_update = use_has_update();
  return <nav className="settings-nav" aria-label="Settings sections">
    {GROUPS.map(group => <div key={group.label} className="settings-nav-group">
      <h2>{group.label}</h2>
      <ul>
        {group.sections.map(section => <li key={section.id}>
          <a href={`#/settings/${section.id}`} aria-current={section.id === current ? 'page' : undefined}>
            <section.icon />{section.label}
            {section.id === 'about' && has_update && <span className="nav-update-dot" aria-label="Update available" />}
            <ChevronRight className="settings-nav-open" />
          </a>
        </li>)}
      </ul>
    </div>)}
  </nav>;
}
