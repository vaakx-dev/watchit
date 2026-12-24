use std::collections::HashSet;

use serde::Serialize;
use ts_rs::TS;

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const GIB: u64 = 1024 * MIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "torrents/")]
pub enum BudgetStatus {
    Ok,
    BudgetExceeded,
    DiskSpaceInsufficient,
    BothExceeded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct BudgetCheck {
    pub status: BudgetStatus,
    pub drive: String,
    pub required_bytes: u64,
    pub used_bytes: u64,
    pub pending_bytes: u64,
    pub projected_bytes: u64,
    pub budget_bytes: Option<u64>,
    pub shortfall_bytes: u64,
    pub recommended_budget_bytes: Option<u64>,
    pub free_bytes: u64,
    pub needed_disk_bytes: u64,
    pub disk_shortfall_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingDownload {
    pub info_hash: String,
    pub remaining_bytes: u64,
    pub active: bool,
    pub queue_rank: i64,
    pub added_at: i64,
}

pub struct BudgetEvaluationInput {
    pub drive: String,
    pub used_bytes: u64,
    pub budget_bytes: Option<u64>,
    pub free_bytes: u64,
    pub pending: Vec<PendingDownload>,
    pub target_hashes: HashSet<String>,
    pub extra_required_bytes: u64,
}

fn round_up(value: u64, step: u64) -> u64 {
    if value == 0 {
        return 0;
    }
    value.div_ceil(step).saturating_mul(step)
}

pub fn recommended_budget(projected_bytes: u64) -> u64 {
    if projected_bytes >= GIB {
        round_up(projected_bytes, GIB)
    } else if projected_bytes >= MIB {
        round_up(projected_bytes, MIB)
    } else if projected_bytes >= KIB {
        round_up(projected_bytes, KIB)
    } else {
        projected_bytes
    }
}

pub fn evaluate_budget(mut input: BudgetEvaluationInput) -> BudgetCheck {
    input.pending.sort_by_key(|item| (!item.active, item.queue_rank, item.added_at));

    let mut target_remaining = input.extra_required_bytes;
    let mut pending_bytes = 0u64;

    for item in &input.pending {
        if input.target_hashes.contains(&item.info_hash) {
            target_remaining = target_remaining.saturating_add(item.remaining_bytes);
            continue;
        }
        if item.active {
            pending_bytes = pending_bytes.saturating_add(item.remaining_bytes);
            continue;
        }
        let fits_budget = match input.budget_bytes {
            Some(budget) => input.used_bytes.saturating_add(pending_bytes).saturating_add(item.remaining_bytes) <= budget,
            None => true,
        };
        if fits_budget {
            pending_bytes = pending_bytes.saturating_add(item.remaining_bytes);
        }
    }

    let required_bytes = target_remaining;
    let projected_bytes = input.used_bytes.saturating_add(pending_bytes).saturating_add(required_bytes);
    let shortfall_bytes = input.budget_bytes.map_or(0, |budget| projected_bytes.saturating_sub(budget));
    let recommended_budget_bytes = (shortfall_bytes > 0).then(|| recommended_budget(projected_bytes));
    let needed_disk_bytes = pending_bytes.saturating_add(required_bytes);
    let disk_shortfall_bytes = needed_disk_bytes.saturating_sub(input.free_bytes);

    let status = match (shortfall_bytes > 0, disk_shortfall_bytes > 0) {
        (false, false) => BudgetStatus::Ok,
        (true, false) => BudgetStatus::BudgetExceeded,
        (false, true) => BudgetStatus::DiskSpaceInsufficient,
        (true, true) => BudgetStatus::BothExceeded,
    };

    BudgetCheck {
        status,
        drive: input.drive,
        required_bytes,
        used_bytes: input.used_bytes,
        pending_bytes,
        projected_bytes,
        budget_bytes: input.budget_bytes,
        shortfall_bytes,
        recommended_budget_bytes,
        free_bytes: input.free_bytes,
        needed_disk_bytes,
        disk_shortfall_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(hash: &str, remaining_bytes: u64, active: bool, queue_rank: i64) -> PendingDownload {
        PendingDownload {
            info_hash: hash.to_owned(),
            remaining_bytes,
            active,
            queue_rank,
            added_at: queue_rank,
        }
    }

    fn base_input() -> BudgetEvaluationInput {
        BudgetEvaluationInput {
            drive: "D:\\".to_owned(),
            used_bytes: 0,
            budget_bytes: Some(10 * GIB),
            free_bytes: 100 * GIB,
            pending: Vec::new(),
            target_hashes: HashSet::new(),
            extra_required_bytes: 0,
        }
    }

    #[test]
    fn exact_budget_boundary_is_ok_and_one_byte_over_exceeds() {
        let mut exact = base_input();
        exact.used_bytes = 6 * GIB;
        exact.extra_required_bytes = 4 * GIB;
        let ok = evaluate_budget(exact);
        assert_eq!(ok.status, BudgetStatus::Ok);
        assert_eq!(ok.shortfall_bytes, 0);
        assert_eq!(ok.recommended_budget_bytes, None);

        let mut over = base_input();
        over.used_bytes = 6 * GIB;
        over.extra_required_bytes = 4 * GIB + 1;
        let exceeded = evaluate_budget(over);
        assert_eq!(exceeded.status, BudgetStatus::BudgetExceeded);
        assert_eq!(exceeded.shortfall_bytes, 1);
        assert_eq!(exceeded.recommended_budget_bytes, Some(11 * GIB));
    }

    #[test]
    fn accounts_for_active_and_budget_fitting_queued_downloads_without_blocked_noise() {
        let mut input = base_input();
        input.used_bytes = GIB;
        input.pending = vec![
            pending("active", 4 * GIB, true, 1),
            pending("blocked_big", 20 * GIB, false, 2),
            pending("queued_fits", 3 * GIB, false, 3),
        ];
        input.extra_required_bytes = 3 * GIB;

        let result = evaluate_budget(input);
        assert_eq!(result.pending_bytes, 7 * GIB);
        assert_eq!(result.projected_bytes, 11 * GIB);
        assert_eq!(result.shortfall_bytes, GIB);
        assert_eq!(result.status, BudgetStatus::BudgetExceeded);
        assert_eq!(result.recommended_budget_bytes, Some(11 * GIB));
    }

    #[test]
    fn distinguishes_physical_disk_space_from_configured_budget() {
        let mut disk_only = base_input();
        disk_only.budget_bytes = None;
        disk_only.free_bytes = 5 * GIB;
        disk_only.extra_required_bytes = 6 * GIB;
        let disk_res = evaluate_budget(disk_only);
        assert_eq!(disk_res.status, BudgetStatus::DiskSpaceInsufficient);
        assert_eq!(disk_res.shortfall_bytes, 0);
        assert_eq!(disk_res.disk_shortfall_bytes, GIB);
        assert_eq!(disk_res.recommended_budget_bytes, None);

        let mut both = base_input();
        both.budget_bytes = Some(8 * GIB);
        both.free_bytes = 9 * GIB;
        both.extra_required_bytes = 12 * GIB;
        let both_res = evaluate_budget(both);
        assert_eq!(both_res.status, BudgetStatus::BothExceeded);
        assert_eq!(both_res.shortfall_bytes, 4 * GIB);
        assert_eq!(both_res.disk_shortfall_bytes, 3 * GIB);
        assert_eq!(both_res.recommended_budget_bytes, Some(12 * GIB));
    }

    #[test]
    fn evaluates_blocked_existing_transfers_without_double_counting_downloaded_bytes() {
        let mut input = base_input();
        input.used_bytes = 5 * GIB;
        input.pending = vec![
            pending("active", 2 * GIB, true, 1),
            pending("blocked_a", 4 * GIB, false, 2),
            pending("blocked_b", 3 * GIB, false, 3),
        ];
        input.target_hashes = HashSet::from(["blocked_a".to_owned(), "blocked_b".to_owned()]);

        let result = evaluate_budget(input);
        assert_eq!(result.required_bytes, 7 * GIB);
        assert_eq!(result.pending_bytes, 2 * GIB);
        assert_eq!(result.projected_bytes, 14 * GIB);
        assert_eq!(result.needed_disk_bytes, 9 * GIB);
        assert_eq!(result.shortfall_bytes, 4 * GIB);
        assert_eq!(result.status, BudgetStatus::BudgetExceeded);
        assert_eq!(result.recommended_budget_bytes, Some(14 * GIB));
    }

    #[test]
    fn recommends_clean_rounded_budget_for_small_and_large_sizes() {
        assert_eq!(recommended_budget(10 * GIB), 10 * GIB);
        assert_eq!(recommended_budget(10 * GIB + 1), 11 * GIB);
        assert_eq!(recommended_budget(12 * MIB + 512), 13 * MIB);
        assert_eq!(recommended_budget(500 * KIB + 1), 501 * KIB);
        assert_eq!(recommended_budget(500), 500);
    }
}
