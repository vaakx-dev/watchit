import { describe, expect, it } from 'vitest';
import { resolve_stage_context_menu_action } from './stage_context_menu';

class FakeNode extends EventTarget {
  parentElement: FakeElement | null = null;
}

class FakeElement extends FakeNode {
  matched_selectors = new Set<string>();
  closest(selector: string): Element | null {
    for (const part of selector.split(',').map(item => item.trim())) {
      if (this.matched_selectors.has(part)) return this as unknown as Element;
    }
    return null;
  }
}

class FakeHTMLElement extends FakeElement {
  isContentEditable = false;
}

class FakeHTMLInputElement extends FakeHTMLElement {
  type = 'text';
  disabled = false;
}

class FakeHTMLTextAreaElement extends FakeHTMLElement {
  disabled = false;
}

function install_dom_fakes() {
  Object.assign(globalThis, {
    Node: FakeNode,
    Element: FakeElement,
    HTMLElement: FakeHTMLElement,
    HTMLInputElement: FakeHTMLInputElement,
    HTMLTextAreaElement: FakeHTMLTextAreaElement,
  });
}

function create_element<T extends FakeElement>(ctor: new () => T, props: Partial<T> = {}): T {
  return Object.assign(new ctor(), props);
}

describe('stage context menu action resolution', () => {
  it('opens and toggles the Watchit player menu while suppressing browser menus on overlays and preserving editable inputs', () => {
    install_dom_fakes();

    const surface = create_element(FakeHTMLElement);
    const menu_item = create_element(FakeHTMLElement, { matched_selectors: new Set(['.settings-menu']) });
    const window_btn = create_element(FakeHTMLElement, { matched_selectors: new Set(['.window-controls']) });
    const editable_input = create_element(FakeHTMLInputElement, { type: 'text', disabled: false });
    const editable_text = Object.assign(new FakeNode(), { parentElement: editable_input });

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: surface,
      locked: false,
      editing: false,
      menu: null,
    })).toBe('open_advanced');

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: surface,
      locked: false,
      editing: false,
      menu: 'advanced',
    })).toBe('close_advanced');

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: surface,
      locked: false,
      editing: false,
      menu: 'main',
    })).toBe('open_advanced');

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: menu_item,
      locked: false,
      editing: false,
      menu: 'advanced',
    })).toBe('suppress');

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: window_btn,
      locked: false,
      editing: false,
      menu: null,
    })).toBe('suppress');

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: surface,
      pointer_type: 'touch',
      locked: false,
      editing: false,
      menu: null,
    })).toBe('suppress');

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: surface,
      locked: true,
      editing: false,
      menu: null,
    })).toBe('suppress');

    expect(resolve_stage_context_menu_action({
      default_prevented: false,
      target: editable_text,
      locked: false,
      editing: false,
      menu: null,
    })).toBe('allow_default');

    expect(resolve_stage_context_menu_action({
      default_prevented: true,
      target: surface,
      locked: false,
      editing: false,
      menu: null,
    })).toBe('allow_default');
  });
});
