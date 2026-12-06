import type { ReactNode } from 'react';

export function SettingGroup({ title, intro, children }: { title?: string; intro?: string; children: ReactNode }) {
  return <div className="setting-group">
    {title && <h3>{title}</h3>}
    {intro && <p className="settings-intro">{intro}</p>}
    <div className="setting-rows">{children}</div>
  </div>;
}
