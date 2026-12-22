import { useCallback, useSyncExternalStore } from 'react';

const COMPACT_QUERY = '(max-width: 760px)';

function has_match_media(): boolean {
  return typeof window !== 'undefined' && typeof window.matchMedia === 'function';
}

function use_media_query(query: string): boolean {
  const subscribe = useCallback((notify: () => void) => {
    if (!has_match_media()) return () => undefined;
    const media = window.matchMedia(query);
    media.addEventListener('change', notify);
    return () => media.removeEventListener('change', notify);
  }, [query]);
  const get_snapshot = useCallback(
    () => (has_match_media() ? window.matchMedia(query).matches : false),
    [query],
  );
  return useSyncExternalStore(subscribe, get_snapshot, () => false);
}

export {
  COMPACT_QUERY,
  use_media_query,
};
