import type { SavedPosition } from '../../catalog/types';
import type { ProgressSaved } from '../../generated/library/ProgressSaved';

interface Reading {
  time: number;
  duration: number | null;
  paused: boolean;
  ready: boolean;
}

type Save = (title_id: string, position: SavedPosition) => Promise<ProgressSaved>;

class ProgressReport {
  private position: SavedPosition | null = null;
  private acknowledged: number | null = null;
  private pending = false;
  private queued = false;
  private on_saved: (saved: ProgressSaved) => void = () => undefined;

  constructor(private readonly title_id: string, private readonly save: Save) {}

  update({ time, duration, ready }: Reading, on_saved: (saved: ProgressSaved) => void) {
    this.on_saved = on_saved;
    if (!ready) return;
    this.position = duration && time > 0 ? { position_seconds: time, duration_seconds: duration } : null;
  }

  report = async (): Promise<void> => {
    if (!this.position) return;
    if (this.pending) {
      this.queued = true;
      return;
    }
    const second = Math.round(this.position.position_seconds);
    if (this.acknowledged === second) return;
    this.pending = true;
    const saved = await this.save(this.title_id, this.position).catch(() => null);
    this.pending = false;
    if (saved) {
      this.acknowledged = second;
      this.on_saved(saved);
    }
    if (this.queued) {
      this.queued = false;
      await this.report();
    }
  };
}

export { ProgressReport, type Reading };
