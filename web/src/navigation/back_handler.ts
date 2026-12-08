type BackHandler = () => boolean;
type DismissalLayer = 'popover' | 'dropdown' | 'search' | 'dialog' | 'banner' | 'toast';

interface LayerEntry {
  layer: DismissalLayer;
  order: number;
  handler: BackHandler;
}

interface WatchitWindow extends Window {
  __watchitHandleBack?: () => boolean;
}

const LAYER_PRIORITY: Record<DismissalLayer, number> = {
  popover: 60,
  dropdown: 50,
  search: 40,
  dialog: 30,
  banner: 20,
  toast: 10,
};

function create_back_router(fallback_back: () => boolean) {
  const entries: LayerEntry[] = [];
  let sequence = 0;

  function register(handler: BackHandler, layer: DismissalLayer = 'dialog'): () => void {
    const entry: LayerEntry = { layer, order: ++sequence, handler };
    entries.push(entry);
    return () => {
      const index = entries.indexOf(entry);
      if (index >= 0) entries.splice(index, 1);
    };
  }

  function dispatch(include_fallback = true): boolean {
    const ordered = [...entries].sort((a, b) => {
      const diff = LAYER_PRIORITY[b.layer] - LAYER_PRIORITY[a.layer];
      return diff !== 0 ? diff : b.order - a.order;
    });
    for (const entry of ordered) {
      if (entry.handler()) return true;
    }
    return include_fallback ? fallback_back() : false;
  }

  return { register, dispatch };
}

function default_history_back(): boolean {
  if (typeof window === 'undefined') return false;
  const hash = window.location.hash;
  if (hash && hash !== '#' && hash !== '#/' && window.history.length > 1) {
    window.history.back();
    return true;
  }
  return false;
}

const router = create_back_router(default_history_back);

function register_back_handler(handler: BackHandler, layer: DismissalLayer = 'dialog'): () => void {
  return router.register(handler, layer);
}

function handle_hardware_back(): boolean {
  return router.dispatch(true);
}

function handle_escape_dismiss(): boolean {
  return router.dispatch(false);
}

function install_back_handler(): () => void {
  if (typeof window === 'undefined') return () => undefined;
  const win = window as WatchitWindow;
  win.__watchitHandleBack = handle_hardware_back;
  const on_key = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing) return;
    if (handle_escape_dismiss()) event.preventDefault();
  };
  window.addEventListener('keydown', on_key);
  return () => {
    window.removeEventListener('keydown', on_key);
    if (win.__watchitHandleBack === handle_hardware_back) delete win.__watchitHandleBack;
  };
}

export {
  create_back_router,
  handle_escape_dismiss,
  handle_hardware_back,
  install_back_handler,
  register_back_handler,
  type BackHandler,
  type DismissalLayer,
};
