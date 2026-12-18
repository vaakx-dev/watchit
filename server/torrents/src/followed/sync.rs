use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use watchit_core::AppResult;

use super::{FollowedShow, clamp_ahead_count, store};
use crate::library;
use crate::quality::Quality;
use crate::title_id::TitleId;
use crate::transfers::model::Kind;
use crate::transfers::{Choice, Entry, Pick, Transfers, watched};

const SYNC_INTERVAL: Duration = Duration::from_secs(15 * 60);

pub fn upcoming_episodes(episodes: &[(u32, u32, String)], watched_ids: &HashSet<String>, ahead_count: u32) -> Vec<String> {
    let limit = clamp_ahead_count(ahead_count) as usize;
    let start_index = episodes
        .iter()
        .rposition(|(_, _, id)| watched_ids.contains(id))
        .map_or(0, |index| index + 1);
    episodes[start_index..]
        .iter()
        .filter(|(_, _, id)| !watched_ids.contains(id))
        .take(limit)
        .map(|(_, _, id)| id.clone())
        .collect()
}

pub fn needed_episodes(upcoming: &[String], downloaded_ids: &HashSet<String>) -> Vec<String> {
    upcoming.iter().filter(|id| !downloaded_ids.contains(*id)).cloned().collect()
}

fn upcoming_for_viewers(episodes: &[(u32, u32, String)], viewers: &[HashSet<String>], ahead_count: u32) -> Vec<String> {
    let wanted: HashSet<_> = viewers
        .iter()
        .flat_map(|watched| upcoming_episodes(episodes, watched, ahead_count))
        .collect();
    episodes
        .iter()
        .filter(|(_, _, id)| wanted.contains(id))
        .map(|(_, _, id)| id.clone())
        .collect()
}

fn downloaded_episode_ids<'a>(entries: impl Iterator<Item = &'a Entry>) -> HashSet<String> {
    let mut ids = HashSet::new();
    for entry in entries.filter(|entry| entry.record.kind == Kind::Download && !entry.failed()) {
        ids.insert(entry.record.title_id.clone());
        ids.extend(entry.record.picks.iter().map(|pick| pick.title_id.clone()));
        ids.extend(entry.files.iter().filter_map(|file| file.title_id.clone()));
    }
    ids
}

async fn resolve_series_episodes(transfers: &Transfers, series_id: &str) -> Vec<(u32, u32, String)> {
    let series = series_id.to_owned();
    let from_db = transfers
        .db
        .run(move |conn| store::series_episodes(conn, &series))
        .await
        .unwrap_or_default();
    if !from_db.is_empty() {
        return from_db;
    }
    let season_one = transfers.titles.season_episodes(series_id, 1).await;
    season_one
        .into_iter()
        .map(|episode| (1, episode, TitleId::episode(series_id, 1, episode).to_string()))
        .collect()
}

fn usable(transfers: &Transfers, hash: &str) -> bool {
    !transfers.search.is_failed(hash) && !transfers.entries().get(hash).is_some_and(Entry::failed)
}

async fn source(transfers: &Transfers, episode_id: &str, quality: &Quality) -> AppResult<Option<(String, Pick)>> {
    if let Some(local) = library::local_files(transfers, episode_id)
        .into_iter()
        .find(|file| usable(transfers, &file.info_hash))
    {
        let pick = Pick::files_or(episode_id, Some(vec![local.file_index]), Choice::Main);
        return Ok(Some((local.info_hash, pick)));
    }
    let parsed = TitleId::parse(episode_id)?;
    let hints = transfers.local_hints(&parsed);
    let found = transfers.search.ranked_with_hints(&parsed, quality, &hints).await?;
    let Some(best) = found.candidates.iter().find(|candidate| {
        candidate.result.seeders.is_none_or(|seeders| seeders > 0) && !candidate.traits.cam && usable(transfers, &candidate.result.info_hash)
    }) else {
        return Ok(None);
    };
    let pick = Pick::files_or(episode_id, best.result.file_index.map(|index| vec![index]), Choice::Main);
    Ok(Some((best.result.info_hash.clone(), pick)))
}

