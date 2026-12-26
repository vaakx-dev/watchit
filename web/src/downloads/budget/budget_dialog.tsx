import { useEffect, useRef, useState } from 'react';
import { AlertTriangle, HardDrive, X } from 'lucide-react';
import { error_message } from '../../catalog/client';
import { use_dialog_back } from '../../navigation/use_dialog_back';
import { save_settings } from '../../torrents/api';
import { bytes } from '../../torrents/format';
import { refresh_transfers } from '../../torrents/transfer_store';
import type { BudgetCheck } from '../../torrents/types';
import { close_budget_dialog, type BudgetDialogState } from './budget_dialog_store';
import {
  budget_can_raise,
  budget_heading,
  budget_input_spec,
  budget_summary,
  drive_label,
  MAX_BUDGET_INPUT,
  MIN_BUDGET_INPUT,
  validate_budget_input,
} from './budget_format';
import './budget.css';

function BudgetStats({ check, mode }: { check: BudgetCheck; mode: 'enqueue' | 'blocked' }) {
  const drive = drive_label(check.drive);
  const existing = check.used_bytes + check.pending_bytes;
  const show_total = existing > 0 && check.projected_bytes !== check.required_bytes;
  const disk_short = check.disk_shortfall_bytes > 0;
  const budget_short = check.shortfall_bytes > 0;
  const show_budget = check.budget_bytes !== null || !disk_short;
  const required_tone = show_total ? undefined : disk_short && !budget_short ? 'danger' : budget_short ? 'warning' : undefined;

  return <dl className="budget-stats">
    <div>
      <dt>{mode === 'enqueue' ? 'Download size' : 'Remaining to download'}</dt>
      <dd data-tone={required_tone}>{bytes(check.required_bytes)}</dd>
    </div>
    {existing > 0 && <div>
      <dt>{check.pending_bytes > 0 ? 'Current & queued' : 'Currently used'}</dt>
      <dd>
        {bytes(existing)}
        {check.pending_bytes > 0 && <span className="budget-sub"> ({bytes(check.used_bytes)} on disk + {bytes(check.pending_bytes)} queued)</span>}
      </dd>
    </div>}
    {show_total && <div>
      <dt>Total needed</dt>
      <dd data-tone={budget_short ? 'warning' : undefined}>{bytes(check.projected_bytes)}</dd>
    </div>}
    {show_budget && <div>
      <dt>Storage budget</dt>
      <dd>{check.budget_bytes === null ? 'No limit' : bytes(check.budget_bytes)}</dd>
    </div>}
    <div>
      <dt>Free on {drive}</dt>
      <dd data-tone={disk_short ? 'danger' : undefined}>{bytes(check.free_bytes)}</dd>
    </div>
  </dl>;
}

export function BudgetDialog({ state }: { state: BudgetDialogState }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const check = state.check;
  const recommended = check?.recommended_budget_bytes ?? check?.projected_bytes ?? 0;
  const spec = budget_input_spec(recommended);
  const [raw_budget, set_raw_budget] = useState(spec.initial);
  const [saving, set_saving] = useState(false);
  const [save_error, set_save_error] = useState<string | null>(null);

  useEffect(() => {
    const element = dialog.current;
    if (element && !element.open) element.showModal();
  }, []);

  useEffect(() => {
    set_raw_budget(spec.initial);
    set_save_error(null);
  }, [spec.initial, check?.projected_bytes]);

  use_dialog_back(dialog);

  const can_raise = check !== null && budget_can_raise(check.status);
  const validation = can_raise && check !== null ? validate_budget_input(raw_budget, spec, check.projected_bytes) : null;
  const parsed_bytes = validation && 'bytes' in validation ? validation.bytes : null;
  const validation_error = validation && 'error' in validation ? validation.error : null;

  async function raise_and_continue() {
    if (!check || !can_raise || parsed_bytes === null) return;
    set_saving(true);
    set_save_error(null);
    try {
      await save_settings({ disk_budget_bytes: parsed_bytes });
      void refresh_transfers();
      close_budget_dialog(true);
    } catch (cause) {
      set_save_error(error_message(cause));
      set_saving(false);
    }
  }

  function manage_storage() {
    close_budget_dialog(false);
    window.location.hash = '#/settings/downloads';
  }

  const loading = state.mode === 'blocked' && state.loading;
  const load_error = state.mode === 'blocked' ? state.error : null;
  const heading = check ? budget_heading(check.status) : 'Checking storage budget';
  const disk_issue = check !== null && (check.status === 'disk_space_insufficient' || check.status === 'both_exceeded');
  const cancel_label = state.mode === 'enqueue' ? 'Cancel' : check?.status === 'ok' ? 'Done' : 'Keep queued';
  const confirm_label = state.mode === 'enqueue' ? 'Raise budget & download' : 'Raise budget & resume';

  return <dialog ref={dialog} className="budget-dialog" aria-labelledby="budget-dialog-title" onClose={() => close_budget_dialog(false)}>
    <header className="budget-dialog-head">
      <span className="budget-dialog-icon" data-tone={disk_issue ? 'danger' : 'warning'} aria-hidden="true">
        {disk_issue ? <AlertTriangle /> : <HardDrive />}
      </span>
      <h2 id="budget-dialog-title">{heading}</h2>
      <button type="button" className="icon-button small ghost" aria-label="Close" onClick={() => close_budget_dialog(false)}><X /></button>
    </header>

    {loading && <p className="budget-dialog-summary" role="status">Checking current storage usage…</p>}
    {load_error && <p className="budget-dialog-error" role="alert">{load_error}</p>}

    {check && <>
      <p className="budget-dialog-summary">{budget_summary(check, state.label, state.mode)}</p>
      <BudgetStats check={check} mode={state.mode} />

      {can_raise && <div className="budget-raise-box">
        <label className="budget-field" htmlFor="budget-raise-input">
          <span>New storage budget</span>
          <span className="budget-input-wrap">
            <input id="budget-raise-input" type="number" inputMode="decimal" min={MIN_BUDGET_INPUT} max={MAX_BUDGET_INPUT} step={spec.step}
              value={raw_budget} disabled={saving}
              onChange={event => set_raw_budget(event.target.value)} />
            <span className="budget-unit">{spec.unit}</span>
          </span>
        </label>
        {validation_error && <p className="budget-dialog-error" role="alert">{validation_error}</p>}
      </div>}
    </>}

    {save_error && <p className="budget-dialog-error" role="alert">{save_error}</p>}

    <footer className="budget-dialog-actions">
      {can_raise && <button type="button" className="button ghost budget-manage-link" disabled={saving} onClick={manage_storage}>Manage storage</button>}
      <div className="budget-dialog-primary-actions">
        <button type="button" className="button secondary" disabled={saving} onClick={() => close_budget_dialog(false)}>{cancel_label}</button>
        {can_raise && <button type="button" className="button primary" disabled={saving || parsed_bytes === null} onClick={() => void raise_and_continue()}>
          {saving ? 'Updating…' : confirm_label}
        </button>}
        {disk_issue && <button type="button" className="button primary" disabled={saving} onClick={manage_storage}>Manage storage</button>}
      </div>
    </footer>
  </dialog>;
}
