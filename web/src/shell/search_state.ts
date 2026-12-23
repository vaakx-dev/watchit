import { search_route } from '../navigation/route';

interface SearchNavigation {
  mode: 'push' | 'replace';
  hash: string;
}

interface SearchFieldState {
  text: string;
  shown_query: string | null;
  pending_queries: readonly string[];
}

interface SearchTransition {
  state: SearchFieldState;
  navigation: SearchNavigation | null;
}

function plan_navigation(mode: 'push' | 'replace', value: string, current_hash: string): SearchNavigation | null {
  const hash = search_route(value);
  if (hash === current_hash) return null;
  return { mode, hash };
}

function create_search_field_state(query: string | null): SearchFieldState {
  return { text: query ?? '', shown_query: query, pending_queries: [] };
}

function sync_search_route(state: SearchFieldState, query: string | null): SearchFieldState {
  if (query === state.shown_query) return state;
  if (query === null) {
    return { text: '', shown_query: null, pending_queries: [] };
  }
  const match_index = state.pending_queries.indexOf(query);
  if (match_index >= 0) {
    return {
      ...state,
      shown_query: query,
      pending_queries: state.pending_queries.slice(match_index + 1),
    };
  }
  return { text: query, shown_query: query, pending_queries: [] };
}

function update_search_input(state: SearchFieldState, value: string, current_hash: string): SearchTransition {
  if (state.shown_query === null && state.pending_queries.length === 0) {
    const navigation = plan_navigation('push', value, current_hash);
    return {
      state: { ...state, text: value, pending_queries: navigation ? [value] : [] },
      navigation,
    };
  }
  return { state: { ...state, text: value }, navigation: null };
}

function should_schedule_search_sync(state: SearchFieldState): boolean {
  if (state.shown_query === null) return false;
  if (state.text === state.shown_query) return false;
  return state.pending_queries[state.pending_queries.length - 1] !== state.text;
}

function flush_search_input(state: SearchFieldState, current_hash: string): SearchTransition {
  const mode = state.shown_query === null && state.pending_queries.length === 0 ? 'push' : 'replace';
  if (mode === 'replace' && state.text === state.shown_query && state.pending_queries.length === 0) {
    return { state, navigation: null };
  }
  const navigation = plan_navigation(mode, state.text, current_hash);
  if (!navigation) return { state, navigation: null };
  return {
    state: { ...state, pending_queries: [...state.pending_queries, state.text] },
    navigation,
  };
}

function clear_search_input(state: SearchFieldState, current_hash: string): SearchTransition {
  if (state.shown_query === null && state.pending_queries.length === 0) {
    return { state: { ...state, text: '' }, navigation: null };
  }
  const navigation = plan_navigation('replace', '', current_hash);
  return {
    state: {
      ...state,
      text: '',
      pending_queries: navigation ? [...state.pending_queries, ''] : state.pending_queries,
    },
    navigation,
  };
}

export {
  clear_search_input,
  create_search_field_state,
  flush_search_input,
  should_schedule_search_sync,
  sync_search_route,
  update_search_input,
  type SearchFieldState,
  type SearchNavigation,
  type SearchTransition,
};
