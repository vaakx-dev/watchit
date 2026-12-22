import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import {
  SeasonPicker,
  centered_scroll_left,
  partition_seasons,
  rail_fade,
} from './season_picker';

describe('partition_seasons', () => {
  it('separates Specials from numbered seasons and sorts numbered seasons ascending', () => {
    expect(partition_seasons([3, 1, 0, 2, 1])).toEqual({
      numbered: [1, 2, 3],
      has_specials: true,
    });
    expect(partition_seasons([5, 4, 3, 2, 1])).toEqual({
      numbered: [1, 2, 3, 4, 5],
      has_specials: false,
    });
    expect(partition_seasons([0])).toEqual({
      numbered: [],
      has_specials: true,
    });
  });
});

describe('centered_scroll_left', () => {
  it('keeps early seasons flush left, centres middle seasons, and clamps end seasons', () => {
    expect(centered_scroll_left(0, 32, 240, 1324)).toBe(0);
    expect(centered_scroll_left(34, 32, 240, 1324)).toBe(0);
    expect(centered_scroll_left(136, 32, 240, 1324)).toBe(32);
    expect(centered_scroll_left(578, 32, 240, 1324)).toBe(474);
    expect(centered_scroll_left(1292, 32, 240, 1324)).toBe(1084);
    expect(centered_scroll_left(68, 32, 240, 170)).toBe(0);
  });
});

describe('rail_fade', () => {
  it('reports edge fades based on scroll position and overflow', () => {
    expect(rail_fade(0, 240, 200)).toBe('none');
    expect(rail_fade(0, 240, 1324)).toBe('right');
    expect(rail_fade(474, 240, 1324)).toBe('both');
    expect(rail_fade(1084, 240, 1324)).toBe('left');
  });
});

describe('SeasonPicker', () => {
  it('renders a plain label for single-season series', () => {
    const html = renderToStaticMarkup(createElement(SeasonPicker, { seasons: [1], value: 1, on_change: () => {} }));
    expect(html).toContain('class="season-name"');
    expect(html).toContain('Season 1');
    expect(html).not.toContain('<button');
  });

  it('renders shared Season label, numbered tabs, and grid dropdown without Specials when unavailable', () => {
    const html = renderToStaticMarkup(createElement(SeasonPicker, { seasons: [1, 2, 3, 4, 5], value: 3, on_change: () => {} }));
    expect(html).toContain('class="season-picker sp-c-wrap"');
    expect(html).toContain('<span class="sp-label">Season</span>');
    expect(html).toContain('class="sp-c-tab" data-season="3" aria-label="Season 3" aria-pressed="true">3</button>');
    expect(html).toContain('class="sp-c-chevron"');
    expect(html).toContain('class="sp-c-cell" data-season="3" aria-label="Season 3" aria-pressed="true">3</button>');
    expect(html).not.toContain('Specials');
    expect(html).not.toContain('<select');
  });

  it('renders Specials in both the rail bar and dropdown footer when season 0 is available', () => {
    const seasons = [0, ...Array.from({ length: 39 }, (_, index) => index + 1)];
    const html = renderToStaticMarkup(createElement(SeasonPicker, { seasons, value: 0, on_change: () => {} }));
    expect(html).toContain('class="sp-c-tab sp-c-specials" data-season="0" aria-pressed="true">Specials</button>');
    expect(html).toContain('class="sp-c-drop-specials" data-season="0" aria-pressed="true">Specials</button>');
    expect(html).toContain('data-season="39" aria-label="Season 39" aria-pressed="false">39</button>');
  });
});
