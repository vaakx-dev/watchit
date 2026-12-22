import { describe, expect, it } from 'vitest';
import { complete_onboarding, is_onboarding_pending, mark_onboarding_pending } from './state';

function memory_storage() {
  const map = new Map<string, string>();
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, value: string) => { map.set(key, value); },
    removeItem: (key: string) => { map.delete(key); },
  };
}

describe('onboarding pending state', () => {
  it('treats existing profiles that were never marked as not pending', () => {
    const storage = memory_storage();
    expect(is_onboarding_pending(1, storage)).toBe(false);
    expect(is_onboarding_pending(42, storage)).toBe(false);
  });

  it('tracks pending state per profile and clears it once completed', () => {
    const storage = memory_storage();
    mark_onboarding_pending(7, storage);
    mark_onboarding_pending(9, storage);
    mark_onboarding_pending(7, storage);

    expect(is_onboarding_pending(7, storage)).toBe(true);
    expect(is_onboarding_pending(9, storage)).toBe(true);
    expect(is_onboarding_pending(1, storage)).toBe(false);

    complete_onboarding(7, storage);
    expect(is_onboarding_pending(7, storage)).toBe(false);
    expect(is_onboarding_pending(9, storage)).toBe(true);

    complete_onboarding(9, storage);
    expect(is_onboarding_pending(9, storage)).toBe(false);
  });

  it('recovers safely from malformed storage data', () => {
    const storage = memory_storage();
    storage.setItem('watchit:onboarding:pending', '{not-json');
    expect(is_onboarding_pending(1, storage)).toBe(false);

    mark_onboarding_pending(3, storage);
    expect(is_onboarding_pending(3, storage)).toBe(true);
  });
});
