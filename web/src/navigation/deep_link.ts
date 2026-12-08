import { search_route } from './route';

type DeepLinkAction =
  | { kind: 'navigate'; hash: string }
  | { kind: 'resume' }
  | { kind: 'magnet'; uri: string };

function parse_deep_link(raw: string): DeepLinkAction | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  if (/^magnet:/i.test(trimmed)) {
    return { kind: 'magnet', uri: trimmed };
  }
  if (!/^watchit:\/\//i.test(trimmed)) return null;

  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return null;
  }

  const host = parsed.hostname.toLowerCase();
  const path = parsed.pathname.replace(/^\/+/, '');
  const query = parsed.search;

  if (host === 'resume') return { kind: 'resume' };
  if (host === 'search') {
    const q = parsed.searchParams.get('q') ?? '';
    return { kind: 'navigate', hash: search_route(q) };
  }
  if (host === 'downloads') {
    return { kind: 'navigate', hash: path ? `#/downloads/${path}` : '#/downloads' };
  }
  if (!host || host === 'home' || host === 'tonight') {
    return { kind: 'navigate', hash: '#/' };
  }
  const route_path = path ? `/${host}/${path}` : `/${host}`;
  return { kind: 'navigate', hash: `#${route_path}${query}` };
}

export { parse_deep_link, type DeepLinkAction };
