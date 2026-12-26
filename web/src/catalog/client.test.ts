import { afterEach, describe, expect, it, vi } from 'vitest';
import { remember, responses } from '../cache/responses';
import { clear_fresh, HttpError, prefetch_fresh, preload_page, read, read_fresh, request } from './client';
import { notify_region_changed } from '../region/regions';

afterEach(() => vi.unstubAllGlobals());

describe('shared catalog reads', () => {
  it('shares an in-flight request and caches its result', async () => {
    const data = { items: [{ id: 'tt0133093' }] };
    const fetcher = vi.fn(async () => new Response(JSON.stringify(data)));
    vi.stubGlobal('fetch', fetcher);
    const first = read('/api/catalog?test=dedup');
    const second = read('/api/catalog?test=dedup');
    expect(first).toBe(second);
    expect(fetcher).toHaveBeenCalledTimes(1);
    await expect(first).resolves.toEqual(data);
    expect(responses.get('/api/catalog?test=dedup')).toEqual(data);
  });

  it('does not let a slow read replace a newer confirmed save in the reload cache', async () => {
    let complete!: (response: Response) => void;
    vi.stubGlobal('fetch', vi.fn(() => new Promise<Response>(resolve => { complete = resolve; })));
    const url = '/api/library?test=ordering';
    remember(url, { rating: 1 });
    const reading = read(url);
    remember(url, { rating: 5 });
    complete(new Response(JSON.stringify({ rating: 1 })));
    await reading;
    expect(responses.get(url)).toEqual({ rating: 5 });
  });

  it('returns the cached object when the payload is unchanged', async () => {
    const url = '/api/catalog?test=unchanged';
    const cached = { items: [{ id: 'tt0133093' }] };
    remember(url, cached);
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify(cached))));
    await expect(read(url)).resolves.toBe(cached);
  });

  it('aborts a shared request only after every reader has left', () => {
    const signals: AbortSignal[] = [];
    vi.stubGlobal('fetch', vi.fn((_url: string, options: RequestInit) => {
      signals.push(options.signal!);
      return new Promise<Response>(() => {});
    }));
    const first = new AbortController();
    const second = new AbortController();
    void read('/api/catalog?test=abort', first.signal);
    void read('/api/catalog?test=abort', second.signal);
    first.abort();
    expect(signals[0]?.aborted).toBe(false);
    second.abort();
    expect(signals[0]?.aborted).toBe(true);
  });

  it('starts a fresh request for a reader that arrives after an abandoned one', async () => {
    const data = { items: [{ id: 'tt0944947:1:1' }] };
    vi.stubGlobal('fetch', vi.fn((_url: string, options: RequestInit) => new Promise<Response>((resolve, reject) => {
      if (options.signal?.aborted) {
        reject(new DOMException('Aborted', 'AbortError'));
        return;
      }
      let settled = false;
      options.signal?.addEventListener('abort', () => {
        settled = true;
        reject(new DOMException('Aborted', 'AbortError'));
      });
      queueMicrotask(() => {
        if (!settled) resolve(new Response(JSON.stringify(data)));
      });
    })));
    const url = '/api/titles/tt0944947/episodes?test=remount';
    const first = new AbortController();
    const abandoned = read(url, first.signal);
    first.abort();
    await expect(abandoned).rejects.toThrow('Aborted');
    await expect(read(url, new AbortController().signal)).resolves.toEqual(data);
  });

  it('uses a completed page preload once, then refreshes from the server', async () => {
    const url = '/api/catalog?test=first-page';
    let revision = 1;
    vi.stubGlobal('fetch', async () => Response.json({ revision }));
    preload_page(url);
    await vi.waitFor(() => expect(responses.get(url)).toEqual({ revision: 1 }));
    revision = 2;
    await expect(read(url)).resolves.toEqual({ revision: 1 });
    await expect(read(url)).resolves.toEqual({ revision: 2 });
  });

  it.each([
    { url: '/api/session', preload: prefetch_fresh, load: read_fresh },
    { url: '/api/catalog?test=preload-remount', preload: preload_page, load: read },
  ])('keeps the preload alive through subscriber cleanup for $url', async ({ url, preload, load }) => {
    let revision = 0;
    vi.stubGlobal('fetch', async () => Response.json({ revision: ++revision }));
    const first = new AbortController();
    preload(url);
    const abandoned = load(url, first.signal);
    first.abort();
    const joined = load(url);
    await expect(joined).resolves.toEqual({ revision: 1 });
    await expect(abandoned).resolves.toEqual({ revision: 1 });
    await expect(load(url)).resolves.toEqual({ revision: 2 });
  });

  it('hands a completed fresh preload to one reader, then checks the session again', async () => {
    const url = '/api/session?test=sign-out';
    let profile: { id: number } | null = { id: 4 };
    vi.stubGlobal('fetch', async () => Response.json({ profile }));
    await prefetch_fresh(url);
    profile = null;
    await expect(read_fresh(url)).resolves.toEqual({ profile: { id: 4 } });
    await expect(read_fresh(url)).resolves.toEqual({ profile: null });
  });

  it('does not restore an invalidated session from a late preload', async () => {
    const url = '/api/session?test=invalidated';
    let profile: { id: number } | null = { id: 4 };
    vi.stubGlobal('fetch', async () => Response.json({ profile }));
    const loading = prefetch_fresh(url);
    clear_fresh(url);
    profile = null;
    await loading;
    await expect(read_fresh(url)).resolves.toEqual({ profile: null });
  });

  it('keeps serving a remaining reader when another reader leaves', async () => {
    const data = { items: [] };
    let complete!: (response: Response) => void;
    vi.stubGlobal('fetch', vi.fn(() => new Promise<Response>(resolve => { complete = resolve; })));
    const url = '/api/titles/tt0944947/episodes?test=shared';
    const leaving = new AbortController();
    void read(url, leaving.signal).catch(() => undefined);
    const staying = read(url, new AbortController().signal);
    leaving.abort();
    complete(new Response(JSON.stringify(data)));
    await expect(staying).resolves.toEqual(data);
  });

  it('does not cache an in-flight cold fetch after region changes', async () => {
    let complete!: (response: Response) => void;
    vi.stubGlobal('fetch', vi.fn(() => new Promise<Response>(resolve => { complete = resolve; })));
    const url = '/api/catalog?test=region-cold';
    responses.clear();
    const reading = read(url);
    notify_region_changed();
    complete(new Response(JSON.stringify({ items: [{ id: 'stale-region' }] })));
    await reading;
    expect(responses.get(url)).toBeUndefined();
  });

  it('wraps invalid JSON responses in a friendly HttpError', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('<html>bad gateway</html>', { status: 200 })));
    await expect(request('/api/catalog?test=bad-json')).rejects.toMatchObject({
      name: 'Error',
      status: 200,
      message: 'The server returned an unreadable response.',
    });
    await expect(request('/api/catalog?test=bad-json')).rejects.toBeInstanceOf(HttpError);
  });
});
