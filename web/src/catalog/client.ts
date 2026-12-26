import { remember, responses } from '../cache/responses';
import { active_session, end_session } from '../profiles/session';
import { SESSION_HEADER } from '../profiles/types';
import type { ApiError } from './types';

interface Pending {
  operation: Promise<unknown>;
  controller: AbortController;
  users: number;
  preloaded: boolean;
}

interface Handoff {
  data: unknown;
  expires_at: number;
}

const FRESH_TTL_MS = 3000;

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
  if (!text) return undefined as T;
  try {
    return JSON.parse(text) as T;
  } catch {
    throw new HttpError(response.status, 'The server returned an unreadable response.');
  }
}

export function send<T>(url: string, method: 'POST' | 'PUT' | 'PATCH' | 'DELETE', body?: unknown, options?: RequestInit): Promise<T> {
  const headers = body === undefined ? undefined : { 'Content-Type': 'application/json' };
  return request<T>(url, { ...options, method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
}

async function refresh<T extends object>(url: string, signal: AbortSignal) {
  const generation = responses.generation();
  const previous = responses.get<T>(url);
  try {
    const data = await request<T>(url, { signal });
    if (signal.aborted || responses.generation() !== generation || responses.get(url) !== previous) return data;
    if (previous !== undefined && JSON.stringify(previous) === JSON.stringify(data)) return previous;
    remember(url, data);
    return data;
  } catch (error) {
    if (!signal.aborted && responses.generation() === generation && error instanceof HttpError && error.status === 404 && responses.get(url) === previous) responses.delete(url);
    throw error;
  }
}

class Reads {
  private pending = new Map<string, Pending>();
  private handoffs = new Map<string, Handoff>();
  private generation = 0;

  constructor(private load: (url: string, signal: AbortSignal) => Promise<unknown>) {}

  private start(url: string) {
    const existing = this.pending.get(url);
    if (existing) return existing;
    const generation = this.generation;
    const controller = new AbortController();
    const entry: Pending = { controller, users: 0, preloaded: false, operation: this.load(url, controller.signal) };
    entry.operation = entry.operation.then(data => {
      if (this.generation === generation && entry.preloaded && !entry.users) this.handoffs.set(url, { data, expires_at: Date.now() + FRESH_TTL_MS });
      return data;
    }).finally(() => {
      if (this.pending.get(url) === entry) this.pending.delete(url);
    });
    this.pending.set(url, entry);
    return entry;
  }

  peek<T extends object>(url: string): T | undefined {
    const handoff = this.handoffs.get(url);
    if (!handoff) return undefined;
    if (Date.now() <= handoff.expires_at) return handoff.data as T;
    this.handoffs.delete(url);
    return undefined;
  }

  clear(url: string) {
    this.handoffs.delete(url);
    const entry = this.pending.get(url);
    if (!entry) return;
    this.pending.delete(url);
    entry.preloaded = false;
    if (!entry.users) entry.controller.abort();
  }

  clear_all() {
    this.generation += 1;
    this.handoffs.clear();
    for (const [url, entry] of this.pending) {
      this.pending.delete(url);
      entry.preloaded = false;
      if (!entry.users) entry.controller.abort();
    }
  }

  async preload<T extends object>(url: string) {
    const cached = this.peek<T>(url);
    if (cached !== undefined) return cached;
    const entry = this.start(url);
    entry.preloaded = true;
    const data = await entry.operation.catch(() => undefined);
    return entry.preloaded ? data as T | undefined : undefined;
  }

  read<T extends object>(url: string, signal?: AbortSignal): Promise<T> {
    const cached = this.peek<T>(url);
    if (cached !== undefined) {
      const handoff = this.handoffs.get(url);
      queueMicrotask(() => {
        if (!signal?.aborted && this.handoffs.get(url) === handoff) this.handoffs.delete(url);
      });
      return Promise.resolve(cached);
    }
    const entry = this.start(url);
    entry.users++;
    signal?.addEventListener('abort', () => {
      if (--entry.users || entry.preloaded) return;
      entry.controller.abort();
      if (this.pending.get(url) === entry) this.pending.delete(url);
    }, { once: true });
    return entry.operation as Promise<T>;
  }
}

const pages = new Reads(refresh);
const fresh = new Reads((url, signal) => request(url, { signal }));

export function preload_page(url: string) {
  void pages.preload(url);
}

export function read<T extends object>(url: string, signal?: AbortSignal) {
  const cached = pages.peek(url);
  if (cached !== undefined && responses.get(url) !== cached) pages.clear(url);
  return pages.read<T>(url, signal);
}

export const peek_fresh = fresh.peek.bind(fresh);
export const clear_fresh = fresh.clear.bind(fresh);
export const prefetch_fresh = fresh.preload.bind(fresh);
export const read_fresh = fresh.read.bind(fresh);

export function clear_all_caches() {
  pages.clear_all();
  fresh.clear_all();
}

export function error_message(cause: unknown, fallback = 'The server did not respond.') {
  return cause instanceof Error ? cause.message : fallback;
}
