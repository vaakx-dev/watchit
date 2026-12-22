import { describe, expect, it } from 'vitest';
import type { ExternalSubtitle } from './external';
import { find_online_selection, group_online_subtitles, normalize_subtitle_lang } from './picker';

const SAMPLE: ExternalSubtitle[] = [
  { id: 'hr-1', lang: 'hrv', label: 'HRV', url: 'https://subs5.strem.io/hr1.srt' },
  { id: 'nl-1', lang: 'dut', label: 'Dutch', url: 'https://subs5.strem.io/nl1.srt' },
  { id: 'nl-2', lang: 'nld', label: 'Dutch (2)', url: 'https://subs5.strem.io/nl2.srt' },
  { id: 'en-1', lang: 'eng', label: 'English', url: 'https://subs5.strem.io/en1.srt' },
  { id: 'en-2', lang: 'eng', label: 'English (2)', url: 'https://subs5.strem.io/en2.srt' },
  { id: 'en-3', lang: 'eng', label: 'English (3)', url: 'https://subs5.strem.io/en3.srt' },
  { id: 'fr-1', lang: 'fre', label: 'French', url: 'https://subs5.strem.io/fr1.srt' },
  { id: 'fr-2', lang: 'fra', label: 'French (2)', url: 'https://subs5.strem.io/fr2.srt' },
  { id: 'pt-1', lang: 'pob', label: 'Portuguese (Brazil)', url: 'https://subs5.strem.io/pt1.srt' },
  { id: 'un-1', lang: '', label: 'UND', url: 'https://subs5.strem.io/un1.srt' },
];

describe('online subtitle grouping', () => {
  it('merges ISO 639-2 aliases, resolves language names, and numbers versions without repeating prefixes', () => {
    const groups = group_online_subtitles(SAMPLE, { preferred_languages: ['en-US'] });

    expect(groups.map(group => group.code)).toEqual(['eng', 'hrv', 'nld', 'fra', 'pt-BR', 'und']);
    expect(groups.map(group => group.label)).toEqual([
      'English',
      'Croatian',
      'Dutch',
      'French',
      'Portuguese (Brazil)',
      'Unknown',
    ]);
    expect(groups[0]?.versions.map(version => version.label)).toEqual(['1', '2', '3']);
    expect(groups[0]?.versions.map(version => version.accessible_label)).toEqual([
      'English version 1',
      'English version 2',
      'English version 3',
    ]);
    expect(groups[2]?.versions.map(version => version.subtitle.id)).toEqual(['nl-1', 'nl-2']);
    expect(groups[3]?.versions.map(version => version.subtitle.id)).toEqual(['fr-1', 'fr-2']);
  });

  it('normalizes bibliographic and regional language tags consistently', () => {
    expect(normalize_subtitle_lang('fre')).toBe('fra');
    expect(normalize_subtitle_lang('fr-CA')).toBe('fra');
    expect(normalize_subtitle_lang('pob')).toBe('pt-BR');
    expect(normalize_subtitle_lang('pt_BR')).toBe('pt-BR');
    expect(normalize_subtitle_lang('dut')).toBe('nld');
  });

  it('locates the active online language group and version', () => {
    const groups = group_online_subtitles(SAMPLE, { preferred_languages: ['en'], active_id: 'nl-2' });
    const found = find_online_selection(groups, 'nl-2');

    expect(found?.group.label).toBe('Dutch');
    expect(found?.version.label).toBe('2');
    expect(found?.version.accessible_label).toBe('Dutch version 2');
    expect(find_online_selection(groups, 'missing')).toBeNull();
  });
});
