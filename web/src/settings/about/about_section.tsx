import { useEffect, useRef, useState } from 'react';
import { Bug, Copy, ExternalLink, X } from 'lucide-react';
import { use_resource } from '../../catalog/api';
import type { About } from '../../generated/about/About';
import { IS_ANDROID_TAURI, IS_DESKTOP } from '../../platform/platform';
import { read_storage, write_storage } from '../../platform/storage';
import { Brand } from '../../shell/brand';
import { show_toast } from '../../ui/toast/toast_store';
import { SectionFrame } from '../controls/section_frame';
import { SettingGroup } from '../controls/setting_group';
import { SettingRow } from '../controls/setting_row';
import { Switch } from '../controls/switch';
import { AppUpdatesCard } from './app_updates_card';
import { copy_diagnostic_report, extra_revision, set_shake_to_report } from './diagnostics';
import { PermissionsCard } from './permissions_card';
import './updater.css';

type AboutInfo = About & { git_sha?: string | null };

const REPOSITORY = 'https://github.com/vaakx-dev/watchit';
const SHAKE_KEY = 'watchit:shake_to_report';

function read_shake_pref(): boolean {
  return read_storage(SHAKE_KEY) === '1';
}

function ReportProblemModal({ version, git_sha, on_close }: { version: string; git_sha?: string | null; on_close: () => void }) {
  const note_ref = useRef<HTMLTextAreaElement>(null);
  const [note, set_note] = useState('');
  const [include_app, set_include_app] = useState(true);
  const [include_platform, set_include_platform] = useState(true);
  const [include_route, set_include_route] = useState(true);
  const [busy, set_busy] = useState(false);

  useEffect(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    note_ref.current?.focus();
    return () => {
      if (previous && previous.isConnected) previous.focus();
    };
  }, []);

  useEffect(() => {
    function on_key_down(event: KeyboardEvent) {
      if (event.key !== 'Escape' || busy) return;
      event.preventDefault();
      on_close();
    }
    window.addEventListener('keydown', on_key_down);
    return () => window.removeEventListener('keydown', on_key_down);
  }, [busy, on_close]);

  async function submit() {
    set_busy(true);
    try {
      const copied = await copy_diagnostic_report({ version, git_sha, include_app, include_platform, include_route, note });
      show_toast({ message: copied ? 'Problem report copied to clipboard.' : 'Could not copy report.' });
      on_close();
    } finally {
      set_busy(false);
    }
  }

  return <div className="confirm-backdrop" role="presentation" onPointerDown={event => {
    if (event.target === event.currentTarget && !busy) on_close();
  }}>
    <div className="report-dialog" role="dialog" aria-modal="true" aria-labelledby="report-dialog-title">
      <div className="report-dialog-head">
        <h2 id="report-dialog-title">Report a problem</h2>
        <button type="button" className="icon-button small ghost" aria-label="Close" disabled={busy} onClick={on_close}><X /></button>
      </div>
      <textarea
        ref={note_ref}
        className="report-note"
        rows={4}
        placeholder="What happened? Include steps to reproduce if you can."
        value={note}
        onChange={event => set_note(event.target.value)}
      />
      <div className="report-chips" role="group" aria-label="Included diagnostics">
        <button type="button" className="report-chip" aria-pressed={include_app} onClick={() => set_include_app(value => !value)}>
          App version &amp; build
        </button>
        <button type="button" className="report-chip" aria-pressed={include_platform} onClick={() => set_include_platform(value => !value)}>
          Device &amp; screen
        </button>
        <button type="button" className="report-chip" aria-pressed={include_route} onClick={() => set_include_route(value => !value)}>
          Current screen
        </button>
      </div>
      <div className="confirm-actions">
        <button type="button" className="button secondary small" disabled={busy} onClick={on_close}>Cancel</button>
        <button type="button" className="button primary small" disabled={busy} onClick={() => void submit()}>
          <Copy />Copy report
        </button>
      </div>
    </div>
  </div>;
}

function AboutSection() {
  const { resource } = use_resource<AboutInfo>('/api/about', { cache: false });
  const version = resource.status === 'ready' ? resource.data.version : '…';
  const git_sha = resource.status === 'ready' ? resource.data.git_sha ?? null : null;
  const has_in_app_updater = IS_DESKTOP || IS_ANDROID_TAURI;
  const [report_open, set_report_open] = useState(false);
  const [shake_enabled, set_shake_enabled] = useState(read_shake_pref);

  async function copy_diagnostics() {
    const copied = await copy_diagnostic_report({ version, git_sha, include_app: true, include_platform: true, include_route: true });
    show_toast({ message: copied ? 'Diagnostics copied.' : 'Could not copy diagnostics.' });
  }

  function toggle_shake(enabled: boolean) {
    set_shake_enabled(enabled);
    write_storage(SHAKE_KEY, enabled ? '1' : '0');
    void set_shake_to_report(enabled);
  }

  const revision = extra_revision(version, git_sha).slice(0, 7);

  return <SectionFrame title="About">
    <div className="setting-group">
      <div className="setting-rows">
        <div className="about-hero">
          <div className="about-hero-mark" aria-hidden="true"><Brand icon_only /></div>
          <div className="about-hero-copy">
            <strong>Watchit</strong>
            <span className="about-hero-version">Version {version}{revision && ` · ${revision}`}</span>
          </div>
          <a className="button secondary small" href={`${REPOSITORY}/releases`} target="_blank" rel="noreferrer">
            <ExternalLink />Release notes
          </a>
        </div>
      </div>
    </div>
    {has_in_app_updater && <AppUpdatesCard fallback_version={version} />}
    {IS_ANDROID_TAURI && <PermissionsCard />}
    <SettingGroup title="Diagnostics & Support">
      <SettingRow label="Copy diagnostics" hint="Copy version, device info, and recent redacted logs for support." keywords="diagnostics logs copy support">
        <button type="button" className="button secondary small" onClick={() => void copy_diagnostics()}>
          <Copy />Copy
        </button>
      </SettingRow>
      <SettingRow label="Report a problem" hint="Write a short note with selectable diagnostic details." keywords="report bug problem issue">
        <button type="button" className="button secondary small" onClick={() => set_report_open(true)}>
          <Bug />Report
        </button>
      </SettingRow>
      {IS_ANDROID_TAURI && <SettingRow
        id="shake-to-report"
        label="Shake to report"
        hint="Shake your phone to open a quick problem report prompt."
        keywords="shake report problem android">
        <Switch
          id="shake-to-report"
          label="Shake to report"
          checked={shake_enabled}
          on_change={toggle_shake}
        />
      </SettingRow>}
    </SettingGroup>
    {report_open && <ReportProblemModal version={version} git_sha={git_sha} on_close={() => set_report_open(false)} />}
  </SectionFrame>;
}

export { AboutSection };
