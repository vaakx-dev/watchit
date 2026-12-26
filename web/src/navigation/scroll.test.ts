import { describe, expect, it } from 'vitest';
import { compute_anchor_scroll, create_scroll_history } from './scroll_history';

describe('scroll history', () => {
  it('classifies new visits as fresh and returning to a known entry as traverse', () => {
    const history = create_scroll_history('test');
    const discover = history.enter(null);
    expect(discover).toEqual({ id: 'test-1', kind: 'fresh' });

    history.save_scroll(discover.id, { top: 2450.6, anchor: { href: '#/title/tt9900095', offset_top: 42.4 } });
    history.save_view_state(discover.id, 'discover:pages', 5);

    const title = history.enter(null);
    expect(title).toEqual({ id: 'test-2', kind: 'fresh' });
    expect(history.load_scroll(title.id)).toBeNull();
    expect(history.load_view_state<number>(title.id, 'discover:pages')).toBeUndefined();

    const returned = history.enter(discover.id);
    expect(returned).toEqual({ id: 'test-1', kind: 'traverse' });
    expect(history.load_scroll(returned.id)).toEqual({
      top: 2451,
      anchor: { href: '#/title/tt9900095', offset_top: 42 },
    });
    expect(history.load_view_state<number>(returned.id, 'discover:pages')).toBe(5);
  });

  it('keeps fresh visits isolated from previous entries and evicts oldest past capacity', () => {
    const history = create_scroll_history('cap');
    const first = history.enter(null);
    history.save_scroll(first.id, { top: 800, anchor: null });
    history.save_view_state(first.id, 'discover:pages', 4);

    const fresh_again = history.enter(null);
    expect(fresh_again.kind).toBe('fresh');
    expect(history.load_scroll(fresh_again.id)).toBeNull();
    expect(history.load_view_state<number>(fresh_again.id, 'discover:pages')).toBeUndefined();

    let latest = fresh_again;
    for (let i = 0; i < 65; i += 1) {
      latest = history.enter(null);
      history.save_scroll(latest.id, { top: i * 10, anchor: null });
    }
    expect(history.load_scroll(first.id)).toBeNull();
    expect(history.enter(first.id).kind).toBe('fresh');
    expect(history.load_scroll(latest.id)).toEqual({ top: 640, anchor: null });
  });

  it('computes anchor-aligned scroll top and clamps to zero', () => {
    expect(compute_anchor_scroll(1200, 260, 48, 120)).toBe(1292);
    expect(compute_anchor_scroll(100, 60, 48, 200)).toBe(0);
  });

  it('reads per-entry view state with a fallback sentinel across multiple visits', () => {
    const history = create_scroll_history('visit');
    const unset = Symbol('unset');
    const first = history.enter(null);
    expect(history.read_view_state(first.id, 'search:filters', unset)).toBe(unset);

    history.save_view_state(first.id, 'search:filters', { kind: 'movie' });
    history.save_view_state(first.id, 'mine:downloaded_only', false);

    const second = history.enter(null);
    expect(history.read_view_state(second.id, 'search:filters', unset)).toBe(unset);
    history.save_view_state(second.id, 'search:filters', { kind: 'series' });

    const back_to_first = history.enter(first.id);
    expect(history.read_view_state(back_to_first.id, 'search:filters', unset)).toEqual({ kind: 'movie' });
    expect(history.read_view_state(back_to_first.id, 'mine:downloaded_only', unset)).toBe(false);

    const forward_to_second = history.enter(second.id);
    expect(forward_to_second.kind).toBe('traverse');
    expect(history.read_view_state(forward_to_second.id, 'search:filters', unset)).toEqual({ kind: 'series' });
  });

  it('classifies re-entering the active history entry as a fresh replacement instead of traverse', () => {
    const history = create_scroll_history('rep');
    const initial = history.enter(null);
    history.save_scroll(initial.id, { top: 640, anchor: { href: '#/title/tt0133093', offset_top: 24 } });
    history.save_view_state(initial.id, 'discover:pages', 3);

    const replaced = history.enter(initial.id);
    expect(replaced.kind).toBe('fresh');
    expect(replaced.id).not.toBe(initial.id);
    expect(history.load_scroll(replaced.id)).toBeNull();
    expect(history.load_scroll(initial.id)).toBeNull();
    expect(history.load_view_state<number>(replaced.id, 'discover:pages')).toBeUndefined();
  });
});
