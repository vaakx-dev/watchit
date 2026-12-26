import { describe, expect, it } from 'vitest';
import { detect_region, effective_region, parse_region, region_from_locale } from './regions';

describe('regions', () => {
  it('detects region from locale tags and falls back to US', () => {
    expect(region_from_locale('en-AU')).toBe('AU');
    expect(region_from_locale('en_US')).toBe('US');
    expect(region_from_locale('en-Latn-GB')).toBe('GB');
    expect(region_from_locale('fr')).toBe('FR');
    expect(region_from_locale('en')).toBeNull();
    expect(detect_region(['en', 'en-AU'])).toBe('AU');
    expect(detect_region(['en'])).toBe('US');
  });

  it('stops scanning BCP 47 region subtags at singleton extensions', () => {
    expect(region_from_locale('en-u-ca-gregory')).toBeNull();
    expect(region_from_locale('en-t-de')).toBeNull();
    expect(region_from_locale('fr-x-us')).toBe('FR');
    expect(region_from_locale('en-AU-u-ca-gregory')).toBe('AU');
  });

  it('prefers persisted profile region over detected locale', () => {
    expect(parse_region('au')).toBe('AU');
    expect(parse_region('XX')).toBeNull();
    expect(effective_region('AU', ['en-US'])).toBe('AU');
    expect(effective_region(null, ['en-AU'])).toBe('AU');
    expect(effective_region(undefined, ['en-US'])).toBe('US');
  });
});
