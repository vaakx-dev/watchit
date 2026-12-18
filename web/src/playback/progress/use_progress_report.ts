import { useEffect, useMemo } from 'react';
import type { ProgressSaved } from '../../generated/library/ProgressSaved';
import { save_position } from './api';
import { ProgressReport, type Reading } from './report';

const REPORT_EVERY_MS = 10000;

export function use_progress_report(title_id: string, reading: Reading, on_saved: (saved: ProgressSaved) => void) {
  const progress = useMemo(() => new ProgressReport(title_id, save_position), [title_id]);
  useEffect(() => {
    progress.update(reading, on_saved);
  });

  useEffect(() => {
    const timer = window.setInterval(progress.report, REPORT_EVERY_MS);
    window.addEventListener('pagehide', progress.report);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('pagehide', progress.report);
      void progress.report();
    };
  }, [progress]);

  useEffect(() => {
    if (reading.paused) void progress.report();
  }, [reading.paused, reading.ready, progress]);
}
