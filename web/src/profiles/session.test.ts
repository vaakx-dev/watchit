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
