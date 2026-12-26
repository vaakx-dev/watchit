const MAX_PENDING_DELETIONS = 3;

interface PendingDeletionHandle {
  undo: () => void;
  flush: (keepalive: boolean) => void;
}

interface DeletionQueueOptions {
  delay_ms: number;
  max_pending?: number;
  set_timer?: (callback: () => void, delay_ms: number) => ReturnType<typeof setTimeout>;
  clear_timer?: (timer: ReturnType<typeof setTimeout>) => void;
  on_commit: (ids: string[], keepalive: boolean) => void;
  on_undo: (ids: string[]) => void;
}

function create_deletion_queue(options: DeletionQueueOptions) {
  const max_pending = options.max_pending ?? MAX_PENDING_DELETIONS;
  const set_timer = options.set_timer ?? ((callback, delay_ms) => setTimeout(callback, delay_ms));
  const clear_timer = options.clear_timer ?? (timer => clearTimeout(timer));
  const pending = new Set<PendingDeletionHandle>();

  function enqueue(ids: string[]): PendingDeletionHandle {
    while (pending.size >= max_pending) {
      const oldest = pending.values().next().value;
      if (!oldest) break;
      oldest.flush(false);
    }

    let settled = false;
    let timer: ReturnType<typeof setTimeout>;

    const handle: PendingDeletionHandle = {
      flush(keepalive: boolean) {
        if (settled) return;
        settled = true;
        clear_timer(timer);
        pending.delete(handle);
        options.on_commit(ids, keepalive);
      },
      undo() {
        if (settled) return;
        settled = true;
        clear_timer(timer);
        pending.delete(handle);
        options.on_undo(ids);
      },
    };

    pending.add(handle);
    timer = set_timer(() => handle.flush(false), options.delay_ms);
    return handle;
  }

  function flush_all(keepalive: boolean) {
    for (const handle of [...pending]) {
      handle.flush(keepalive);
    }
  }

  function size() {
    return pending.size;
  }

  return { enqueue, flush_all, size };
}

export {
  create_deletion_queue,
  MAX_PENDING_DELETIONS,
  type DeletionQueueOptions,
  type PendingDeletionHandle,
};
