import type { DeviceKind } from '../playback/player/layout/types';
import { use_media_query } from '../ui/use_media_query';

const ONBOARDING_MOBILE_QUERY = '(max-width: 759px)';

function use_device_kind(): DeviceKind {
  return use_media_query(ONBOARDING_MOBILE_QUERY) ? 'mobile' : 'desktop';
}

export {
  ONBOARDING_MOBILE_QUERY,
  use_device_kind,
};
