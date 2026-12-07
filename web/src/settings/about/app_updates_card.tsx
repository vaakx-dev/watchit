import { useState } from 'react';
import { AlertCircle, CheckCircle2, Download, RefreshCw, RotateCcw, Smartphone, X } from 'lucide-react';
import type { UpdateChannel } from '../../desktop/updater';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { Switch } from '../controls/switch';
import {
  apply_app_update,
  cancel_app_download,
  check_for_app_updates,
  dismiss_ready_update,
  download_app_update,
  format_bytes,
  parse_release_notes,
  select_update_channel,
  toggle_auto_check,
  use_update_state,
  type UnifiedUpdateState,
} from './updater_store';

const CHANNELS: { id: UpdateChannel; label: string }[] = [
  { id: 'stable', label: 'Stable' },
  { id: 'nightly', label: 'Nightly' },
];

const COLLAPSED_NOTES_LIMIT = 2;

function format_version(version: string): string {
  if (!version || version === '…') return version;
  return version.startsWith('v') ? version : `v${version}`;
}

function channel_hint(channel: UpdateChannel): string {
  return channel === 'nightly'
    ? 'Automated builds every 3 hours from main.'
    : 'Tested releases. Switch to Nightly for builds every 3 hours from main.';
}

function checked_hint(state: UnifiedUpdateState): string {
  const base = state.checked_at ? 'Checked just now' : 'Checks GitHub releases for updates';
  return state.channel === 'nightly' ? `${base} · Builds every 3h` : base;
}

function progress_percent(state: UnifiedUpdateState): number {
  const raw = state.progress?.percent;
  if (raw === null || raw === undefined || Number.isNaN(raw)) return 0;
  return Math.max(0, Math.min(100, Math.round(raw)));
}

function progress_summary(state: UnifiedUpdateState): string {
  const progress = state.progress;
  if (!progress) return 'Downloading update…';
  const downloaded = format_bytes(progress.downloaded);
  if (progress.total && progress.total > 0) {
    return `${downloaded} / ${format_bytes(progress.total)}`;
  }
  return downloaded;
}

function AvailableBanner({ state }: { state: UnifiedUpdateState }) {
  const [expanded, set_expanded] = useState(false);
  const notes = parse_release_notes(state.notes);
  const visible_notes = expanded ? notes : notes.slice(0, COLLAPSED_NOTES_LIMIT);
  const has_more = notes.length > COLLAPSED_NOTES_LIMIT;
  const tag_line = state.platform === 'android' && state.tag ? `${state.tag} · APK` : state.tag;

  return <div className="android-update-banner" data-tone="available">
    <div className="android-update-head">
      <div>
        <strong className="android-update-version">Watchit {state.available_version}</strong>
        {tag_line && <span className="android-update-tag">{tag_line}</span>}
      </div>
      <div className="android-update-actions">
        <button type="button" className="button primary small" onClick={() => void download_app_update()}>
          <Download />
          Download &amp; Install
        </button>
        <button type="button" className="button secondary small" onClick={() => void check_for_app_updates()}>
          <RefreshCw />
          Check again
        </button>
      </div>
    </div>
    {visible_notes.length > 0 && <div className="android-update-notes" data-expanded={expanded}>
      <ul className="update-notes-list">
        {visible_notes.map((line, index) => <li key={index}>{line}</li>)}
      </ul>
      {has_more && <button type="button" className="android-update-more" onClick={() => set_expanded(open => !open)}>
        {expanded ? 'Show less' : 'Show more'}
      </button>}
    </div>}
  </div>;
}

function DownloadingBanner({ state }: { state: UnifiedUpdateState }) {
  const percent = progress_percent(state);
  const has_percent = state.progress?.percent !== null && state.progress?.percent !== undefined;

  return <div className="android-update-banner" data-tone="available">
    <div className="android-update-head">
      <div>
        <strong className="android-update-version">Downloading Watchit {state.available_version}…</strong>
        {state.tag && <span className="android-update-tag">{state.tag}</span>}
      </div>
      {state.platform === 'desktop' && <button type="button" className="button secondary small" onClick={() => void cancel_app_download()}>
        <X />
        Cancel
      </button>}
    </div>
    <div className="update-progress">
      <div className="update-progress-track" role="progressbar" aria-valuenow={has_percent ? percent : undefined} aria-valuemin={0} aria-valuemax={100}>
        <div className="update-progress-fill" style={{ width: `${has_percent ? percent : 100}%` }} />
      </div>
      <div className="update-progress-meta">
        <span>
          {has_percent && <><strong>{percent}%</strong> · </>}
          {progress_summary(state)}
        </span>
      </div>
    </div>
  </div>;
}

