import { listen_android_back } from '../platform/android_player';

type BackHandler = () => boolean;

interface WatchitWindow extends Window {
  __watchitHandleBack?: () => boolean;
}

function create_back_router(fallback_back: () => boolean) {
  const handlers: BackHandler[] = [];

  function register(handler: BackHandler): () => void {
    handlers.push(handler);
    return () => {
      const index = handlers.lastIndexOf(handler);
      if (index >= 0) handlers.splice(index, 1);
    };
  }

  function dispatch(): boolean {
    for (let index = handlers.length - 1; index >= 0; index -= 1) {
      if (handlers[index]?.()) return true;
    }
    return fallback_back();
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

function register_back_handler(handler: BackHandler): () => void {
  return router.register(handler);
}

function handle_hardware_back(): boolean {
  return router.dispatch();
}

function install_back_handler(): () => void {
  if (typeof window === 'undefined') return () => undefined;
  const win = window as WatchitWindow;
  win.__watchitHandleBack = handle_hardware_back;
  const unlisten = listen_android_back(() => {
    handle_hardware_back();
  });
  return () => {
    if (win.__watchitHandleBack === handle_hardware_back) delete win.__watchitHandleBack;
    unlisten();
  };
}

export {
  create_back_router,
  handle_hardware_back,
  install_back_handler,
  register_back_handler,
  type BackHandler,
};
