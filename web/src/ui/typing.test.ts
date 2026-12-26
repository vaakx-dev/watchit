import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { typing } from './typing';

class FakeHTMLElement {
  isContentEditable = false;
  private matched: FakeHTMLElement | null = null;

  constructor(options: { editable?: boolean; closest?: FakeHTMLElement | null } = {}) {
    this.isContentEditable = options.editable ?? false;
    this.matched = options.closest ?? null;
  }

  closest(_selector: string): FakeHTMLElement | null {
    return this.matched;
  }
}

class FakeHTMLInputElement extends FakeHTMLElement {
  type: string;

  constructor(type: string) {
    super();
    this.type = type;
  }

  override closest(_selector: string): FakeHTMLElement {
    return this;
  }
}

describe('typing target detection', () => {
  beforeEach(() => {
    vi.stubGlobal('HTMLElement', FakeHTMLElement);
    vi.stubGlobal('HTMLInputElement', FakeHTMLInputElement);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('ignores non-text input controls such as range sliders and checkboxes', () => {
    for (const type of ['range', 'checkbox', 'radio', 'button', 'submit', 'reset', 'file', 'color']) {
      expect(typing(new FakeHTMLInputElement(type) as unknown as EventTarget)).toBe(false);
    }
    expect(typing(new FakeHTMLElement() as unknown as EventTarget)).toBe(false);
    expect(typing(null)).toBe(false);
  });

  it('detects text inputs, select/textarea controls, and contentEditable elements', () => {
    for (const type of ['text', 'search', 'email', 'password', 'url']) {
      expect(typing(new FakeHTMLInputElement(type) as unknown as EventTarget)).toBe(true);
    }
    const textarea = new FakeHTMLElement();
    const textarea_child = new FakeHTMLElement({ closest: textarea });
    expect(typing(textarea_child as unknown as EventTarget)).toBe(true);
    expect(typing(new FakeHTMLElement({ editable: true }) as unknown as EventTarget)).toBe(true);
  });
});
