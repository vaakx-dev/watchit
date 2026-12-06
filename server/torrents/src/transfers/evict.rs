use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use librqbit::TorrentStatsState;

use super::entry::Entry;
use super::model::Kind;
use crate::locations::root_of;
use crate::release::{episode, files};
use crate::title_id::TitleId;

pub const STREAM_IDLE_PAUSE_SECS: i64 = 15 * 60;
pub const STREAM_ERROR_EVICT_SECS: i64 = 5 * 60;
pub const STREAM_GRACE_SECS: i64 = 10 * 60;
pub const STREAM_IDLE_EVICT_SECS: i64 = 6 * 60 * 60;
pub const WATCHED_GRACE_SECS: i64 = 60;
pub const STREAM_CACHE_BUDGET_BYTES: u64 = 50 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct EvictPolicy {
    pub disk_budget_bytes: Option<u64>,
    pub stream_cache_budget_bytes: u64,
    pub auto_remove_watched: bool,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub info_hash: String,
    pub kind: Kind,
    pub readers: usize,
    pub prebuffering: bool,
    pub relocating: bool,
    pub pinned: bool,
    pub unresolved: bool,
    pub errored: bool,
    pub finished: bool,
    pub is_episode: bool,
    pub watched: bool,
    pub last_used_at: i64,
    pub downloaded_bytes: u64,
    pub drive: PathBuf,
}

impl Candidate {
    pub(crate) fn unprotected(&self) -> bool {
        self.readers == 0 && !self.prebuffering && !self.relocating && !self.pinned
    }

    pub(crate) fn watched_reclaimable(&self) -> bool {
        if !self.unprotected() || !self.watched {
            return false;
        }
        self.kind == Kind::Stream || (self.kind == Kind::Download && self.is_episode && self.finished)
    }

    fn stream_evictable(&self) -> bool {
        self.kind == Kind::Stream && self.unprotected()
    }

    fn watched_download_evictable(&self, auto_remove_watched: bool) -> bool {
        auto_remove_watched
            && self.kind == Kind::Download
            && self.is_episode
            && self.finished
            && self.watched
            && self.unprotected()
    }

    fn idle_secs(&self, now: i64) -> i64 {
        now.saturating_sub(self.last_used_at)
    }

    fn expired(&self, now: i64) -> bool {
        let idle = self.idle_secs(now);
        if (self.errored || self.unresolved) && idle >= STREAM_ERROR_EVICT_SECS {
            return true;
        }
        idle >= STREAM_IDLE_EVICT_SECS
    }
}

fn series_of(raw_title_id: &str) -> Option<String> {
    TitleId::parse(raw_title_id).ok().map(|parsed| match parsed {
        TitleId::Title(id) => id,
        TitleId::Episode { series, .. } => series,
    })
}

pub fn entry_watched_state(entry: &Entry, watched_ids: &HashSet<String>) -> (bool, bool) {
    let series = series_of(&entry.record.title_id);
    let mut available_episodes = HashSet::new();
    let mut unresolved_video = false;
    let mut video_count = 0usize;

    for file in &entry.available {
        if !files::is_video(&file.path) {
            continue;
        }
        video_count += 1;
        if let (Some(series), Some(found)) = (series.as_deref(), episode::file_episode(&file.path, &entry.record.name)) {
            available_episodes.insert(TitleId::episode(series, found.season, found.episode).to_string());
        } else {
            unresolved_video = true;
        }
    }

    let mut file_episodes = HashSet::new();
    for file in &entry.files {
        if let Some(title_id) = &file.title_id
            && TitleId::parse(title_id).is_ok_and(|parsed| parsed.is_episode())
        {
            file_episodes.insert(title_id.clone());
        }
    }

    let is_season_pack = available_episodes.len() > 1 || file_episodes.len() > 1 || (video_count > 1 && !available_episodes.is_empty());
    if is_season_pack {
        if unresolved_video || available_episodes.is_empty() && file_episodes.is_empty() {
            return (true, false);
        }
        let all_ids: HashSet<String> = available_episodes.into_iter().chain(file_episodes).collect();
        let all_watched = !all_ids.is_empty() && all_ids.iter().all(|id| watched_ids.contains(id));
        return (true, all_watched);
    }

    if let Some(single_episode) = file_episodes.into_iter().next().or_else(|| available_episodes.into_iter().next()) {
        return (true, watched_ids.contains(&single_episode));
    }

    match TitleId::parse(&entry.record.title_id) {
        Ok(TitleId::Episode { .. }) => (true, watched_ids.contains(&entry.record.title_id)),
        Ok(TitleId::Title(id)) => (false, watched_ids.contains(&id)),
        Err(_) => (false, false),
    }
}

