import { ExternalLink } from 'lucide-react';
import { use_resource } from '../../catalog/api';
import type { About } from '../../generated/about/About';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import { SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { AndroidUpdateCard } from './android_update_card';
import { UpdateSetting } from './update_setting';

const REPOSITORY = 'https://github.com/vaakx-dev/watchit';

function AboutSection() {
  const { resource } = use_resource<About>('/api/about', { cache: false });
  const version = resource.status === 'ready' ? resource.data.version : '…';
  const version_hint = IS_DESKTOP
    ? undefined
    : IS_ANDROID_TAURI
      ? 'Running Watchit standalone on this device.'
      : 'Updates install through the Watchit app on the PC running the server.';

  return <SectionFrame title="About">
    {IS_ANDROID_TAURI && <AndroidUpdateCard />}
    <SettingGroup>
      <SettingRow label="Version" hint={version_hint}>
        <span className="setting-value">Watchit {version}</span>
      </SettingRow>
      {IS_DESKTOP && <UpdateSetting />}
      <SettingRow label="Release notes" hint="What changed in each version.">
        <a className="button secondary small" href={`${REPOSITORY}/releases`} target="_blank" rel="noreferrer"><ExternalLink />GitHub</a>
      </SettingRow>
    </SettingGroup>
  </SectionFrame>;
}

export { AboutSection };
