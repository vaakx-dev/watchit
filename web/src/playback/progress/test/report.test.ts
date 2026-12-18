import { expect, it } from 'vitest';
import type { ProgressSaved } from '../../../generated/library/ProgressSaved';
import { ProgressReport } from '../report';

it('retries a failed pause write on exit and suppresses duplicates after acknowledgement', async () => {
  const attempts: number[] = [];
  const saved: ProgressSaved[] = [];
  const progress = new ProgressReport('film', async (id, position) => {
    attempts.push(position.position_seconds);
    if (attempts.length === 1) throw new Error('Offline');
    return {
      resume: position,
      entry: { id, rating: null, status: null, favorite: false, recommended: false, saved: true, last_opened_at: null },
    };
  });
  progress.update({ time: 240, duration: 7200, paused: true, ready: true }, result => saved.push(result));
  const pause = progress.report();
  const hide = progress.report();
  await Promise.all([pause, hide]);
  expect(saved.map(result => result.resume?.position_seconds)).toEqual([240]);
  await progress.report();
  expect(attempts).toEqual([240, 240]);
});