function ReadyBanner({ state }: { state: UnifiedUpdateState }) {
  const desktop = state.platform === 'desktop';
  const title = desktop
    ? `Watchit ${state.available_version} is ready to install`
    : `Watchit ${state.available_version} APK downloaded`;
  const subtitle = desktop
    ? 'The app will restart to finish installing.'
    : 'Verified and ready for the Android installer.';

  return <div className="android-update-banner" data-tone="ready">
    <div className="android-update-head">
      <div>
        <strong className="android-update-version">{title}</strong>
        <p className="setting-hint">{subtitle}</p>
      </div>
      <div className="android-update-actions">
        <button type="button" className="button primary small" onClick={() => void apply_app_update()}>
          {desktop ? <RotateCcw /> : <Smartphone />}
          {desktop ? 'Restart to Update' : 'Open Android Installer'}
        </button>
        <button type="button" className="button ghost small" onClick={dismiss_ready_update}>
          Later
        </button>
      </div>
    </div>
  </div>;
}

function ErrorBanner({ state }: { state: UnifiedUpdateState }) {
  return <div className="android-update-banner" data-tone="error">
    <div className="android-update-head">
      <div className="update-current-status">
        <AlertCircle className="update-error-icon" />
        <div>
          <strong className="android-update-version">Update check failed</strong>
          <p className="setting-hint">{state.error ?? 'Could not reach GitHub. Try again later.'}</p>
        </div>
      </div>
      <button type="button" className="button secondary small" onClick={() => void check_for_app_updates()}>
        <RefreshCw />
        Try again
      </button>
    </div>
  </div>;
}

function CurrentBanner({ state }: { state: UnifiedUpdateState }) {
  const checking = state.status === 'checking';
  const title = checking
    ? 'Checking for updates…'
    : state.status === 'up_to_date'
      ? 'Watchit is up to date'
      : 'Check for updates';

  return <div className="android-update-banner" data-tone="current">
    <div className="android-update-head">
      <div className="update-current-status">
        {checking ? <RefreshCw className="update-current-check update-spinning" /> : <CheckCircle2 className="update-current-check" />}
        <div>
          <strong className="android-update-version">{title}</strong>
          <p className="setting-hint">{checking ? `Checking ${state.channel} releases…` : checked_hint(state)}</p>
        </div>
      </div>
      <button type="button" className="button secondary small" disabled={checking} onClick={() => void check_for_app_updates()}>
        <RefreshCw />
        Check for updates
      </button>
    </div>
  </div>;
}

function UpdateBanner({ state }: { state: UnifiedUpdateState }) {
  switch (state.status) {
    case 'available':
      return <AvailableBanner state={state} />;
    case 'downloading':
      return <DownloadingBanner state={state} />;
    case 'ready':
      return <ReadyBanner state={state} />;
    case 'error':
      return <ErrorBanner state={state} />;
    case 'checking':
    case 'up_to_date':
    case 'idle':
      return <CurrentBanner state={state} />;
  }
}

function AppUpdatesCard({ fallback_version }: { fallback_version: string }) {
  const state = use_update_state();
  const desktop = state.platform === 'desktop';
  const busy = state.status === 'checking' || state.status === 'downloading';
  const version = format_version(state.current_version ?? fallback_version);
  const channel_label = state.channel === 'nightly' ? 'Nightly' : 'Stable';

  return <SettingGroup title="App updates">
    <SettingRow
      label={desktop ? 'Windows app' : 'Android app'}
      hint={desktop ? 'Updates download and install inside Watchit.' : 'Running Watchit standalone on this device.'}>
      <span className="update-version-readout">
        <span className="update-status-dot" data-channel={state.channel} />
        <span className="version-mono">{version}</span>
        <span aria-hidden="true">·</span>
        <span>{channel_label}</span>
      </span>
    </SettingRow>
    <SettingRow label="Release channel" hint={channel_hint(state.channel)}>
      <div className="android-channel-toggle" role="radiogroup" aria-label="Release channel">
        {CHANNELS.map(option => (
          <button
            key={option.id}
            type="button"
            role="radio"
            className="android-channel-option"
            aria-checked={state.channel === option.id}
            disabled={busy}
            onClick={() => void select_update_channel(option.id)}>
            {option.label}
          </button>
        ))}
      </div>
    </SettingRow>
    <UpdateBanner state={state} />
    <SettingRow
      id="auto-check-updates"
      label="Check for updates automatically"
      hint="Check on launch and periodically in the background.">
      <Switch
        id="auto-check-updates"
        label="Check for updates automatically"
        checked={state.auto_check}
        on_change={enabled => void toggle_auto_check(enabled)}
      />
    </SettingRow>
  </SettingGroup>;
}

export { AppUpdatesCard };
