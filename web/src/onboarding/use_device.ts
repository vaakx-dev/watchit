import { useEffect, useState } from 'react';
import type { DeviceKind } from '../playback/player/layout/types';

const MOBILE_QUERY = '(max-width: 759px)';

function read_mobile(): boolean {
  if (typeof window === 'undefined') return false;
  if (typeof window.matchMedia === 'function') return window.matchMedia(MOBILE_QUERY).matches;
  return window.innerWidth < 760;
}

export function use_device_kind(): DeviceKind {
  const [mobile, set_mobile] = useState(read_mobile);

  useEffect(() => {
    if (typeof window.matchMedia !== 'function') {
      const on_resize = () => set_mobile(window.innerWidth < 760);
      window.addEventListener('resize', on_resize);
      return () => window.removeEventListener('resize', on_resize);
    }
    const query = window.matchMedia(MOBILE_QUERY);
    const on_change = (event: MediaQueryListEvent) => set_mobile(event.matches);
    set_mobile(query.matches);
    query.addEventListener('change', on_change);
    return () => query.removeEventListener('change', on_change);
  }, []);

  return mobile ? 'mobile' : 'desktop';
}
