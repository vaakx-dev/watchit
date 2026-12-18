import { useEffect, useSyncExternalStore } from 'react';
import { error_message } from '../catalog/client';
import { list_transfers } from './api';
import { read_events } from './event_stream';
import type { Disk, ReadyEvent, SpeedStatus, Transfer } from './types';

type TransferSnapshot = { transfers: Transfer[]; disks: Disk[]; speed: SpeedStatus | null; live: boolean; error: string | null };

const RECONNECT_MS = 1500;
const MAX_REFRESH_RETRY_MS = 30000;
const DISK_REFRESH_MS = 10000;

const deleting = new Set<string>();
let transfers: Transfer[] = [];
let snapshot: TransferSnapshot = { transfers: [], disks: [], speed: null, live: false, error: null };
let downloaded_ids: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();
const ready_listeners = new Set<(event: ReadyEvent) => void>();
let disk_watchers = 0;
let stop: (() => void) | null = null;
let stop_disk_polling: (() => void) | null = null;

function series_id(title_id: string): string {
  return title_id.split(':')[0] ?? title_id;
}

function is_downloaded_transfer(transfer: Transfer): boolean {
  if (transfer.kind !== 'download') return false;
  return transfer.state === 'completed' || transfer.state === 'seeding' || transfer.progress >= 1 || transfer.readiness.state === 'ready';
}

export function downloaded_title_ids(items: readonly Transfer[]): Set<string> {
  const ids = new Set<string>();
  for (const transfer of items) {
    if (!is_downloaded_transfer(transfer)) continue;
    if (transfer.title_id) {
      ids.add(transfer.title_id);
      ids.add(series_id(transfer.title_id));
    }
    for (const file of transfer.files) {
      if (file.title_id) {
        ids.add(file.title_id);
        ids.add(series_id(file.title_id));
      }
    }
  }
  return ids;
}

function sets_equal(left: ReadonlySet<string>, right: ReadonlySet<string>): boolean {
  if (left.size !== right.size) return false;
  for (const value of left) {
    if (!right.has(value)) return false;
  }
  return true;
}

function disks_equal(left: readonly Disk[], right: readonly Disk[]): boolean {
  if (left.length !== right.length) return false;
  for (let index = 0; index < left.length; index += 1) {
    const a = left[index];
    const b = right[index];
    if (!a || !b || a.root !== b.root || a.used_bytes !== b.used_bytes || a.budget_bytes !== b.budget_bytes || a.free_bytes !== b.free_bytes) return false;
  }
  return true;
}

function speed_equal(left: SpeedStatus | null, right: SpeedStatus | null): boolean {
  if (left === right) return true;
  if (!left || !right) return false;
  return left.mode === right.mode
    && left.alternative === right.alternative
    && left.download_bps_limit === right.download_bps_limit
    && left.upload_bps_limit === right.upload_bps_limit;
}

function publish(next: Partial<TransferSnapshot>, rebuild_transfers = false) {
  const replace_transfers = next.transfers !== undefined;
  if (replace_transfers) transfers = next.transfers!;
  const visible_transfers = replace_transfers || rebuild_transfers
    ? (deleting.size ? transfers.filter(item => !deleting.has(item.id)) : transfers)
    : snapshot.transfers;

  const next_disks = next.disks !== undefined && !disks_equal(snapshot.disks, next.disks) ? next.disks : snapshot.disks;
  const next_speed = next.speed !== undefined && !speed_equal(snapshot.speed, next.speed) ? next.speed : snapshot.speed;
  const next_live = next.live !== undefined ? next.live : snapshot.live;
  const next_error = next.error !== undefined ? next.error : snapshot.error;

  const transfers_changed = visible_transfers !== snapshot.transfers;
  if (
    !transfers_changed
    && next_disks === snapshot.disks
    && next_speed === snapshot.speed
    && next_live === snapshot.live
    && next_error === snapshot.error
  ) return;

  if (transfers_changed) {
    const next_downloaded = downloaded_title_ids(visible_transfers);
    if (!sets_equal(downloaded_ids, next_downloaded)) downloaded_ids = next_downloaded;
  }

  snapshot = {
    transfers: visible_transfers,
    disks: next_disks,
    speed: next_speed,
    live: next_live,
    error: next_error,
  };
  for (const listener of listeners) listener();
}

export function hide_for_deletion(items: readonly Transfer[]) {
  const ids = items.map(item => item.id).filter(id => !deleting.has(id));
  if (!ids.length) return ids;
  for (const id of ids) deleting.add(id);
  publish({}, true);
  return ids;
}

export function finish_deletion(ids: readonly string[]) {
  let changed = false;
  for (const id of ids) {
    if (deleting.delete(id)) changed = true;
  }
  if (changed) publish({}, true);
}

export function upsert_transfer(transfer: Transfer) {
  const others = transfers.filter(item => item.id !== transfer.id);
  publish({ transfers: [...others, transfer].sort((a, b) => b.added_at - a.added_at) });
}

function update_speed(speed: SpeedStatus) {
  publish({ speed });
}

export function remove_transfer(id: string) {
  const next = transfers.filter(item => item.id !== id);
  if (next.length !== transfers.length) publish({ transfers: next });
}

let latest_refresh = 0;

