const NON_TEXT_INPUT_TYPES = new Set([
  'range',
  'checkbox',
  'radio',
  'button',
  'submit',
  'reset',
  'file',
  'color',
]);

export function typing(target: EventTarget | null) {
  if (typeof HTMLElement === 'undefined' || !(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  const control = target.closest('input, textarea, select');
  if (!control) return false;
  if (typeof HTMLInputElement !== 'undefined' && control instanceof HTMLInputElement) {
    return !NON_TEXT_INPUT_TYPES.has(control.type.toLowerCase());
  }
  return true;
}
