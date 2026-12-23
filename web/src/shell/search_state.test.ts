import { describe, expect, it } from 'vitest';
import {
  clear_search_input,
  create_search_field_state,
  flush_search_input,
  should_schedule_search_sync,
  sync_search_route,
  update_search_input,
} from './search_state';

describe('search field state transitions', () => {
  it('preserves rapid typing from a non-search page when the initial route change arrives late', () => {
    const initial = create_search_field_state(null);

    const first = update_search_input(initial, 'd', '#/');
    expect(first.navigation).toEqual({ mode: 'push', hash: '#/search?q=d' });
    expect(first.state.text).toBe('d');

    const second = update_search_input(first.state, 'du', '#/search?q=d');
    expect(second.navigation).toBeNull();
    expect(second.state.text).toBe('du');

    const third = update_search_input(second.state, 'dune', '#/search?q=d');
    expect(third.navigation).toBeNull();
    expect(third.state.text).toBe('dune');

    const after_first_hash = sync_search_route(third.state, 'd');
    expect(after_first_hash.text).toBe('dune');
    expect(after_first_hash.shown_query).toBe('d');
    expect(should_schedule_search_sync(after_first_hash)).toBe(true);

    const flushed = flush_search_input(after_first_hash, '#/search?q=d');
    expect(flushed.navigation).toEqual({ mode: 'replace', hash: '#/search?q=dune' });
    expect(should_schedule_search_sync(flushed.state)).toBe(false);

    const settled = sync_search_route(flushed.state, 'dune');
    expect(settled.text).toBe('dune');
    expect(settled.shown_query).toBe('dune');
    expect(should_schedule_search_sync(settled)).toBe(false);
  });

  it('keeps newly typed characters when an earlier debounced route update settles', () => {
    const on_search = create_search_field_state('ba');

    const typed_bat = update_search_input(on_search, 'bat', '#/search?q=ba');
    const flushed_bat = flush_search_input(typed_bat.state, '#/search?q=ba');
    expect(flushed_bat.navigation).toEqual({ mode: 'replace', hash: '#/search?q=bat' });

    const typed_batm = update_search_input(flushed_bat.state, 'batm', '#/search?q=bat');
    const after_bat_hash = sync_search_route(typed_batm.state, 'bat');
    expect(after_bat_hash.text).toBe('batm');
    expect(after_bat_hash.shown_query).toBe('bat');
    expect(should_schedule_search_sync(after_bat_hash)).toBe(true);
  });

  it('syncs input text on external navigation and clears when leaving search', () => {
    const on_search = create_search_field_state('');

    const picked_recent = sync_search_route(on_search, 'Arrival');
    expect(picked_recent.text).toBe('Arrival');
    expect(picked_recent.shown_query).toBe('Arrival');

    const left_search = sync_search_route(picked_recent, null);
    expect(left_search.text).toBe('');
    expect(left_search.shown_query).toBeNull();
  });

  it('flushes immediately on submit and clears pending route state on clear', () => {
    const on_search = create_search_field_state('m');
    const typed = update_search_input(on_search, 'matrix', '#/search?q=m');
    const submitted = flush_search_input(typed.state, '#/search?q=m');
    expect(submitted.navigation).toEqual({ mode: 'replace', hash: '#/search?q=matrix' });

    const cleared = clear_search_input(submitted.state, '#/search?q=matrix');
    expect(cleared.state.text).toBe('');
    expect(cleared.navigation).toEqual({ mode: 'replace', hash: '#/search' });

    const settled = sync_search_route(cleared.state, '');
    expect(settled.text).toBe('');
    expect(settled.shown_query).toBe('');
  });
});
