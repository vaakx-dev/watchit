import { useCallback, useEffect, useRef, useState } from 'react';
import { Download, RefreshCw } from 'lucide-react';
import {
  check_android_update,
  format_install_error,
  install_android_update,
  read_android_update_channel,
  step_from_update_info,
  trim_release_notes,
  write_android_update_channel,
  type AndroidUpdateChannel,
  type AndroidUpdateInfo,
  type AndroidUpdateStep,
} from '../../platform/android_updates';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';

const CHANNELS: { id: AndroidUpdateChannel; label: string }[] = [
  { id: 'stable', label: 'Stable' },
  { id: 'nightly', label: 'Nightly' },
];

function status_hint(step: AndroidUpdateStep, channel: AndroidUpdateChannel): string {
  switch (step.kind) {
    case 'checking':
      return `Checking ${channel} releases…`;
    case 'current':
      return `Up to date on the ${channel} channel.`;
    case 'available':
      return `Version ${step.info.latest_version} is ready to install.`;
    case 'downloading':
      return 'Downloading update…';
    case 'opening_installer':
      return 'Opening installer…';
    case 'failed':
      return step.error;
    case 'idle':
      return 'Checks GitHub releases for new Android builds.';
  }
}

function update_info_of(step: AndroidUpdateStep): AndroidUpdateInfo | null {
  if (step.kind === 'idle' || step.kind === 'checking') return null;
  return step.info;
}

export function AndroidUpdateCard() {
  const [channel, set_channel] = useState<AndroidUpdateChannel>(() => read_android_update_channel());
  const [step, set_step] = useState<AndroidUpdateStep>({ kind: 'idle' });
  const [expanded_notes, set_expanded_notes] = useState(false);
  const request_id = useRef(0);

  const run_check = useCallback((target: AndroidUpdateChannel) => {
    const id = ++request_id.current;
    set_step({ kind: 'checking' });
    set_expanded_notes(false);
    void check_android_update(target)
      .then(info => {
        if (request_id.current !== id) return;
        set_step(step_from_update_info(info));
      })
      .catch(cause => {
        if (request_id.current !== id) return;
        set_step({ kind: 'failed', error: format_install_error(cause), info: null });
      });
  }, []);

  useEffect(() => {
    run_check(channel);
  }, [channel, run_check]);

  function select_channel(next: AndroidUpdateChannel) {
    if (next === channel) return;
    write_android_update_channel(next);
    set_channel(next);
  }

  function start_install(info: AndroidUpdateInfo) {
    if (!info.download_url) return;
    set_step({ kind: 'downloading', info });
    void install_android_update(info.download_url)
      .then(() => {
        set_step({ kind: 'opening_installer', info });
      })
      .catch(cause => {
        set_step({ kind: 'failed', error: format_install_error(cause), info });
      });
  }

  const info = update_info_of(step);
  const busy = step.kind === 'checking' || step.kind === 'downloading' || step.kind === 'opening_installer';
  const show_update_banner = info !== null && info.available && info.download_url !== null;
  const notes = trim_release_notes(info?.release_notes ?? '');
  const install_label = step.kind === 'downloading'
    ? 'Downloading update…'
    : step.kind === 'opening_installer'
      ? 'Opening installer…'
      : 'Download & Install';

  return <SettingGroup title="App updates">
    <SettingRow label="Android app" hint={status_hint(step, channel)} error={step.kind === 'failed' ? step.error : undefined}>
      <div className="android-update-actions">
        {info && <span className="setting-value">v{info.current_version}</span>}
        <button type="button" className="button secondary small" disabled={busy} onClick={() => run_check(channel)}>
          <RefreshCw />
          Check for updates
        </button>
      </div>
    </SettingRow>
    <SettingRow label="Release channel" hint="Nightly includes the latest builds from main.">
      <div className="android-channel-toggle" role="radiogroup" aria-label="Release channel">
        {CHANNELS.map(option => (
          <button key={option.id} type="button" role="radio" className="android-channel-option"
            aria-checked={channel === option.id} disabled={busy} onClick={() => select_channel(option.id)}>
            {option.label}
          </button>
        ))}
      </div>
    </SettingRow>
    {show_update_banner && <div className="android-update-banner">
      <div className="android-update-head">
        <div>
          <strong className="android-update-version">Watchit {info.latest_version}</strong>
          <span className="android-update-tag">{info.tag}</span>
        </div>
        <button type="button" className="button primary small" disabled={busy} onClick={() => start_install(info)}>
          <Download />
          {install_label}
        </button>
      </div>
      {notes.preview && <div className="android-update-notes">
        <p>{expanded_notes ? info.release_notes.trim() : notes.preview}</p>
        {notes.truncated && <button type="button" className="android-update-more" onClick={() => set_expanded_notes(open => !open)}>
          {expanded_notes ? 'Show less' : 'Show more'}
        </button>}
      </div>}
    </div>}
  </SettingGroup>;
}
