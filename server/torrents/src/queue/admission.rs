use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::locations::free_bytes;
use crate::settings::Settings;
use crate::transfers::model::StorageBlock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitReason {
    PausedWhileWatching,
    Stalled,
    DiskBudget,
    DiskSpace,
}

impl WaitReason {
    pub fn message(self) -> &'static str {
        match self {
            Self::PausedWhileWatching => "Paused while you're watching.",
            Self::Stalled => "No progress. Retrying automatically.",
            Self::DiskBudget => "Waiting for room in the disk budget.",
            Self::DiskSpace => "Waiting for free disk space.",
        }
    }

    pub fn storage_block(self) -> Option<StorageBlock> {
        match self {
            Self::DiskBudget => Some(StorageBlock::DiskBudget),
            Self::DiskSpace => Some(StorageBlock::DiskSpace),
            Self::PausedWhileWatching | Self::Stalled => None,
        }
    }
}

struct Room {
    budget: Option<u64>,
    disk: u64,
}

pub struct Admission {
    slots: u32,
    budget_bytes: Option<u64>,
    used: HashMap<PathBuf, u64>,
    drives: HashMap<PathBuf, Room>,
}

impl Admission {
    pub fn new(settings: &Settings, used: HashMap<PathBuf, u64>) -> Self {
        Self {
            slots: settings.max_active,
            budget_bytes: settings.disk_budget_bytes,
            used,
            drives: HashMap::new(),
        }
    }

    fn room(&mut self, drive: &Path) -> &mut Room {
        let used = self.used.get(drive).copied().unwrap_or(0);
        let budget = self.budget_bytes.map(|budget| budget.saturating_sub(used));
        self.drives.entry(drive.to_path_buf()).or_insert_with(|| Room {
            budget,
            disk: free_bytes(drive),
        })
    }

    pub fn admit(&mut self, drive: &Path, remaining: u64) -> Result<(), Option<WaitReason>> {
        if self.slots == 0 {
            return Err(None);
        }
        let room = self.room(drive);
        if remaining > room.disk {
            return Err(Some(WaitReason::DiskSpace));
        }
        if room.budget.is_some_and(|budget| remaining > budget) {
            return Err(Some(WaitReason::DiskBudget));
        }
        room.budget = room.budget.map(|budget| budget - remaining);
        room.disk -= remaining;
        self.slots -= 1;
        Ok(())
    }
}
