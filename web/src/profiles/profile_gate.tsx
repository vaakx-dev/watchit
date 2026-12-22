import { App, preload_route } from '../app';
import { prefetch_fresh } from '../catalog/client';
import { use_resource } from '../catalog/api';
import { CatalogStatus } from '../catalog/components/status';
import { Brand } from '../shell/brand';
import { framed } from '../title_bar/frame';
import { WindowStrip } from '../title_bar/window_strip';
import { ProfilePicker } from './profile_picker';
import type { Profile, SessionState } from './types';

const PROFILES = '/api/profiles';
const SESSION = '/api/session';

async function preload_profiles() {
  const [profiles, session] = await Promise.all([prefetch_fresh<Profile[]>(PROFILES), prefetch_fresh<SessionState>(SESSION)]);
  if (profiles && session?.profile) preload_route();
}

function ProfileGate() {
  const profiles = use_resource<Profile[]>(PROFILES, { cache: false });
  const session = use_resource<SessionState>(SESSION, { cache: false });
  const failed = [profiles.resource, session.resource].find(resource => resource.status === 'error');

  function refresh() {
    profiles.retry();
    session.retry();
  }

  if (profiles.resource.status === 'ready' && session.resource.status === 'ready' && session.resource.data.profile) {
    return <App key={session.resource.data.profile.id} profile={session.resource.data.profile} profiles={profiles.resource.data} on_profiles_changed={refresh} />;
  }
  return <main className="profile-gate page-gutter">
    {framed && <WindowStrip />}
    <Brand />
    {profiles.resource.status === 'ready' && session.resource.status === 'ready'
      ? <ProfilePicker profiles={profiles.resource.data} current={null} on_changed={refresh} />
      : <CatalogStatus message="Loading profiles." error={failed?.status === 'error' ? failed.error : undefined} retry={refresh} />}
  </main>;
}

export { preload_profiles, ProfileGate };
