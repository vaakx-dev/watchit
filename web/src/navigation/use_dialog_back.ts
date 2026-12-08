import { useEffect, type RefObject } from 'react';
import { register_back_handler } from './back_handler';

function use_dialog_back(dialog: RefObject<HTMLDialogElement | null>, active = true) {
  useEffect(() => {
    if (!active) return;
    return register_back_handler(() => {
      const element = dialog.current;
      if (!element?.open) return false;
      element.close();
      return true;
    });
  }, [active, dialog]);
}

export { use_dialog_back };
