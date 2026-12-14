import { read_storage, write_storage } from '../../platform/storage';

const KEY = 'watchit:volume';

export function saved_volume() {
  const value = Number(read_storage(KEY));
  return Number.isFinite(value) && value > 0 && value <= 200 ? value : 100;
}

export function remember_volume(volume: number) {
  if (volume > 0) write_storage(KEY, String(Math.round(volume)));
}
