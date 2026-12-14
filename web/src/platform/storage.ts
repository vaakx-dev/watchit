function storage_of(name: 'localStorage' | 'sessionStorage'): Storage | undefined {
  try {
    if (typeof window !== 'undefined') return window[name];
    const descriptor = Object.getOwnPropertyDescriptor(globalThis, name);
    if (!descriptor || 'get' in descriptor) return undefined;
    return descriptor.value as Storage | undefined;
  } catch {
    return undefined;
  }
}

export function local_storage(): Storage | undefined {
  return storage_of('localStorage');
}

export function session_storage(): Storage | undefined {
  return storage_of('sessionStorage');
}

export function read_storage(key: string, storage: Pick<Storage, 'getItem'> | undefined = local_storage()): string | null {
  try {
    return storage?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

export function write_storage(key: string, value: string, storage: Pick<Storage, 'setItem'> | undefined = local_storage()): void {
  try {
    storage?.setItem(key, value);
  } catch {
    undefined;
  }
}

export function remove_storage(key: string, storage: Pick<Storage, 'removeItem'> | undefined = local_storage()): void {
  try {
    storage?.removeItem(key);
  } catch {
    undefined;
  }
}
