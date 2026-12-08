import { createContext, useContext } from 'react';

interface SettingsSearchState {
  query: string;
  section_title: string;
  section_keywords: string;
  group_title: string;
}

const DEFAULT_SEARCH: SettingsSearchState = { query: '', section_title: '', section_keywords: '', group_title: '' };
const SettingsSearchContext = createContext<SettingsSearchState>(DEFAULT_SEARCH);

function search_terms(query: string): string[] {
  return query.trim().toLowerCase().split(/\s+/).filter(Boolean);
}

function matches_settings_query(haystack: string, query: string): boolean {
  const terms = search_terms(query);
  if (terms.length === 0) return true;
  const lower = haystack.toLowerCase();
  return terms.every(term => lower.includes(term));
}

function use_settings_search(): SettingsSearchState {
  return useContext(SettingsSearchContext);
}

export {
  SettingsSearchContext,
  matches_settings_query,
  search_terms,
  use_settings_search,
  type SettingsSearchState,
};
