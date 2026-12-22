interface HistoryStack<T> {
  past: T[];
  present: T;
  future: T[];
}

const MAX_HISTORY = 60;

function create_history<T>(initial: T): HistoryStack<T> {
  return { past: [], present: initial, future: [] };
}

function push_history<T>(stack: HistoryStack<T>, next: T): HistoryStack<T> {
  if (Object.is(stack.present, next)) return stack;
  const past = stack.past.length >= MAX_HISTORY
    ? [...stack.past.slice(stack.past.length - MAX_HISTORY + 1), stack.present]
    : [...stack.past, stack.present];
  return { past, present: next, future: [] };
}

function replace_history<T>(stack: HistoryStack<T>, next: T): HistoryStack<T> {
  if (Object.is(stack.present, next)) return stack;
  return { past: stack.past, present: next, future: [] };
}

function undo_history<T>(stack: HistoryStack<T>): HistoryStack<T> {
  const previous = stack.past[stack.past.length - 1];
  if (previous === undefined) return stack;
  return {
    past: stack.past.slice(0, -1),
    present: previous,
    future: [stack.present, ...stack.future],
  };
}

function redo_history<T>(stack: HistoryStack<T>): HistoryStack<T> {
  const next = stack.future[0];
  if (next === undefined) return stack;
  return {
    past: [...stack.past, stack.present],
    present: next,
    future: stack.future.slice(1),
  };
}

function can_undo<T>(stack: HistoryStack<T>): boolean {
  return stack.past.length > 0;
}

function can_redo<T>(stack: HistoryStack<T>): boolean {
  return stack.future.length > 0;
}

export {
  can_redo,
  can_undo,
  create_history,
  push_history,
  redo_history,
  replace_history,
  undo_history,
  type HistoryStack,
};
