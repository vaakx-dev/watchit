import { IS_DESKTOP } from './platform';

const EDITABLE_INPUT_TYPES = new Set([
  '',
  'text',
  'search',
  'url',
  'email',
  'password',
  'tel',
  'number',
]);

function target_element(target: EventTarget | null): Element | null {
  if (typeof Element !== 'undefined' && target instanceof Element) return target;
  if (typeof Node !== 'undefined' && target instanceof Node) return target.parentElement;
  return null;
}

function is_editable_target(target: EventTarget | null): boolean {
  const element = target_element(target);
  if (!element) return false;
  if (typeof HTMLTextAreaElement !== 'undefined' && element instanceof HTMLTextAreaElement) {
    return !element.disabled;
  }
  if (typeof HTMLInputElement !== 'undefined' && element instanceof HTMLInputElement) {
    return !element.disabled && EDITABLE_INPUT_TYPES.has(element.type.toLowerCase());
  }
  return typeof HTMLElement !== 'undefined' && element instanceof HTMLElement && element.isContentEditable;
}

function should_suppress_desktop_context_menu(event: Pick<MouseEvent, 'defaultPrevented' | 'target'>): boolean {
  if (event.defaultPrevented) return false;
  return !is_editable_target(event.target);
}

function install_desktop_context_menu_guard(target: Document = document): () => void {
  if (!IS_DESKTOP) return () => {};
  const on_context_menu = (event: MouseEvent) => {
    if (should_suppress_desktop_context_menu(event)) event.preventDefault();
  };
  target.addEventListener('contextmenu', on_context_menu);
  return () => target.removeEventListener('contextmenu', on_context_menu);
}

export {
  install_desktop_context_menu_guard,
  is_editable_target,
  should_suppress_desktop_context_menu,
  target_element,
};