pub fn is_evictable(
    entry: &Entry,
    prebuffering: bool,
    auto_remove_watched: bool,
    watched_ids: &HashSet<String>,
) -> bool {
    if entry.readers > 0 || prebuffering || entry.relocation.is_some() || entry.record.pinned {
        return false;
    }
    if entry.record.kind == Kind::Stream {
        return true;
    }
    if auto_remove_watched && entry.record.kind == Kind::Download && entry.progress().finished() {
        let (is_episode, watched) = entry_watched_state(entry, watched_ids);
        return is_episode && watched;
    }
    false
}

pub fn candidates(
    entries: &HashMap<String, Entry>,
    prebuffering: &HashSet<String>,
    watched_ids: &HashSet<String>,
) -> Vec<Candidate> {
    entries
        .values()
        .map(|entry| {
            let progress = entry.progress();
            let errored = entry.record.error.is_some() || matches!(progress.engine_state(), Some(TorrentStatsState::Error));
            let (is_episode, watched) = entry_watched_state(entry, watched_ids);
            Candidate {
                info_hash: entry.record.info_hash.clone(),
                kind: entry.record.kind,
                readers: entry.readers,
                prebuffering: prebuffering.contains(&entry.record.info_hash),
                relocating: entry.relocation.is_some(),
                pinned: entry.record.pinned,
                unresolved: entry.handle.is_none(),
                errored,
                finished: progress.finished(),
                is_episode,
                watched,
                last_used_at: entry.record.last_used_at,
                downloaded_bytes: progress.downloaded_bytes,
                drive: root_of(&entry.record.download_dir),
            }
        })
        .collect()
}

fn evict_over_budget(
    candidates: &[Candidate],
    evicted: &mut HashSet<String>,
    order: &mut Vec<String>,
    mut excess_by_drive: HashMap<PathBuf, u64>,
    min_idle_secs: i64,
    now: i64,
) {
    let mut eligible: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| {
            candidate.stream_evictable() && !evicted.contains(&candidate.info_hash) && candidate.idle_secs(now) >= min_idle_secs
        })
        .collect();
    eligible.sort_by(|a, b| {
        b.watched
            .cmp(&a.watched)
            .then_with(|| a.last_used_at.cmp(&b.last_used_at))
            .then_with(|| a.info_hash.cmp(&b.info_hash))
    });
    for candidate in eligible {
        let excess = excess_by_drive.entry(candidate.drive.clone()).or_insert(0);
        if *excess == 0 {
            continue;
        }
        *excess = excess.saturating_sub(candidate.downloaded_bytes);
        if evicted.insert(candidate.info_hash.clone()) {
            order.push(candidate.info_hash.clone());
        }
    }
}

fn excess_by_drive<'a>(items: impl Iterator<Item = &'a Candidate>, budget: u64) -> HashMap<PathBuf, u64> {
    let mut used: HashMap<PathBuf, u64> = HashMap::new();
    for item in items {
        *used.entry(item.drive.clone()).or_insert(0) += item.downloaded_bytes;
    }
    used.into_iter()
        .map(|(drive, bytes)| (drive, bytes.saturating_sub(budget)))
        .collect()
}

