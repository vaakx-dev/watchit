import { ExternalLink } from 'lucide-react';
import { use_resource } from '../../catalog/api';
import type { About } from '../../generated/about/About';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import { SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { AppUpdatesCard } from './app_updates_card';
import { PermissionsCard } from './permissions_card';
import './updater.css';

const REPOSITORY = 'https://github.com/vaakx-dev/watchit';

function AboutSection() {
  const { resource } = use_resource<About>('/api/about', { cache: false });
  const version = resource.status === 'ready' ? resource.data.version : '…';
  const has_in_app_updater = IS_DESKTOP || IS_ANDROID_TAURI;

  return <SectionFrame title="About">
    {has_in_app_updater && <AppUpdatesCard fallback_version={version} />}
    {IS_ANDROID_TAURI && <PermissionsCard />}
    <SettingGroup>
      {!has_in_app_updater && <SettingRow label="Version" hint="Updates install through the Watchit app on the PC running the server.">
        <span className="setting-value">Watchit {version}</span>
      </SettingRow>}
      <SettingRow label="Release notes" hint="What changed in each version.">
        <a className="button secondary small" href={`${REPOSITORY}/releases`} target="_blank" rel="noreferrer"><ExternalLink />GitHub</a>
      </SettingRow>
    </SettingGroup>
  </SectionFrame>;
}

export { AboutSection };
