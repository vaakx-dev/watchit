import { remember, responses } from '../cache/responses';
import { active_session, end_session } from '../profiles/session';
import { SESSION_HEADER } from '../profiles/types';
import type { ApiError } from './types';

type Pending = { operation: Promise<unknown>; controller: AbortController; users: number };
type FreshEntry = { data: unknown; expires_at: number };

const FRESH_TTL_MS = 3000;
const pending = new Map<string, Pending>();
const fresh_pending = new Map<string, Pending>();
const fresh_handoff = new Map<string, FreshEntry>();

export class HttpError extends Error {
  constructor(readonly status: number, message: string, readonly retry_after?: number) { super(message); }
}

export async function request<T>(url: string, options?: RequestInit): Promise<T> {
  const headers = new Headers(options?.headers);
  if (active_session) headers.set(SESSION_HEADER, active_session.token);
  const response = await fetch(url, { ...options, headers });
  if (response.status === 401 && active_session) end_session();
  if (!response.ok) {
    const body = await response.json().catch(() => null) as ApiError | null;
    const retry_after = response.headers.get('Retry-After');
    throw new HttpError(response.status, body?.error || `Request failed (${response.status}).`, retry_after === null ? undefined : Number(retry_after));
  }
  const text = await response.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

export function send<T>(url: string, method: 'POST' | 'PUT' | 'PATCH' | 'DELETE', body?: unknown, options?: RequestInit): Promise<T> {
  const headers = body === undefined ? undefined : { 'Content-Type': 'application/json' };
  return request<T>(url, { ...options, method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
}

function start<T extends object>(url: string): Pending {
  const controller = new AbortController();
  const previous = responses.get(url);
  const entry: Pending = { operation: Promise.resolve(), controller, users: 0 };
  entry.operation = request<T>(url, { signal: controller.signal }).then(data => {
    if (responses.get(url) !== previous) return data;
    if (JSON.stringify(previous) === JSON.stringify(data)) return previous as T;
    remember(url, data);
    return data;
  }).catch((error: unknown) => {
    if (error instanceof HttpError && error.status === 404 && responses.get(url) === previous) responses.delete(url);
    throw error;
  }).finally(() => {
    if (pending.get(url) === entry) pending.delete(url);
  });
  pending.set(url, entry);
  return entry;
}

export function read<T extends object>(url: string, signal?: AbortSignal): Promise<T> {
  const entry = pending.get(url) ?? start<T>(url);
  entry.users++;
  signal?.addEventListener('abort', () => {
    if (--entry.users > 0) return;
    entry.controller.abort();
    if (pending.get(url) === entry) pending.delete(url);
  }, { once: true });
  return entry.operation as Promise<T>;
}

function start_fresh<T extends object>(url: string, handoff: boolean): Pending {
  const controller = new AbortController();
  const entry: Pending = { operation: Promise.resolve(), controller, users: 0 };
  entry.operation = request<T>(url, { signal: controller.signal }).then(data => {
    if (handoff) fresh_handoff.set(url, { data, expires_at: Date.now() + FRESH_TTL_MS });
    return data;
  }).finally(() => {
    if (fresh_pending.get(url) === entry) fresh_pending.delete(url);
  });
  fresh_pending.set(url, entry);
  return entry;
}

export function peek_fresh<T extends object>(url: string): T | undefined {
  const cached = fresh_handoff.get(url);
  if (!cached) return undefined;
  if (Date.now() > cached.expires_at) {
    fresh_handoff.delete(url);
    return undefined;
  }
  return cached.data as T;
}

export function clear_fresh(url: string): void {
  fresh_handoff.delete(url);
}

export function prefetch_fresh<T extends object>(url: string): void {
  if (fresh_pending.has(url) || peek_fresh<T>(url) !== undefined) return;
  const entry = start_fresh<T>(url, true);
  void entry.operation.catch(() => undefined);
}

export function read_fresh<T extends object>(url: string, signal?: AbortSignal): Promise<T> {
  const cached = peek_fresh<T>(url);
  if (cached !== undefined) return Promise.resolve(cached);
  const entry = fresh_pending.get(url) ?? start_fresh<T>(url, false);
  entry.users++;
  signal?.addEventListener('abort', () => {
    if (--entry.users > 0) return;
    entry.controller.abort();
    if (fresh_pending.get(url) === entry) fresh_pending.delete(url);
  }, { once: true });
  return entry.operation as Promise<T>;
}

export function error_message(cause: unknown, fallback = 'The server did not respond.') {
  return cause instanceof Error ? cause.message : fallback;
}
