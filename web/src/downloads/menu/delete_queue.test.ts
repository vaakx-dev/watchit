import { describe, expect, it, vi } from 'vitest';
import { create_deletion_queue } from './delete_queue';

describe('deletion undo queue', () => {
  it('commits after the undo window expires unless undone', () => {
    vi.useFakeTimers();
    try {
      const committed: Array<{ ids: string[]; keepalive: boolean }> = [];
      const undone: string[][] = [];
      const queue = create_deletion_queue({
        delay_ms: 5000,
        on_commit: (ids, keepalive) => committed.push({ ids, keepalive }),
        on_undo: ids => undone.push(ids),
      });

      const first = queue.enqueue(['a']);
      queue.enqueue(['b']);
      first.undo();
      vi.advanceTimersByTime(5000);

      expect(undone).toEqual([['a']]);
      expect(committed).toEqual([{ ids: ['b'], keepalive: false }]);
      expect(queue.size()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('flushes the oldest pending deletion when more than 3 stack', () => {
    vi.useFakeTimers();
    try {
      const committed: Array<{ ids: string[]; keepalive: boolean }> = [];
      const queue = create_deletion_queue({
        delay_ms: 5000,
        on_commit: (ids, keepalive) => committed.push({ ids, keepalive }),
        on_undo: () => undefined,
      });

      queue.enqueue(['a']);
      queue.enqueue(['b']);
      queue.enqueue(['c']);
      expect(committed).toEqual([]);

      const fourth = queue.enqueue(['d']);
      expect(committed).toEqual([{ ids: ['a'], keepalive: false }]);
      expect(queue.size()).toBe(3);

      fourth.undo();
      expect(queue.size()).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it('flushes all pending deletions once with keepalive on unload', () => {
    vi.useFakeTimers();
    try {
      const committed: Array<{ ids: string[]; keepalive: boolean }> = [];
      const queue = create_deletion_queue({
        delay_ms: 5000,
        on_commit: (ids, keepalive) => committed.push({ ids, keepalive }),
        on_undo: () => undefined,
      });

      queue.enqueue(['a']);
      queue.enqueue(['b', 'c']);
      queue.flush_all(true);
      queue.flush_all(true);
      vi.advanceTimersByTime(5000);

      expect(committed).toEqual([
        { ids: ['a'], keepalive: true },
        { ids: ['b', 'c'], keepalive: true },
      ]);
      expect(queue.size()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });
});
