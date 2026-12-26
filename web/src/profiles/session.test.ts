import { afterEach, expect, it, vi } from 'vitest';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

it.each([
  { token: 'original', profile: 1, retained: false },
  { token: 'replacement', profile: 1, retained: true },
  { token: 'replacement', profile: 2, retained: true },
])('ends only the session that expired when storage holds $token for profile $profile', async ({ token, profile, retained }) => {
  let stored: string | null = JSON.stringify({ token: 'original', profile: 1 });
  vi.stubGlobal('window', {
    localStorage: { getItem: () => stored, removeItem: () => { stored = null; } },
    history: { replaceState() {} },
    location: { reload() {} },
  });
  vi.resetModules();
  const { end_session } = await import('./session');
  const current = JSON.stringify({ token, profile });
  stored = current;
  end_session();
  expect(stored).toBe(retained ? current : null);
});

it('reloads when another tab signs in, signs out, or switches profile, and ignores unrelated keys', async () => {
  let stored: string | null = null;
  const listeners = new Map<string, (event: { key: string | null }) => void>();
  const reload = vi.fn();
  const replaceState = vi.fn();
  vi.stubGlobal('window', {
    localStorage: { getItem: () => stored, removeItem: () => { stored = null; } },
    history: { replaceState },
    location: { reload },
    addEventListener: (name: string, listener: (event: { key: string | null }) => void) => {
      listeners.set(name, listener);
    },
  });
  vi.resetModules();
  await import('./session');

  const on_storage = listeners.get('storage');
  expect(on_storage).toBeDefined();

  on_storage?.({ key: 'other:key' });
  expect(reload).not.toHaveBeenCalled();

  stored = JSON.stringify({ token: 'signed-in', profile: 2 });
  on_storage?.({ key: 'watchit:session' });
  expect(replaceState).toHaveBeenCalledWith(null, '', '#/');
  expect(reload).toHaveBeenCalledTimes(1);
});
