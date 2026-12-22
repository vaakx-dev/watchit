import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { ChevronDown } from 'lucide-react';
import { register_back_handler } from '../../navigation/back_handler';
import { season_label } from '../episodes';
import './season_picker.css';

const FADE_THRESHOLD_PX = 2;
const DRAG_THRESHOLD_PX = 4;

type RailFade = 'none' | 'left' | 'right' | 'both';

interface SeasonGroups {
  numbered: number[];
  has_specials: boolean;
}

interface SeasonPickerProps {
  seasons: readonly number[];
  value: number;
  on_change: (season: number) => void;
}

function partition_seasons(seasons: readonly number[]): SeasonGroups {
  let has_specials = false;
  const seen = new Set<number>();
  for (const season of seasons) {
    if (season === 0) {
      has_specials = true;
    } else if (season > 0) {
      seen.add(season);
    }
  }
  const numbered = [...seen].sort((a, b) => a - b);
  return { numbered, has_specials };
}

function centered_scroll_left(
  button_left: number,
  button_width: number,
  rail_width: number,
  scroll_width: number,
): number {
  const max_scroll = Math.max(0, scroll_width - rail_width);
  const target = button_left + button_width / 2 - rail_width / 2;
  return Math.max(0, Math.min(max_scroll, target));
}

function rail_fade(scroll_left: number, rail_width: number, scroll_width: number): RailFade {
  const max_scroll = Math.max(0, scroll_width - rail_width);
  if (max_scroll <= FADE_THRESHOLD_PX) return 'none';
  const left = scroll_left > FADE_THRESHOLD_PX;
  const right = scroll_left < max_scroll - FADE_THRESHOLD_PX;
  if (left && right) return 'both';
  if (left) return 'left';
  if (right) return 'right';
  return 'none';
}

function fade_class_name(fade: RailFade): string {
  switch (fade) {
    case 'left': return ' fade-left';
    case 'right': return ' fade-right';
    case 'both': return ' fade-both';
    case 'none': return '';
  }
}

function button_offset_left(rail: HTMLElement, button: HTMLElement): number {
  if (button.offsetParent === rail) return button.offsetLeft;
  return button.getBoundingClientRect().left - rail.getBoundingClientRect().left + rail.scrollLeft;
}