async function refresh(signal: AbortSignal) {
  const request = ++latest_refresh;
  const before = new Map(transfers.map(transfer => [transfer.id, transfer]));
  const list = await list_transfers(signal);
  if (signal.aborted || request !== latest_refresh) return;
  const refreshed = new Map(list.transfers.map(transfer => [transfer.id, transfer]));
  for (const transfer of transfers) {
    if (before.get(transfer.id) !== transfer) refreshed.set(transfer.id, transfer);
    before.delete(transfer.id);
  }
  for (const removed of before.keys()) refreshed.delete(removed);
  publish({ transfers: [...refreshed.values()].sort((a, b) => b.added_at - a.added_at), disks: list.disks, speed: list.speed, error: null });
}

function on_event(name: string, data: string, on_resync: () => void) {
  if (name === 'transfer') upsert_transfer(JSON.parse(data) as Transfer);
  if (name === 'ready') for (const listener of ready_listeners) listener(JSON.parse(data) as ReadyEvent);
  if (name === 'removed') remove_transfer((JSON.parse(data) as { id: string }).id);
  if (name === 'speed') update_speed(JSON.parse(data) as SpeedStatus);
  if (name === 'resync') on_resync();
}

function connect() {
  const controller = new AbortController();
  const { signal } = controller;
  let retry = 0;
  let refresh_retry = 0;
  let refresh_attempt = 0;

  const sync_snapshot = () => {
    window.clearTimeout(refresh_retry);
    refresh_retry = 0;
    refresh(signal)
      .then(() => {
        if (!signal.aborted) refresh_attempt = 0;
      })
      .catch(cause => {
        if (signal.aborted) return;
        publish({ error: error_message(cause) });
        const delay = Math.min(RECONNECT_MS * 2 ** refresh_attempt, MAX_REFRESH_RETRY_MS);
        refresh_attempt += 1;
        refresh_retry = window.setTimeout(sync_snapshot, delay);
      });
  };

  const open = () => {
    read_events('/api/transfers/events', () => {
      publish({ live: true });
      sync_snapshot();
    }, event => on_event(event.name, event.data, sync_snapshot), signal)
      .catch(cause => { if (!signal.aborted) publish({ error: error_message(cause) }); })
      .finally(() => {
        if (signal.aborted) return;
        publish({ live: false });
        retry = window.setTimeout(open, RECONNECT_MS);
      });
  };
  open();
  const on_visibility = () => {
    if (!document.hidden) sync_snapshot();
  };
  document.addEventListener('visibilitychange', on_visibility);

  return () => {
    controller.abort();
    window.clearTimeout(retry);
    window.clearTimeout(refresh_retry);
    document.removeEventListener('visibilitychange', on_visibility);
    publish({ live: false });
  };
}

function sync_connection() {
  const active = listeners.size > 0 || ready_listeners.size > 0 || disk_watchers > 0;
  if (active) {
    stop ??= connect();
    return;
  }
  if (!stop) return;
  stop();
  stop = null;
}

function start_disk_polling() {
  const controller = new AbortController();
  const { signal } = controller;
  const timer = window.setInterval(() => {
    if (!document.hidden) refresh(signal).catch(() => undefined);
  }, DISK_REFRESH_MS);
  return () => {
    controller.abort();
    window.clearInterval(timer);
  };
}

function subscribe_disk_polling() {
  const already_connected = stop !== null;
  disk_watchers += 1;
  sync_connection();
  if (disk_watchers === 1) {
    stop_disk_polling = start_disk_polling();
    if (already_connected && !document.hidden) void refresh_transfers();
  }
  return () => {
    disk_watchers -= 1;
    if (disk_watchers === 0 && stop_disk_polling) {
      stop_disk_polling();
      stop_disk_polling = null;
    }
    sync_connection();
  };
}

export function on_ready_event(listener: (event: ReadyEvent) => void) {
  ready_listeners.add(listener);
  sync_connection();
  return () => {
    ready_listeners.delete(listener);
    sync_connection();
  };
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  sync_connection();
  return () => {
    listeners.delete(listener);
    sync_connection();
  };
}

function noop_subscribe() {
  return () => undefined;
}

function get_snapshot() {
  return snapshot;
}

function get_downloaded_ids() {
  return downloaded_ids;
}

function get_has_downloaded_titles() {
  return downloaded_ids.size > 0;
}

function get_null() {
  return null;
}

export function refresh_transfers(): Promise<void> {
  const controller = new AbortController();
  return refresh(controller.signal).catch(() => undefined);
}

export function use_transfers() {
  return useSyncExternalStore(subscribe, get_snapshot);
}

export function use_disk_polling() {
  useEffect(subscribe_disk_polling, []);
}

export function use_transfer_selector<T>(select: (state: TransferSnapshot) => T): T {
  return useSyncExternalStore(subscribe, () => select(snapshot));
}

export function use_downloaded_title_ids(enabled = true): ReadonlySet<string> | null {
  return useSyncExternalStore(enabled ? subscribe : noop_subscribe, enabled ? get_downloaded_ids : get_null);
}

export function use_has_downloaded_titles(): boolean {
  return useSyncExternalStore(subscribe, get_has_downloaded_titles);
}

function matches_title(transfer: Transfer, title_id: string): boolean {
  return transfer.title_id === title_id || transfer.files.some(file => file.title_id === title_id);
}

export function transfers_for(items: readonly Transfer[], title_id: string) {
  return items.filter(transfer => matches_title(transfer, title_id));
}

export function find_transfer_for(
  items: readonly Transfer[],
  title_id: string,
  predicate?: (transfer: Transfer) => boolean,
): Transfer | null {
  for (const transfer of items) {
    if (!matches_title(transfer, title_id)) continue;
    if (!predicate || predicate(transfer)) return transfer;
  }
  return null;
}