async fn sync_show(transfers: &Arc<Transfers>, show: &FollowedShow, changes: &mut tokio::sync::watch::Receiver<()>) -> AppResult<()> {
    let episodes = tokio::select! {
        _ = changes.changed() => return Ok(()),
        episodes = resolve_series_episodes(transfers, &show.series_id) => episodes,
    };
    if episodes.is_empty() {
        return Ok(());
    }
    let titles = episodes.iter().map(|(_, _, id)| id.clone()).collect();
    let viewers = transfers.db.run(move |conn| watched::by_profile(conn, &titles)).await?;
    let upcoming = upcoming_for_viewers(&episodes, &viewers, show.ahead_count);
    let existing = downloaded_episode_ids(transfers.entries().values());
    let quality = match show.quality_profile {
        Some(profile) => Quality::default().with_profile(profile),
        None => Quality::default(),
    };
    for episode_id in needed_episodes(&upcoming, &existing) {
        let result = tokio::select! {
            _ = changes.changed() => return Ok(()),
            result = source(transfers, &episode_id, &quality) => result,
        };
        let (hash, pick) = match result {
            Ok(Some(source)) => source,
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(%episode_id, %error, "followed show search failed");
                continue;
            }
        };
        let _guard = transfers.follow_edit.lock().await;
        let series = show.series_id.clone();
        if changes.has_changed().unwrap_or(true) || transfers.db.run(move |conn| store::get(conn, &series)).await?.as_ref() != Some(show) {
            return Ok(());
        }
        if !usable(transfers, &hash) || downloaded_episode_ids(transfers.entries().values()).contains(&episode_id) {
            continue;
        }
        if let Err(error) = transfers.add(&hash, pick, Kind::Download, false).await {
            tracing::warn!(%episode_id, %error, "followed show sync failed for episode");
        }
    }
    Ok(())
}

pub async fn sync_all(transfers: &Arc<Transfers>) {
    let changes = transfers.follow_changes.subscribe();
    let shows = match transfers.db.run(|conn| store::list(conn)).await {
        Ok(shows) => shows,
        Err(error) => {
            tracing::warn!(%error, "could not load followed shows");
            return;
        }
    };
    for show in &shows {
        if changes.has_changed().unwrap_or(true) {
            return;
        }
        if let Err(error) = sync_show(transfers, show, &mut changes.clone()).await {
            tracing::warn!(series = %show.series_id, %error, "could not sync followed show");
        }
    }
}

pub async fn run_loop(transfers: Arc<Transfers>, stopping: impl Future<Output = ()>) {
    tokio::pin!(stopping);
    loop {
        tokio::select! {
            _ = &mut stopping => break,
            _ = tokio::time::sleep(SYNC_INTERVAL) => {}
            _ = transfers.followed_wake.notified() => {}
        }
        sync_all(&transfers).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_episodes() -> Vec<(u32, u32, String)> {
        vec![
            (1, 1, "tt0903747:1:1".to_owned()),
            (1, 2, "tt0903747:1:2".to_owned()),
            (1, 3, "tt0903747:1:3".to_owned()),
            (2, 1, "tt0903747:2:1".to_owned()),
            (2, 2, "tt0903747:2:2".to_owned()),
        ]
    }

    #[test]
    fn keeps_each_viewers_next_episodes_without_duplicates() {
        let viewers = [
            HashSet::new(),
            HashSet::from(["tt0903747:1:1".to_owned()]),
            HashSet::from(["tt0903747:1:3".to_owned()]),
        ];
        assert_eq!(
            upcoming_for_viewers(&sample_episodes(), &viewers, 1),
            ["tt0903747:1:1", "tt0903747:1:2", "tt0903747:2:1"]
        );
    }

    #[test]
    fn selects_rolling_upcoming_episodes_across_seasons_and_skips_downloaded() {
        let episodes = sample_episodes();

        let none_watched = HashSet::new();
        assert_eq!(upcoming_episodes(&episodes, &none_watched, 2), vec!["tt0903747:1:1", "tt0903747:1:2"]);

        let watched = HashSet::from(["tt0903747:1:1".to_owned(), "tt0903747:1:3".to_owned()]);
        let upcoming = upcoming_episodes(&episodes, &watched, 2);
        assert_eq!(upcoming, vec!["tt0903747:2:1", "tt0903747:2:2"]);

        let downloaded = HashSet::from(["tt0903747:2:1".to_owned()]);
        assert_eq!(needed_episodes(&upcoming, &downloaded), vec!["tt0903747:2:2"]);

        let all_watched: HashSet<String> = episodes.iter().map(|(_, _, id)| id.clone()).collect();
        assert!(upcoming_episodes(&episodes, &all_watched, 3).is_empty());
    }
}
