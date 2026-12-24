mod describe;
mod failures;
mod languages;
mod ranking;
mod result;
pub mod routes;
mod torrentio;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use watchit_core::AppResult;

pub use describe::quality_label;
#[cfg(test)]
pub use describe::SourceHealth;
pub use result::{Candidate, TorrentResult};
#[cfg(test)]
pub use result::Traits;

use crate::quality::Quality;
use crate::title_id::TitleId;
use crate::titles::Titles;

pub struct Ranked {
    pub candidates: Vec<Candidate>,
    pub hidden: usize,
}

#[derive(Default)]
pub struct LocalHints {
    pub cached_hashes: HashSet<String>,
    pub active_pack_hashes: HashSet<String>,
}

#[derive(Clone)]
pub struct Search {
    http: reqwest::Client,
    titles: Arc<dyn Titles>,
    trackers: Arc<Mutex<HashMap<String, Vec<String>>>>,
    cache: torrentio::Cache,
    failures: failures::Failures,
}

impl Search {
    pub fn new(http: reqwest::Client, titles: Arc<dyn Titles>) -> Self {
        Self {
            http,
            titles,
            trackers: Arc::default(),
            cache: torrentio::Cache::default(),
            failures: failures::Failures::default(),
        }
    }

    pub async fn ranked(&self, title: &TitleId, quality: &Quality) -> AppResult<Ranked> {
        self.ranked_with_hints(title, quality, &LocalHints::default()).await
    }

    pub async fn ranked_with_hints(&self, title: &TitleId, quality: &Quality, hints: &LocalHints) -> AppResult<Ranked> {
        let id = title.to_string();
        let (found, runtime) = tokio::join!(torrentio::streams(&self.http, &self.cache, title), self.titles.runtime_minutes(&id));
        let mut found = found?;
        self.remember(&found);
        let total = found.len();
        found.retain(|candidate| quality.admits(candidate));
        let hidden = total - found.len();
        let failed = self.failures.active();
        let is_episode = title.is_episode();
        let rank_context = ranking::RankContext {
            quality,
            runtime_minutes: runtime,
            is_episode,
            failed: &failed,
            cached_hashes: &hints.cached_hashes,
            active_pack_hashes: &hints.active_pack_hashes,
        };
        ranking::rank(&mut found, &rank_context);
        let describe_context = describe::DescribeContext {
            quality,
            is_episode,
            cached_hashes: &hints.cached_hashes,
            active_pack_hashes: &hints.active_pack_hashes,
        };
        describe::enrich(&mut found, &describe_context);
        Ok(Ranked { candidates: found, hidden })
    }

    pub fn mark_failed(&self, info_hash: &str) {
        self.failures.record(info_hash);
    }

    pub fn clear_failed(&self, info_hash: &str) {
        self.failures.clear(info_hash);
    }

    pub fn is_failed(&self, info_hash: &str) -> bool {
        self.failures.is_failed(info_hash)
    }

    pub async fn season_start(&self, series: &str, season: u32) -> TitleId {
        let first = self.titles.season_episodes(series, season).await.first().copied().unwrap_or(1);
        TitleId::episode(series, season, first)
    }

    pub fn trackers(&self, info_hash: &str) -> Vec<String> {
        self.trackers.lock().expect("trackers lock").get(info_hash).cloned().unwrap_or_default()
    }

    fn remember(&self, found: &[Candidate]) {
        let mut trackers = self.trackers.lock().expect("trackers lock");
        for candidate in found {
            let entry = trackers.entry(candidate.result.info_hash.clone()).or_default();
            if !candidate.trackers.is_empty() {
                *entry = candidate.trackers.clone();
            }
        }
    }
}
