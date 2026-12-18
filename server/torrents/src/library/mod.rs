pub mod routes;

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use ts_rs::TS;

use crate::release::{episode, files, video};
use crate::title_id::TitleId;
use crate::transfers::{Entry, Transfers};

#[derive(Clone, Debug, Serialize, TS)]
#[ts(export_to = "torrents/")]
pub struct LocalFile {
    pub info_hash: String,
    pub file_index: usize,
    pub name: String,
    pub size_bytes: u64,
    pub progress: f64,
    pub resolution: Option<String>,
    pub hdr: Vec<String>,
    pub quality_label: String,
    pub summary: String,
    pub tags: Vec<String>,
}

fn ratio(have: u64, size_bytes: u64) -> f64 {
    if size_bytes == 0 {
        0.0
    } else {
        (have as f64 / size_bytes as f64).min(1.0)
    }
}

fn build_local_file(entry: &Entry, file_index: usize, name: &str, size_bytes: u64, have: u64, selected: bool) -> LocalFile {
    let text = format!("{} {name}", entry.record.name);
    let parsed_resolution = video::resolution(&text);
    let quality_text = crate::search::quality_label(parsed_resolution).to_owned();
    let progress = ratio(have, size_bytes);
    let hdr: Vec<String> = video::hdr(&text).into_iter().map(|hdr| hdr.label().to_owned()).collect();
    let mut tags = Vec::new();
    let lead = if progress >= 1.0 {
        tags.push("Downloaded".to_owned());
        "Already downloaded"
    } else if selected && progress > 0.0 {
        tags.push("Pre-buffered".to_owned());
        "Pre-buffered"
    } else {
        tags.push("Same season pack".to_owned());
        "Same season pack"
    };
    if !hdr.is_empty() {
        tags.push("HDR".to_owned());
    }
    let summary = if quality_text == "Unknown" {
        lead.to_owned()
    } else {
        format!("{lead} · {quality_text}")
    };
    LocalFile {
        info_hash: entry.record.info_hash.clone(),
        file_index,
        name: name.to_owned(),
        size_bytes,
        progress,
        resolution: parsed_resolution.map(|resolution| resolution.label().to_owned()),
        hdr,
        quality_label: quality_text,
        summary,
        tags,
    }
}

fn entry_series(title_id: &str) -> Option<String> {
    match TitleId::parse(title_id).ok()? {
        TitleId::Title(series) => Some(series),
        TitleId::Episode { series, .. } => Some(series),
    }
}

pub fn local_files_from(entries: &HashMap<String, Entry>, title_id: &str) -> Vec<LocalFile> {
    let mut seen: HashSet<(String, usize)> = HashSet::new();
    let mut found: Vec<(bool, i64, LocalFile)> = Vec::new();

    for entry in entries.values() {
        let progress = entry.progress();
        for (file, (_, have)) in entry.files.iter().zip(progress.per_file) {
            if file.title_id.as_deref() != Some(title_id) {
                continue;
            }
            seen.insert((entry.record.info_hash.clone(), file.index));
            found.push((
                true,
                entry.record.added_at,
                build_local_file(entry, file.index, &file.name, file.size_bytes, have, true),
            ));
        }
    }

    if let Ok(TitleId::Episode { series, season, episode }) = TitleId::parse(title_id) {
        for entry in entries.values() {
            if entry.available.is_empty() || entry.record.error.is_some() || entry.relocation.is_some() {
                continue;
            }
            if entry_series(&entry.record.title_id).as_deref() != Some(series.as_str()) {
                continue;
            }
            let have_list = entry
                .engine
                .as_ref()
                .map(|engine| engine.stats.file_progress.as_slice())
                .unwrap_or_default();
            for file in &entry.available {
                if !files::is_feature(&file.path) {
                    continue;
                }
                if seen.contains(&(entry.record.info_hash.clone(), file.index)) {
                    continue;
                }
                let matched = episode::file_episode(&file.path, &entry.record.name)
                    .is_some_and(|found| found.season == season && found.episode == episode);
                if !matched {
                    continue;
                }
                let have = have_list.get(file.index).copied().unwrap_or(0).min(file.size_bytes);
                seen.insert((entry.record.info_hash.clone(), file.index));
                found.push((
                    false,
                    entry.record.added_at,
                    build_local_file(entry, file.index, &file.path, file.size_bytes, have, false),
                ));
            }
        }
    }

    found.sort_by(|a, b| {
        b.2.progress
            .total_cmp(&a.2.progress)
            .then(b.0.cmp(&a.0))
            .then(b.1.cmp(&a.1))
    });
    found.into_iter().map(|(_, _, file)| file).collect()
}

pub fn local_files(transfers: &Transfers, title_id: &str) -> Vec<LocalFile> {
    let entries = transfers.entries();
    local_files_from(&entries, title_id)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::engine::MetadataFile;
    use crate::transfers::model::Kind;
    use crate::transfers::{FileRecord, Record};

    fn pack_entry(hash: &str, record_title: &str, error: Option<&str>) -> Entry {
        let mut entry = Entry::new(
            Record {
                info_hash: hash.to_owned(),
                name: "Show.S01.1080p.WEB-DL".to_owned(),
                title_id: record_title.to_owned(),
                kind: Kind::Stream,
                paused: false,
                added_at: 100,
                last_used_at: 100,
                uploaded_bytes: 0,
                seeded_seconds: 0,
                isolated: true,
                trackers: crate::engine::Trackers::Public(Vec::new()),
                error: error.map(str::to_owned),
                picks: Vec::new(),
                notify_when_ready: false,
                pinned: false,
                download_dir: PathBuf::from("D:\\Media\\Torrents"),
            },
            vec![FileRecord {
                index: 0,
                name: "Show.S01E01.1080p.mkv".to_owned(),
                size_bytes: 1_000_000,
                title_id: Some(record_title.to_owned()),
            }],
        );
        entry.available = vec![
            MetadataFile {
                index: 0,
                path: "Show.S01E01.1080p.mkv".to_owned(),
                size_bytes: 1_000_000,
            },
            MetadataFile {
                index: 1,
                path: "Show.S01E02.1080p.mkv".to_owned(),
                size_bytes: 1_200_000,
            },
            MetadataFile {
                index: 2,
                path: "Sample/Show.S01E02.sample.mkv".to_owned(),
                size_bytes: 50_000,
            },
        ];
        entry
    }

    #[test]
    fn reuses_attached_season_pack_for_adjacent_episode() {
        let mut entries = HashMap::new();
        entries.insert("pack".to_owned(), pack_entry("pack", "tt1234567:1:1", None));
        entries.insert("broken".to_owned(), pack_entry("broken", "tt1234567:1:1", Some("failed")));
        entries.insert("other".to_owned(), pack_entry("other", "tt9999999:1:1", None));

        let ep2 = local_files_from(&entries, "tt1234567:1:2");
        assert_eq!(ep2.len(), 1);
        assert_eq!(ep2[0].info_hash, "pack");
        assert_eq!(ep2[0].file_index, 1);
        assert_eq!(ep2[0].resolution.as_deref(), Some("1080p"));

        let ep1 = local_files_from(&entries, "tt1234567:1:1");
        assert_eq!(ep1.len(), 2);
        assert_eq!(ep1[0].file_index, 0);
    }
}
