import { useEffect, useRef, useState } from 'react';
import { transfers_for, use_transfers } from '../../torrents/transfer_store';
import { use_binge_preferences } from './preferences';
import { cancel_prebuffer, read_prebuffer, start_prebuffer, type PrebufferStatus } from './preload_api';
import { derive_preload_status, should_trigger_preload, type PreloadStatus } from './preload_logic';

const POLL_MS = 2500;

interface Params {
  next_id: string | null;
  time: number;
  duration: number | null;
  ready: boolean;
  paused: boolean;
}

interface State {
  next_id: string | null;
  requested: boolean;
  prebuffer: PrebufferStatus | null;
  failed: boolean;
}

function empty_state(next_id: string | null): State {
  return { next_id, requested: false, prebuffer: null, failed: false };
}

export function use_next_preload({ next_id, time, duration, ready, paused }: Params): PreloadStatus {
  const { pre_download_next } = use_binge_preferences();
  const { transfers } = use_transfers();
  const [raw, set_raw] = useState<State>(() => empty_state(next_id));
  const state = raw.next_id === next_id ? raw : empty_state(next_id);
  const started_id = useRef<string | null>(null);
  const active_transfer = next_id ? (transfers_for(transfers, next_id)[0] ?? null) : null;
  const trigger = should_trigger_preload({ enabled: pre_download_next, next_id, time, duration, ready, paused });

  useEffect(() => {
    if (!next_id || !trigger || state.requested) return;
    let active = true;
    started_id.current = next_id;
    set_raw({ next_id, requested: true, prebuffer: null, failed: false });
    void start_prebuffer(next_id)
      .then(prebuffer => {
        if (!active) return;
        set_raw({ next_id, requested: true, prebuffer, failed: prebuffer.state === 'failed' });
      })
      .catch(() => {
        if (!active) return;
        set_raw({ next_id, requested: true, prebuffer: null, failed: true });
      });
    return () => { active = false; };
  }, [next_id, trigger, state.requested]);

  const polling = Boolean(
    next_id && state.prebuffer && !state.prebuffer.ready_for_instant_play
    && (state.prebuffer.state === 'searching' || state.prebuffer.state === 'buffering'),
  );

  useEffect(() => {
    if (!next_id || !polling) return;
    const controller = new AbortController();
    const timer = window.setTimeout(() => {
      void read_prebuffer(next_id, controller.signal)
        .then(prebuffer => {
          if (controller.signal.aborted) return;
          set_raw({ next_id, requested: true, prebuffer, failed: prebuffer.state === 'failed' });
        })
        .catch(() => {
          if (controller.signal.aborted) return;
          set_raw(current => current.next_id === next_id ? { ...current, failed: true } : current);
        });
    }, POLL_MS);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [next_id, polling, state.prebuffer]);

  useEffect(() => {
    return () => {
      const id = started_id.current;
      if (!id) return;
      if (window.location.hash !== `#/watch/${id}`) void cancel_prebuffer(id);
      started_id.current = null;
    };
  }, [next_id]);

  return derive_preload_status({
    prebuffer: state.prebuffer,
    transfer: active_transfer,
    failed: state.failed,
  });
}
