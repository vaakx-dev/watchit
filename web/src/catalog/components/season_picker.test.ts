import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { SeasonPicker, season_picker_mode } from './season_picker';

describe('SeasonPicker', () => {
  it('chooses single, chips, or select based on season count', () => {
    expect(season_picker_mode(1)).toBe('single');
    expect(season_picker_mode(2)).toBe('chips');
    expect(season_picker_mode(5)).toBe('chips');
    expect(season_picker_mode(6)).toBe('chips');
    expect(season_picker_mode(7)).toBe('select');
    expect(season_picker_mode(39)).toBe('select');
  });

  it('renders wrapping chips with every season including the fifth for 5-season and 6-item series', () => {
    const five = renderToStaticMarkup(createElement(SeasonPicker, { seasons: [1, 2, 3, 4, 5], value: 5, on_change: () => {} }));
    expect(five).toContain('class="choices chips"');
    expect(five).not.toContain('segmented');
    expect(five).toContain('aria-pressed="true">Season 5</button>');
    for (let season = 1; season <= 5; season++) {
      expect(five).toContain(`>Season ${season}</button>`);
    }

    const with_specials = renderToStaticMarkup(createElement(SeasonPicker, { seasons: [0, 1, 2, 3, 4, 5], value: 1, on_change: () => {} }));
    expect(with_specials).toContain('class="choices chips"');
    expect(with_specials).toContain('>Specials</button>');
    expect(with_specials).toContain('>Season 5</button>');
  });

  it('renders a labelled select dropdown with all seasons for long series', () => {
    const html = renderToStaticMarkup(createElement(SeasonPicker, { seasons: [0, 1, 2, 3, 4, 5, 6, 7, 8], value: 5, on_change: () => {} }));
    expect(html).toContain('class="season-select"');
    expect(html).toContain('<select aria-label="Season">');
    expect(html).toContain('<option value="5" selected="">Season 5</option>');
    expect(html).toContain('<option value="8">Season 8</option>');
  });

  it('renders a plain label for single-season series', () => {
    const html = renderToStaticMarkup(createElement(SeasonPicker, { seasons: [1], value: 1, on_change: () => {} }));
    expect(html).toContain('class="season-name"');
    expect(html).toContain('Season 1');
    expect(html).not.toContain('<button');
    expect(html).not.toContain('<select');
  });
});