function prefers_reduced_motion(): boolean {
  return typeof window !== 'undefined' && typeof window.matchMedia === 'function'
    && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function grid_column_count(grid: HTMLElement): number {
  const template = window.getComputedStyle(grid).gridTemplateColumns;
  const count = template ? template.trim().split(/\s+/).filter(Boolean).length : 0;
  return count > 0 ? count : 8;
}

function SeasonPicker({ seasons, value, on_change }: SeasonPickerProps) {
  const effective_seasons = seasons.length > 0 ? seasons : [value];
  const { numbered, has_specials } = partition_seasons(effective_seasons);
  const total_seasons = numbered.length + (has_specials ? 1 : 0);

  const dropdown_id = useId();
  const root_ref = useRef<HTMLDivElement>(null);
  const rail_ref = useRef<HTMLDivElement>(null);
  const chevron_ref = useRef<HTMLButtonElement>(null);
  const dropdown_ref = useRef<HTMLDivElement>(null);
  const grid_ref = useRef<HTMLDivElement>(null);
  const mounted_ref = useRef(false);
  const dragged_ref = useRef(false);
  const manual_scroll_ref = useRef(false);
  const value_ref = useRef(value);
  value_ref.current = value;

  const [open, set_open] = useState(false);
  const [fade, set_fade] = useState<RailFade>('none');
  const [dragging, set_dragging] = useState(false);

  const show_chevron = numbered.length > 1;
  const season_key = effective_seasons.join(',');

  function sync_fade() {
    const rail = rail_ref.current;
    if (!rail) return;
    const next = rail_fade(rail.scrollLeft, rail.clientWidth, rail.scrollWidth);
    set_fade(current => current === next ? current : next);
  }

  function center_season(season: number, smooth: boolean) {
    const rail = rail_ref.current;
    if (!rail || season <= 0) return;
    const button = rail.querySelector<HTMLButtonElement>(`.sp-c-tab[data-season="${season}"]`);
    if (!button) return;
    const target = centered_scroll_left(
      button_offset_left(rail, button),
      button.offsetWidth,
      rail.clientWidth,
      rail.scrollWidth,
    );
    const behavior: ScrollBehavior = smooth && !prefers_reduced_motion() ? 'smooth' : 'instant';
    if (typeof rail.scrollTo === 'function') {
      rail.scrollTo({ left: target, behavior });
    } else {
      rail.scrollLeft = target;
    }
    if (behavior === 'instant') sync_fade();
  }

  function close_dropdown(restore_focus: boolean) {
    set_open(false);
    if (restore_focus) chevron_ref.current?.focus({ preventScroll: true });
  }

  function select_season(season: number) {
    manual_scroll_ref.current = false;
    set_open(false);
    if (season > 0) center_season(season, true);
    on_change(season);
  }

  useLayoutEffect(() => {
    if (total_seasons < 2) return;
    manual_scroll_ref.current = false;
    const smooth = mounted_ref.current;
    mounted_ref.current = true;
    if (value > 0) {
      center_season(value, smooth);
    }
    sync_fade();
  }, [value, season_key, total_seasons]);

  useEffect(() => {
    if (total_seasons < 2) return;
    const rail = rail_ref.current;
    if (!rail) return;

    function on_scroll() {
      sync_fade();
    }

    function on_wheel(event: WheelEvent) {
      if (!rail || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
      if (rail.scrollWidth <= rail.clientWidth) return;
      manual_scroll_ref.current = true;
      event.preventDefault();
      rail.scrollLeft += event.deltaY;
    }

    let pointer_down = false;
    let pointer_id = -1;
    let drag_start_x = 0;
    let drag_start_scroll = 0;

    function on_pointer_down(event: PointerEvent) {
      if (!rail) return;
      if (event.pointerType === 'touch') {
        manual_scroll_ref.current = true;
        return;
      }
      if (event.pointerType !== 'mouse' || event.button !== 0) return;
      pointer_down = true;
      pointer_id = event.pointerId;
      drag_start_x = event.clientX;
      drag_start_scroll = rail.scrollLeft;
      dragged_ref.current = false;
    }

    function on_pointer_move(event: PointerEvent) {
      if (!rail || !pointer_down || event.pointerId !== pointer_id) return;
      const delta_x = event.clientX - drag_start_x;
      if (!dragged_ref.current && Math.abs(delta_x) > DRAG_THRESHOLD_PX) {
        dragged_ref.current = true;
        manual_scroll_ref.current = true;
        set_dragging(true);
      }
      if (dragged_ref.current) {
        rail.scrollLeft = drag_start_scroll - delta_x;
      }
    }

    function end_drag(event: PointerEvent) {
      if (!pointer_down || event.pointerId !== pointer_id) return;
      pointer_down = false;
      pointer_id = -1;
      set_dragging(false);
    }

    let last_width = rail.clientWidth;

    function on_resize() {
      if (!rail) return;
      const width = rail.clientWidth;
      if (width !== last_width) {
        last_width = width;
        if (!manual_scroll_ref.current && value_ref.current > 0) {
          center_season(value_ref.current, false);
        }
      }
      sync_fade();
    }

    rail.addEventListener('scroll', on_scroll, { passive: true });
    rail.addEventListener('wheel', on_wheel, { passive: false });
    rail.addEventListener('pointerdown', on_pointer_down);
    window.addEventListener('pointermove', on_pointer_move);
    window.addEventListener('pointerup', end_drag);
    window.addEventListener('pointercancel', end_drag);

    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver(on_resize);
      observer.observe(rail);
    }
    window.addEventListener('resize', on_resize);

    return () => {
      rail.removeEventListener('scroll', on_scroll);
      rail.removeEventListener('wheel', on_wheel);
      rail.removeEventListener('pointerdown', on_pointer_down);
      window.removeEventListener('pointermove', on_pointer_move);
      window.removeEventListener('pointerup', end_drag);
      window.removeEventListener('pointercancel', end_drag);
      observer?.disconnect();
      window.removeEventListener('resize', on_resize);
    };
  }, [total_seasons, season_key]);

  useEffect(() => {
    if (!open) return;

    const active = dropdown_ref.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')
      ?? dropdown_ref.current?.querySelector<HTMLButtonElement>('button');
    active?.focus({ preventScroll: true });

    function on_pointer_down(event: PointerEvent) {
      const target = event.target;
      if (target instanceof Node && !root_ref.current?.contains(target)) {
        set_open(false);
      }
    }

    function on_key_down(event: KeyboardEvent) {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      close_dropdown(true);
    }

    const unregister_back = register_back_handler(() => {
      close_dropdown(true);
      return true;
    });

    document.addEventListener('pointerdown', on_pointer_down);
    document.addEventListener('keydown', on_key_down, true);

    return () => {
      unregister_back();
      document.removeEventListener('pointerdown', on_pointer_down);
      document.removeEventListener('keydown', on_key_down, true);
    };
  }, [open]);

  function on_rail_key_down(event: ReactKeyboardEvent<HTMLDivElement>) {
    const rail = rail_ref.current;
    if (!rail) return;
    const tabs = [...rail.querySelectorAll<HTMLButtonElement>('.sp-c-tab')];
    if (tabs.length === 0) return;
    const current_index = tabs.indexOf(document.activeElement as HTMLButtonElement);
    if (current_index === -1) return;

    let next_index = current_index;
    switch (event.key) {
      case 'ArrowRight':
        next_index = Math.min(tabs.length - 1, current_index + 1);
        break;
      case 'ArrowLeft':
        next_index = Math.max(0, current_index - 1);
        break;
      case 'Home':
        next_index = 0;
        break;
      case 'End':
        next_index = tabs.length - 1;
        break;
      default:
        return;
    }

    event.preventDefault();
    const target = tabs[next_index];
    if (!target) return;
    target.focus({ preventScroll: true });
    const season = Number(target.dataset.season);
    if (season > 0) center_season(season, true);
  }

  function on_chevron_key_down(event: ReactKeyboardEvent<HTMLButtonElement>) {
    if (event.key === 'ArrowDown' && !open) {
      event.preventDefault();
      set_open(true);
    }
  }

  function on_dropdown_key_down(event: ReactKeyboardEvent<HTMLDivElement>) {
    const dropdown = dropdown_ref.current;
    const grid = grid_ref.current;
    if (!dropdown || !grid) return;

    const cells = [...grid.querySelectorAll<HTMLButtonElement>('.sp-c-cell')];
    const specials_button = dropdown.querySelector<HTMLButtonElement>('.sp-c-drop-specials');
    const items = specials_button ? [...cells, specials_button] : cells;
    if (items.length === 0) return;

    const current_index = items.indexOf(document.activeElement as HTMLButtonElement);
    if (current_index === -1) return;

    const columns = grid_column_count(grid);
    let next_index = current_index;

    switch (event.key) {
      case 'ArrowRight':
        next_index = Math.min(items.length - 1, current_index + 1);
        break;
      case 'ArrowLeft':
        next_index = Math.max(0, current_index - 1);
        break;
      case 'ArrowDown':
        if (current_index < cells.length) {
          const below = current_index + columns;
          next_index = below < cells.length ? below : (specials_button ? cells.length : cells.length - 1);
        }
        break;
      case 'ArrowUp':
        if (current_index === cells.length) {
          next_index = Math.max(0, cells.length - 1);
        } else {
          next_index = Math.max(0, current_index - columns);
        }
        break;
      case 'Home':
        next_index = 0;
        break;
      case 'End':
        next_index = items.length - 1;
        break;
      default:
        return;
    }

    event.preventDefault();
    items[next_index]?.focus({ preventScroll: true });
  }

  if (total_seasons < 2) {
    return <span className="season-name">{season_label(value)}</span>;
  }

  const rail_class = `sp-c-rail${fade_class_name(fade)}${dragging ? ' is-dragging' : ''}`;

  return <div ref={root_ref} className="season-picker sp-c-wrap">
    <div className="sp-c">
      <span className="sp-label">Season</span>
      <div ref={rail_ref} className={rail_class} role="group" aria-label="Seasons" onKeyDown={on_rail_key_down}>
        {numbered.map(season => (
          <button
            key={season}
            type="button"
            className="sp-c-tab"
            data-season={season}
            aria-label={season_label(season)}
            aria-pressed={season === value}
            onClick={() => {
              if (dragged_ref.current) {
                dragged_ref.current = false;
                return;
              }
              select_season(season);
            }}
          >
            {season}
          </button>
        ))}
      </div>
      {show_chevron && (
        <button
          ref={chevron_ref}
          type="button"
          className="sp-c-chevron"
          aria-label="All seasons"
          aria-expanded={open}
          aria-haspopup="dialog"
          aria-controls={dropdown_id}
          onKeyDown={on_chevron_key_down}
          onClick={event => {
            event.stopPropagation();
            set_open(current => !current);
          }}
        >
          <ChevronDown className="chevron" aria-hidden="true" />
        </button>
      )}
      {has_specials && (
        <button
          type="button"
          className="sp-c-tab sp-c-specials"
          data-season={0}
          aria-pressed={value === 0}
          onClick={() => select_season(0)}
        >
          Specials
        </button>
      )}
    </div>
    {show_chevron && (
      <div
        id={dropdown_id}
        ref={dropdown_ref}
        className={`sp-c-dropdown${open ? ' is-open' : ''}`}
        role="dialog"
        aria-label="Select season"
        hidden={!open}
        onKeyDown={on_dropdown_key_down}
      >
        <div ref={grid_ref} className="sp-c-grid">
          {numbered.map(season => (
            <button
              key={season}
              type="button"
              className="sp-c-cell"
              data-season={season}
              aria-label={season_label(season)}
              aria-pressed={season === value}
              onClick={() => select_season(season)}
            >
              {season}
            </button>
          ))}
        </div>
        {has_specials && (
          <div className="sp-c-drop-foot">
            <button
              type="button"
              className="sp-c-drop-specials"
              data-season={0}
              aria-pressed={value === 0}
              onClick={() => select_season(0)}
            >
              Specials
            </button>
          </div>
        )}
      </div>
    )}
  </div>;
}

export {
  FADE_THRESHOLD_PX,
  SeasonPicker,
  centered_scroll_left,
  partition_seasons,
  rail_fade,
  type RailFade,
  type SeasonGroups,
  type SeasonPickerProps,
};
