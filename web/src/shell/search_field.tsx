import { useEffect, useRef, useState } from 'react';
import { Search, X } from 'lucide-react';
import { search_route } from '../navigation/route';
import { remember_search } from '../search/recent/api';
import { typing } from '../ui/typing';
import {
  clear_search_input,
  create_search_field_state,
  flush_search_input,
  should_schedule_search_sync,
  sync_search_route,
  update_search_input,
  type SearchNavigation,
  type SearchTransition,
} from './search_state';

const TYPING_DELAY = 250;

function apply_navigation(navigation: SearchNavigation | null) {
  if (!navigation) return;
  if (navigation.mode === 'push') {
    window.location.hash = navigation.hash;
  } else {
    window.location.replace(navigation.hash);
  }
}

export function SearchField({ query }: { query: string | null }) {
  const input = useRef<HTMLInputElement>(null);
  const [field, set_field] = useState(() => create_search_field_state(query));
  const [focused, set_focused] = useState(false);

  const synced = sync_search_route(field, query);
  if (synced !== field) set_field(synced);

  const field_ref = useRef(synced);
  field_ref.current = synced;

  function commit(transition: SearchTransition) {
    field_ref.current = transition.state;
    set_field(transition.state);
    apply_navigation(transition.navigation);
  }

  useEffect(() => {
    function focus(event: KeyboardEvent) {
      const slash = event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey && !typing(event.target);
      if (!slash) return;
      event.preventDefault();
      if (input.current && input.current.offsetParent !== null) {
        input.current.focus();
      } else {
        window.location.hash = search_route('');
      }
    }
    window.addEventListener('keydown', focus);
    return () => window.removeEventListener('keydown', focus);
  }, []);

  const needs_sync = should_schedule_search_sync(synced);

  useEffect(() => {
    if (!needs_sync) return;
    const timer = setTimeout(() => {
      commit(flush_search_input(field_ref.current, window.location.hash));
    }, TYPING_DELAY);
    return () => clearTimeout(timer);
  }, [needs_sync, synced.text, synced.shown_query]);

  function change(value: string) {
    commit(update_search_input(field_ref.current, value, window.location.hash));
  }

  function clear() {
    commit(clear_search_input(field_ref.current, window.location.hash));
  }

  const { text } = synced;

  return <form className="search-field-row" role="search" data-tauri-drag-region="false" data-active={focused || text !== '' || undefined} onSubmit={event => {
    event.preventDefault();
    commit(flush_search_input(field_ref.current, window.location.hash));
    if (text.trim()) void remember_search(text);
    input.current?.blur();
  }}>
    <div className="search-field" onClick={event => {
      if (event.target instanceof Element && event.target.closest('button, input')) return;
      input.current?.focus();
    }}>
      <Search />
      <label className="sr-only" htmlFor="search-input">Search titles</label>
      <input ref={input} id="search-input" value={text} name="q" type="search" enterKeyHint="search"
        maxLength={200} placeholder="Movies, shows, anime" autoComplete="off"
        onChange={event => change(event.target.value)} onFocus={() => set_focused(true)} onBlur={() => set_focused(false)}
        onKeyDown={event => { if (event.key === 'Escape') event.currentTarget.blur(); }} />
      {text ? <button type="button" className="search-clear" aria-label="Clear search" onClick={() => { clear(); input.current?.focus(); }}><X /></button>
        : <kbd aria-hidden="true">/</kbd>}
    </div>
    <button type="button" className="search-cancel" onMouseDown={event => event.preventDefault()} onClick={() => { clear(); input.current?.blur(); }}>Cancel</button>
  </form>;
}
