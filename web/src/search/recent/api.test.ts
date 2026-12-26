import { afterEach, describe, expect, it, vi } from 'vitest';
import { forget_search, recent_search_version, recent_searches, set_recent_searches } from './api';

afterEach(() => {
  vi.unstubAllGlobals();
  set_recent_searches([]);
});

describe('recent searches api', () => {
  it('deletes dot queries via query string and ignores out-of-order responses', async () => {
    const requests: { url: string; method?: string; resolve: (response: Response) => void }[] = [];
    vi.stubGlobal('fetch', vi.fn((url: string, options?: RequestInit) => new Promise<Response>(resolve => {
      requests.push({ url, method: options?.method, resolve });
    })));

    set_recent_searches(['..', '.', 'matrix']);
    const stale_token = recent_search_version();

    const first = forget_search('..');
    const second = forget_search('.');

    expect(requests[0]?.url).toBe('/api/searches?query=..');
    expect(requests[0]?.method).toBe('DELETE');
    expect(requests[1]?.url).toBe('/api/searches?query=.');
    expect(requests[1]?.method).toBe('DELETE');
    expect(recent_searches()).toEqual(['matrix']);

    set_recent_searches(['..', '.', 'matrix'], stale_token);
    expect(recent_searches()).toEqual(['matrix']);

    requests[1]!.resolve(new Response(JSON.stringify({ searches: ['matrix'] })));
    await second;
    expect(recent_searches()).toEqual(['matrix']);

    requests[0]!.resolve(new Response(JSON.stringify({ searches: ['.', 'matrix'] })));
    await first;
    expect(recent_searches()).toEqual(['matrix']);
  });
});
