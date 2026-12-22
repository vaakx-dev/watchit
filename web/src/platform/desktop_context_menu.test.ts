import { describe, expect, it } from 'vitest';
import { should_suppress_desktop_context_menu } from './desktop_context_menu';

function mock_element(ctor: new () => unknown, props: Record<string, unknown> = {}) {
  const instance = Object.create(ctor.prototype);
  return Object.assign(instance, props);
}

class FakeNode {
  parentElement: FakeElement | null = null;
}
class FakeElement extends FakeNode {}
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

describe('desktop context menu suppression', () => {
  it('suppresses default browser menus on non-editable targets and preserves editable inputs', () => {
    Object.assign(globalThis, {
      Node: FakeNode,
      Element: FakeElement,
      HTMLElement: FakeHTMLElement,
      HTMLInputElement: FakeHTMLInputElement,
      HTMLTextAreaElement: FakeHTMLTextAreaElement,
    });

    const stage = mock_element(FakeHTMLElement);
    const search_input = mock_element(FakeHTMLInputElement, { type: 'search', disabled: false });
    const disabled_input = mock_element(FakeHTMLInputElement, { type: 'text', disabled: true });
    const range_input = mock_element(FakeHTMLInputElement, { type: 'range', disabled: false });
    const textarea = mock_element(FakeHTMLTextAreaElement, { disabled: false });
    const editable_div = mock_element(FakeHTMLElement, { isContentEditable: true });
    const editable_text = mock_element(FakeNode, { parentElement: editable_div });
    const stage_text = mock_element(FakeNode, { parentElement: stage });

    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: stage })).toBe(true);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: true, target: stage })).toBe(false);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: search_input })).toBe(false);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: textarea })).toBe(false);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: editable_div })).toBe(false);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: editable_text })).toBe(false);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: stage_text })).toBe(true);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: disabled_input })).toBe(true);
    expect(should_suppress_desktop_context_menu({ defaultPrevented: false, target: range_input })).toBe(true);
  });
});
