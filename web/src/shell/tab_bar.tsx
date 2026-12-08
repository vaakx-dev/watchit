import { section, type Route } from '../navigation/route';
import { DISCOVER, DOWNLOADS, MINE, SEARCH, TONIGHT } from './destinations';

const TABS = [TONIGHT, DISCOVER, SEARCH, MINE, DOWNLOADS];

function tab_active(route: Route, view: Route['view']): boolean {
  const current = section(route);
  if (view === 'mine') return current === 'mine' || current === 'rankings';
  return current === view;
}

export function TabBar({ route }: { route: Route }) {
  return <nav className="tab-bar" aria-label="Main navigation">
    {TABS.map(item => <a key={item.view} href={item.href}
      aria-current={tab_active(route, item.view) ? 'page' : undefined}><item.icon /><span>{item.label}</span></a>)}
  </nav>;
}
