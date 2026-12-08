export function LibraryTabs({ active }: { active: 'mine' | 'rankings' }) {
  return <nav className="library-tabs" aria-label="Library sections">
    <a href="#/mine" aria-current={active === 'mine' ? 'page' : undefined}>My shows</a>
    <a href="#/rankings" aria-current={active === 'rankings' ? 'page' : undefined}>Rankings</a>
  </nav>;
}
