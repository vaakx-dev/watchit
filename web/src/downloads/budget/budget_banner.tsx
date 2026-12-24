import { AlertTriangle, HardDrive } from 'lucide-react';
import type { Transfer } from '../../torrents/types';
import { open_blocked_budget_dialog } from './budget_dialog_store';
import './budget.css';

function count_label(count: number): string {
  return count === 1 ? '1 download' : `${count} downloads`;
}

function needs_banner(blocked: readonly Transfer[], visible_ids: ReadonlySet<string>): boolean {
  return blocked.length > 1 || (blocked.length === 1 && !visible_ids.has(blocked[0]!.id));
}

export function banner_groups(transfers: readonly Transfer[], visible: readonly Transfer[]) {
  const visible_ids = new Set(visible.map(transfer => transfer.id));
  const budget_blocked = transfers.filter(transfer => transfer.state === 'queued' && transfer.storage_block === 'disk_budget');
  const disk_blocked = transfers.filter(transfer => transfer.state === 'queued' && transfer.storage_block === 'disk_space');
  return {
    budget: needs_banner(budget_blocked, visible_ids) ? budget_blocked : [],
    disk: needs_banner(disk_blocked, visible_ids) ? disk_blocked : [],
  };
}

export function BudgetBanner({ transfers, visible }: { transfers: readonly Transfer[]; visible: readonly Transfer[] }) {
  const { budget, disk } = banner_groups(transfers, visible);

  if (!budget.length && !disk.length) return null;

  function open_budget() {
    const label = budget.length === 1 ? budget[0]!.name : count_label(budget.length);
    void open_blocked_budget_dialog({ label, transfer_ids: budget.map(transfer => transfer.id) });
  }

  return <div className="budget-banners">
    {budget.length > 0 && <div className="budget-banner" data-tone="warning" role="status">
      <div className="budget-banner-copy">
        <HardDrive aria-hidden="true" />
        <div>
          <strong>{count_label(budget.length)} waiting for storage budget</strong>
          <p>Raise your storage budget to resume {budget.length === 1 ? 'it' : 'them'}.</p>
        </div>
      </div>
      <div className="budget-banner-actions">
        <button type="button" className="button primary small" onClick={open_budget}>
          {budget.length > 1 ? 'Raise budget for all' : 'Raise budget'}
        </button>
      </div>
    </div>}
    {disk.length > 0 && <div className="budget-banner" data-tone="danger" role="alert">
      <div className="budget-banner-copy">
        <AlertTriangle aria-hidden="true" />
        <div>
          <strong>{count_label(disk.length)} waiting for free disk space</strong>
          <p>Free up space on your drive or choose another download folder.</p>
        </div>
      </div>
      <div className="budget-banner-actions">
        <a className="button secondary small" href="#/settings/downloads">Manage storage</a>
      </div>
    </div>}
  </div>;
}
