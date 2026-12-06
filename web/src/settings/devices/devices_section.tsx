import { IS_ANDROID_TAURI } from '../../platform/platform';
import { RemoteSettings } from '../../remote/remote_settings';
import { AndroidSync } from '../../sync/android_sync';
import { DesktopPairing } from '../../sync/desktop_pairing';
import { SectionFrame } from '../controls/section_frame';

export function DevicesSection() {
  return <SectionFrame title="Sync & Devices">
    {IS_ANDROID_TAURI ? <AndroidSync /> : <DesktopPairing />}
    <RemoteSettings />
  </SectionFrame>;
}
