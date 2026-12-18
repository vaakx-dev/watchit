use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::model::Kind;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub enum Choice {
    Files { indexes: Vec<usize> },
    All,
    Main,
    Season { season: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub title_id: String,
    pub choice: Choice,
}

impl Pick {
    pub fn files_or(title_id: &str, file_indexes: Option<Vec<usize>>, fallback: Choice) -> Self {
        let choice = file_indexes.map_or(fallback, |indexes| Choice::Files { indexes });
        Self {
            title_id: title_id.to_owned(),
            choice,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub info_hash: String,
    pub name: String,
    pub title_id: String,
    pub kind: Kind,
    pub paused: bool,
    pub added_at: i64,
    pub last_used_at: i64,
    pub uploaded_bytes: u64,
    pub seeded_seconds: u64,
    pub trackers: crate::engine::Trackers,
    pub error: Option<String>,
    pub picks: Vec<Pick>,
    pub notify_when_ready: bool,
    pub pinned: bool,
    pub download_dir: PathBuf,
    pub isolated: bool,
}

fn legacy_folder_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() { "torrent".to_owned() } else { trimmed.to_owned() }
}

impl Record {
    pub fn output_folder(&self, metadata: &crate::engine::Metadata) -> PathBuf {
        if self.isolated {
            return self.download_dir.join(&self.info_hash);
        }
        if metadata.files.len() > 1 {
            return self.download_dir.join(legacy_folder_name(&metadata.name));
        }
        self.download_dir.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRecord {
    pub index: usize,
    pub name: String,
    pub size_bytes: u64,
    pub title_id: Option<String>,
}