pub fn plan_evictions(candidates: &[Candidate], policy: &EvictPolicy) -> Vec<String> {
    let mut evicted = HashSet::new();
    let mut order = Vec::new();

    let mut watched_ready: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| {
            let eligible = (candidate.stream_evictable() && candidate.watched)
                || candidate.watched_download_evictable(policy.auto_remove_watched);
            eligible && candidate.idle_secs(policy.now) >= WATCHED_GRACE_SECS
        })
        .collect();
    watched_ready.sort_by(|a, b| a.last_used_at.cmp(&b.last_used_at).then_with(|| a.info_hash.cmp(&b.info_hash)));
    for candidate in watched_ready {
        if evicted.insert(candidate.info_hash.clone()) {
            order.push(candidate.info_hash.clone());
        }
    }

    let mut expired: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| {
            candidate.stream_evictable() && !evicted.contains(&candidate.info_hash) && candidate.expired(policy.now)
        })
        .collect();
    expired.sort_by(|a, b| a.last_used_at.cmp(&b.last_used_at).then_with(|| a.info_hash.cmp(&b.info_hash)));
    for candidate in expired {
        if evicted.insert(candidate.info_hash.clone()) {
            order.push(candidate.info_hash.clone());
        }
    }

    let stream_excess = excess_by_drive(
        candidates
            .iter()
            .filter(|candidate| candidate.kind == Kind::Stream && !evicted.contains(&candidate.info_hash)),
        policy.stream_cache_budget_bytes,
    );
    evict_over_budget(candidates, &mut evicted, &mut order, stream_excess, STREAM_GRACE_SECS, policy.now);

    if let Some(budget) = policy.disk_budget_bytes {
        let total_excess = excess_by_drive(
            candidates.iter().filter(|candidate| !evicted.contains(&candidate.info_hash)),
            budget,
        );
        evict_over_budget(candidates, &mut evicted, &mut order, total_excess, 0, policy.now);
    }

    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MetadataFile;
    use crate::transfers::{FileRecord, Record};

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn range(&mut self, upper: u64) -> u64 {
            self.next() % upper
        }
    }

    fn candidate(hash: &str, kind: Kind, last_used_at: i64, downloaded_bytes: u64) -> Candidate {
        Candidate {
            info_hash: hash.to_owned(),
            kind,
            readers: 0,
            prebuffering: false,
            relocating: false,
            pinned: false,
            unresolved: false,
            errored: false,
            finished: false,
            is_episode: true,
            watched: false,
            last_used_at,
            downloaded_bytes,
            drive: PathBuf::from("D:\\"),
        }
    }

    fn entry_with_available(title_id: &str, name: &str, available: Vec<&str>) -> Entry {
        let mut entry = Entry::new(
            Record {
                info_hash: "a".repeat(40),
                name: name.to_owned(),
                title_id: title_id.to_owned(),
                kind: Kind::Download,
                paused: false,
                added_at: 10,
                last_used_at: 10,
                uploaded_bytes: 0,
                seeded_seconds: 0,
                trackers: Vec::new(),
                error: None,
                picks: Vec::new(),
                notify_when_ready: false,
                pinned: false,
                download_dir: PathBuf::from("D:\\Media"),
            },
            vec![FileRecord {
                index: 0,
                name: available.first().copied().unwrap_or("video.mkv").to_owned(),
                size_bytes: 1_000,
                title_id: Some(title_id.to_owned()),
            }],
        );
        entry.available = available
            .into_iter()
            .enumerate()
            .map(|(index, path)| MetadataFile {
                index,
                path: path.to_owned(),
                size_bytes: 1_000,
            })
            .collect();
        entry
    }

    #[test]
    fn evicts_idle_and_errored_streams_but_keeps_active_and_downloads() {
        let now = 100_000;
        let mut active = candidate("active", Kind::Stream, now - STREAM_IDLE_EVICT_SECS - 10, 1_000);
        active.readers = 1;
        let mut prebuffering = candidate("prebuffering", Kind::Stream, now - STREAM_IDLE_EVICT_SECS - 10, 10_000);
        prebuffering.prebuffering = true;
        let mut errored_old = candidate("errored_old", Kind::Stream, now - STREAM_ERROR_EVICT_SECS, 100);
        errored_old.errored = true;
        let mut errored_fresh = candidate("errored_fresh", Kind::Stream, now - STREAM_ERROR_EVICT_SECS + 10, 100);
        errored_fresh.errored = true;
        let mut unresolved_old = candidate("unresolved_old", Kind::Stream, now - STREAM_ERROR_EVICT_SECS - 5, 0);
        unresolved_old.unresolved = true;
        let idle_old = candidate("idle_old", Kind::Stream, now - STREAM_IDLE_EVICT_SECS - 1, 5_000);
        let download_old = candidate("download_old", Kind::Download, now - STREAM_IDLE_EVICT_SECS * 10, 50_000);
        let mut moving = candidate("moving", Kind::Stream, now - STREAM_IDLE_EVICT_SECS - 10, 5_000);
        moving.relocating = true;

        let list = [active, prebuffering, errored_old, errored_fresh, unresolved_old, idle_old, download_old, moving];
        let policy = EvictPolicy {
            disk_budget_bytes: None,
            stream_cache_budget_bytes: STREAM_CACHE_BUDGET_BYTES,
            auto_remove_watched: true,
            now,
        };
        let evicted = plan_evictions(&list, &policy);
        assert_eq!(evicted, vec!["idle_old", "unresolved_old", "errored_old"]);
    }

    #[test]
    fn watched_streams_and_completed_tv_downloads_auto_clean_safely() {
        let now = 50_000;
        let mut watched_stream = candidate("watched_stream", Kind::Stream, now - WATCHED_GRACE_SECS, 2_000);
        watched_stream.watched = true;

        let mut watched_stream_active = candidate("watched_stream_active", Kind::Stream, now - WATCHED_GRACE_SECS - 50, 2_000);
        watched_stream_active.watched = true;
        watched_stream_active.readers = 1;

        let mut watched_stream_prebuffer = candidate("watched_stream_prebuffer", Kind::Stream, now - WATCHED_GRACE_SECS - 50, 2_000);
        watched_stream_prebuffer.watched = true;
        watched_stream_prebuffer.prebuffering = true;

        let mut watched_ep_download = candidate("watched_ep_download", Kind::Download, now - WATCHED_GRACE_SECS - 10, 3_000);
        watched_ep_download.watched = true;
        watched_ep_download.finished = true;
        watched_ep_download.is_episode = true;

        let mut watched_movie_download = candidate("watched_movie_download", Kind::Download, now - WATCHED_GRACE_SECS - 10, 8_000);
        watched_movie_download.watched = true;
        watched_movie_download.finished = true;
        watched_movie_download.is_episode = false;

        let mut watched_incomplete_download = candidate("watched_incomplete_download", Kind::Download, now - WATCHED_GRACE_SECS - 10, 1_500);
        watched_incomplete_download.watched = true;
        watched_incomplete_download.finished = false;
        watched_incomplete_download.is_episode = true;

        let unwatched_ep_download = candidate("unwatched_ep_download", Kind::Download, now - WATCHED_GRACE_SECS - 10, 3_000);

        let list = [
            watched_stream,
            watched_stream_active,
            watched_stream_prebuffer,
            watched_ep_download,
            watched_movie_download,
            watched_incomplete_download,
            unwatched_ep_download,
        ];

        let enabled = EvictPolicy {
            disk_budget_bytes: None,
            stream_cache_budget_bytes: STREAM_CACHE_BUDGET_BYTES,
            auto_remove_watched: true,
            now,
        };
        assert_eq!(plan_evictions(&list, &enabled), vec!["watched_ep_download", "watched_stream"]);

        let disabled = EvictPolicy {
            auto_remove_watched: false,
            ..enabled
        };
        assert_eq!(plan_evictions(&list, &disabled), vec!["watched_stream"]);
    }

    #[test]
    fn season_pack_only_counts_as_watched_when_every_episode_is_watched() {
        let pack = entry_with_available(
            "tt0903747:1:1",
            "Breaking.Bad.S01.1080p",
            vec![
                "Breaking.Bad.S01E01.1080p.mkv",
                "Breaking.Bad.S01E02.1080p.mkv",
                "Breaking.Bad.S01E01.en.srt",
            ],
        );

        let partial = HashSet::from(["tt0903747:1:1".to_owned()]);
        assert_eq!(entry_watched_state(&pack, &partial), (true, false));

        let complete = HashSet::from(["tt0903747:1:1".to_owned(), "tt0903747:1:2".to_owned()]);
        assert_eq!(entry_watched_state(&pack, &complete), (true, true));
    }

    #[test]
    fn stream_cache_cap_respects_grace_window_and_prioritizes_watched_then_oldest() {
        let now = 50_000;
        let fresh = candidate("fresh", Kind::Stream, now - 30, 8_000);
        let older_unwatched = candidate("older_unwatched", Kind::Stream, now - STREAM_GRACE_SECS - 100, 8_000);
        let mut newer_watched = candidate("newer_watched", Kind::Stream, now - 20, 8_000);
        newer_watched.watched = true;

        let list = [fresh, older_unwatched, newer_watched];
        let policy = EvictPolicy {
            disk_budget_bytes: None,
            stream_cache_budget_bytes: 16_000,
            auto_remove_watched: true,
            now,
        };
        assert_eq!(plan_evictions(&list, &policy), vec!["older_unwatched"]);

        let tight = EvictPolicy {
            disk_budget_bytes: Some(16_000),
            stream_cache_budget_bytes: STREAM_CACHE_BUDGET_BYTES,
            auto_remove_watched: true,
            now,
        };
        assert_eq!(plan_evictions(&list, &tight), vec!["newer_watched"]);
    }

    #[test]
    fn user_budget_evicts_streams_even_within_grace_window_never_downloads() {
        let now = 50_000;
        let fresh_stream = candidate("fresh_stream", Kind::Stream, now - 10, 10_000);
        let download = candidate("download", Kind::Download, now - 10_000, 20_000);
        let list = [fresh_stream, download];
        let policy = EvictPolicy {
            disk_budget_bytes: Some(25_000),
            stream_cache_budget_bytes: STREAM_CACHE_BUDGET_BYTES,
            auto_remove_watched: true,
            now,
        };
        assert_eq!(plan_evictions(&list, &policy), vec!["fresh_stream"]);
    }

    #[test]
    fn property_invariants_across_seeded_scenarios() {
        let mut rng = Rng(0x5EED_CAFE_1234_5678);
        let drives = [PathBuf::from("C:\\"), PathBuf::from("D:\\")];
        for case in 0..80 {
            let now = 1_000_000;
            let count = (rng.range(16) + 1) as usize;
            let mut list = Vec::with_capacity(count);
            for idx in 0..count {
                let kind = if rng.range(3) == 0 { Kind::Download } else { Kind::Stream };
                let readers = if rng.range(4) == 0 { 1 } else { 0 };
                let prebuffering = rng.range(7) == 0;
                let relocating = rng.range(8) == 0;
                let pinned = rng.range(7) == 0;
                let unresolved = rng.range(6) == 0;
                let errored = rng.range(6) == 0;
                let finished = rng.range(2) == 0;
                let is_episode = rng.range(3) != 0;
                let watched = rng.range(4) == 0;
                let age = rng.range((STREAM_IDLE_EVICT_SECS * 2) as u64) as i64;
                let bytes = rng.range(12) * 1024 * 1024 * 1024;
                let drive = drives[rng.range(drives.len() as u64) as usize].clone();
                list.push(Candidate {
                    info_hash: format!("case{case}_item{idx:02}"),
                    kind,
                    readers,
                    prebuffering,
                    relocating,
                    pinned,
                    unresolved,
                    errored,
                    finished,
                    is_episode,
                    watched,
                    last_used_at: now - age,
                    downloaded_bytes: bytes,
                    drive,
                });
            }
            let disk_budget = if rng.range(2) == 0 {
                None
            } else {
                Some((rng.range(40) + 5) * 1024 * 1024 * 1024)
            };
            let policy = EvictPolicy {
                disk_budget_bytes: disk_budget,
                stream_cache_budget_bytes: STREAM_CACHE_BUDGET_BYTES,
                auto_remove_watched: rng.range(2) == 0,
                now,
            };
            let evicted = plan_evictions(&list, &policy);
            let unique: HashSet<&str> = evicted.iter().map(String::as_str).collect();
            assert_eq!(unique.len(), evicted.len(), "duplicate eviction in case {case}");

            let by_hash: HashMap<&str, &Candidate> = list.iter().map(|c| (c.info_hash.as_str(), c)).collect();
            for hash in &evicted {
                let item = by_hash[hash.as_str()];
                assert_eq!(item.readers, 0, "evicted active reader in case {case}");
                assert!(!item.prebuffering, "evicted prebuffering transfer in case {case}");
                assert!(!item.relocating, "evicted relocating transfer in case {case}");
                assert!(!item.pinned, "evicted pinned transfer in case {case}");
                if item.kind == Kind::Download {
                    assert!(policy.auto_remove_watched, "evicted download with auto_remove_watched=false in case {case}");
                    assert!(item.is_episode, "evicted movie download in case {case}");
                    assert!(item.finished, "evicted unfinished download in case {case}");
                    assert!(item.watched, "evicted unwatched download in case {case}");
                }
            }
        }
    }

    #[test]
    fn pinned_transfers_are_never_evicted_by_watched_or_budget_cleanup() {
        let now = 500_000;
        let mut pinned_download = candidate("pinned_download", Kind::Download, now - STREAM_IDLE_EVICT_SECS * 2, 4_000);
        pinned_download.watched = true;
        pinned_download.finished = true;
        pinned_download.is_episode = true;
        pinned_download.pinned = true;

        let mut pinned_stream = candidate("pinned_stream", Kind::Stream, now - STREAM_IDLE_EVICT_SECS * 2, 100_000);
        pinned_stream.watched = true;
        pinned_stream.pinned = true;

        let mut unpinned_download = candidate("unpinned_download", Kind::Download, now - WATCHED_GRACE_SECS - 10, 4_000);
        unpinned_download.watched = true;
        unpinned_download.finished = true;
        unpinned_download.is_episode = true;

        let policy = EvictPolicy {
            disk_budget_bytes: Some(1_000),
            stream_cache_budget_bytes: 1_000,
            auto_remove_watched: true,
            now,
        };
        let evicted = plan_evictions(&[pinned_download, pinned_stream, unpinned_download], &policy);
        assert_eq!(evicted, vec!["unpinned_download"]);
    }
}
