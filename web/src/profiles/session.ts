import { read_storage, remove_storage, write_storage } from '../platform/storage';
import type { ProfileSession } from './types';

const KEY = 'watchit:session';

type StoredSession = { token: string; profile: number };

function stored_value(): unknown {
  try { return JSON.parse(read_storage(KEY) ?? 'null'); }
  catch { return null; }
}

function stored_session(): StoredSession | null {
  const value = stored_value();
  if (!value || typeof value !== 'object' || !('token' in value) || typeof value.token !== 'string') return null;
  if (!('profile' in value) || typeof value.profile !== 'number') return null;
  return { token: value.token, profile: value.profile };
}

function reload_home() {
  window.history.replaceState(null, '', '#/');
  window.location.reload();
}

export const active_session = stored_session();

function same_session(first: StoredSession | null, second: StoredSession | null): boolean {
  return first?.token === second?.token && first?.profile === second?.profile;
}

if (typeof window !== 'undefined' && typeof window.addEventListener === 'function') {
  window.addEventListener('storage', event => {
    if (event.key !== null && event.key !== KEY) return;
    if (!same_session(active_session, stored_session())) reload_home();
  });
}

export function start_session({ token, profile }: ProfileSession) {
  write_storage(KEY, JSON.stringify({ token, profile: profile.id }));
  reload_home();
}

export function end_session() {
  if (stored_session()?.token === active_session?.token) remove_storage(KEY);
  reload_home();
}
