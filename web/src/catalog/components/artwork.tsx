import { useCallback, useState } from 'react';

function hue(text: string) {
  let value = 0;
  for (const char of text) value = (value * 31 + char.charCodeAt(0)) % 360;
  return value;
}

function Fallback({ label }: { label?: string }) {
  if (!label) return <div className="artwork artwork-fallback" />;
  const tint = hue(label);
  return <div className="artwork artwork-fallback titled" style={{ backgroundColor: `hsl(${tint} 24% 18%)`, color: `hsl(${tint} 30% 86%)` }}>
    <span>{label}</span>
  </div>;
}

type Loading = 'visible' | 'nearby' | 'lazy';
const waiting = new WeakMap<Element, (loading: Loading) => void>();
let observer: IntersectionObserver | undefined;

function visible(rect: DOMRectReadOnly) {
  return rect.bottom > 0 && rect.top < innerHeight && rect.right > 0 && rect.left < innerWidth;
}

function observe(frame: HTMLDivElement, ready: (loading: Loading) => void) {
  if (visible(frame.getBoundingClientRect())) return ready('visible');
  observer ??= new IntersectionObserver(entries => {
    for (const { target, isIntersecting, boundingClientRect } of entries) {
      if (!isIntersecting) continue;
      observer?.unobserve(target);
      waiting.get(target)?.(visible(boundingClientRect) ? 'visible' : 'nearby');
      waiting.delete(target);
    }
  }, { scrollMargin: '2500px 1250px' });
  waiting.set(frame, ready);
  observer.observe(frame);
  return () => {
    if (waiting.delete(frame)) observer?.unobserve(frame);
  };
}

const deliveries = new Map<string, string>();
const MAX_DELIVERIES = 512;

function record(entries: PerformanceEntry[]) {
  for (const entry of entries) {
    if (!(entry instanceof PerformanceResourceTiming) || entry.initiatorType !== 'img' || !entry.name.startsWith(location.origin + '/api/images/')) continue;
    const version = entry.serverTiming?.find(metric => metric.name === 'artwork')?.description;
    deliveries.delete(entry.name);
    if (!version) continue;
    deliveries.set(entry.name, version);
    if (deliveries.size > MAX_DELIVERIES) deliveries.delete(deliveries.keys().next().value!);
  }
}

function observe_deliveries() {
  if (typeof PerformanceObserver === 'undefined' || typeof PerformanceResourceTiming === 'undefined') return;
  const observer = new PerformanceObserver(list => record(list.getEntries()));
  observer.observe({ entryTypes: ['resource'] });
  return observer;
}

const resources = observe_deliveries();

function delivered_version(image: HTMLImageElement) {
  if (resources) record(resources.takeRecords());
  return deliveries.get(image.currentSrc) ?? null;
}

function initial_source(src: string) {
  const match = /^(\/api\/images\/[a-f0-9]{64})(?:\?v=(\d+))?$/.exec(src);
  if (!match) return null;
  const [, path, version] = match;
  if (!path || (version && deliveries.get(location.origin + path) !== version)) return null;
  return path;
}

function Image({ src, loading, label }: { src: string; loading: Loading; label?: string }) {
  const [failed, set_failed] = useState<string | null>(null);
  const [initial] = useState(() => initial_source(src));
  const [version, set_version] = useState<string | null>();
  if (failed === src) return <Fallback label={label} />;

  const source = initial && (version === undefined || src === `${initial}?v=${version}`) ? initial : src;
  return <div className="artwork artwork-frame">
    <img className="artwork-image" src={source} alt="" loading={loading === 'lazy' ? 'lazy' : 'eager'}
      fetchPriority={loading === 'visible' ? 'high' : 'auto'} decoding="async" referrerPolicy="no-referrer"
      onLoad={event => { if (initial && source === initial) set_version(delivered_version(event.currentTarget)); }}
      onError={() => { set_failed(source); set_version(null); }} />
  </div>;
}

export function Artwork({ src, eager = false, label }: { src: string; eager?: boolean; label?: string }) {
  const [loading, set_loading] = useState<Loading | null>(() => typeof IntersectionObserver !== 'undefined' && 'scrollMargin' in IntersectionObserver.prototype ? null : 'lazy');
  const pending = useCallback((frame: HTMLDivElement | null) => frame ? observe(frame, set_loading) : undefined, []);
  if (!src) return <Fallback label={label} />;
  const request = eager ? 'visible' : loading;
  if (!request) return <div className="artwork artwork-frame" ref={pending} />;
  return <Image key={src.split('?')[0]} src={src} loading={request} label={label} />;
}
