import { describe, expect, it } from 'vitest';
import { create_responses } from './responses';

describe('browser response cache', () => {
  it('restores a confirmed page synchronously after reload', () => {
    const values = new Map<string, string>();
    const storage = { getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value); } };
    const first = create_responses(storage);
    const page = { items: [{ id: 'tt0133093', title: 'The Matrix' }] };
    first.set('/api/catalog?page=1', page);
    first.flush();

    const reloaded = create_responses(storage);
    expect(reloaded.get('/api/catalog?page=1')).toEqual(page);
  });

  it('keeps each profile’s cached responses apart', () => {
    const values = new Map<string, string>();
    const storage = { getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value); } };
    const dry = create_responses(storage, 1);
    dry.set('/api/library', { entries: { tt0133093: {} } });
    dry.flush();

    expect(create_responses(storage, 2).get('/api/library')).toBeUndefined();
    expect(create_responses(storage, 1).get('/api/library')).toEqual({ entries: { tt0133093: {} } });
  });

  it('keeps recently used views instead of growing without a bound', () => {
    const cache = create_responses();
    for (let page = 1; page <= 32; page++) cache.set(String(page), { page });
    cache.get('1');
    cache.set('33', { page: 33 });
    expect(cache.get('1')).toEqual({ page: 1 });
    expect(cache.get('2')).toBeUndefined();
    expect(cache.get('33')).toEqual({ page: 33 });
  });

  it('drops corrupted or non-object tuples when loading from storage', () => {
    const values = new Map<string, string>();
    values.set(
      'watchit:responses:2:null',
      JSON.stringify([
        ['/api/bad-null', null],
        ['/api/bad-primitive', 42],
        ['', { items: [] }],
        ['not-a-pair'],
        ['/api/good', { items: [{ id: 'tt1' }] }],
      ]),
    );
    const storage = { getItem: (key: string) => values.get(key) ?? null, setItem: (key: string, value: string) => { values.set(key, value); } };
    const cache = create_responses(storage);
    expect(cache.get('/api/bad-null')).toBeUndefined();
    expect(cache.get('/api/bad-primitive')).toBeUndefined();
    expect(cache.get('/api/good')).toEqual({ items: [{ id: 'tt1' }] });
  });

  it('prunes stale keys and older entries on quota error during flush', () => {
    const values = new Map<string, string>([
      ['watchit:responses:1:null', 'stale-data'],
      ['other:key', 'keep'],
    ]);
    const max_chars = 80;
    const storage = {
      get length() { return values.size; },
      key(index: number) { return [...values.keys()][index] ?? null; },
      getItem(key: string) { return values.get(key) ?? null; },
      removeItem(key: string) { values.delete(key); },
      setItem(key: string, value: string) {
        const total = [...values.entries()]
          .filter(([existing]) => existing !== key)
          .reduce((sum, [, entry]) => sum + entry.length, 0) + value.length;
        if (total > max_chars) throw new DOMException('Quota exceeded', 'QuotaExceededError');
        values.set(key, value);
      },
    };
    const cache = create_responses(storage);
    cache.set('/api/old', { data: 'x'.repeat(40) });
    cache.set('/api/new', { ok: true });
    cache.flush();

    expect(values.has('watchit:responses:1:null')).toBe(false);
    expect(values.get('other:key')).toBe('keep');
    const reloaded = create_responses(storage);
    expect(reloaded.get('/api/old')).toBeUndefined();
    expect(reloaded.get('/api/new')).toEqual({ ok: true });
  });
});
