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
use crate::transfers::{Choice, Pick, Transfers};

const SYNC_INTERVAL: Duration = Duration::from_secs(15 * 60);

pub fn upcoming_episodes(
    episodes: &[(u32, u32, String)],
    watched_ids: &HashSet<String>,
    ahead_count: u32,
) -> Vec<String> {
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
    upcoming
        .iter()
        .filter(|id| !downloaded_ids.contains(*id))
        .cloned()
        .collect()
}

fn downloaded_episode_ids(transfers: &Transfers) -> HashSet<String> {
    let mut ids = HashSet::new();
    for entry in transfers.entries().values() {
        if entry.record.kind != Kind::Download {
            continue;
        }
        if TitleId::parse(&entry.record.title_id).is_ok_and(|parsed| parsed.is_episode()) {
            ids.insert(entry.record.title_id.clone());
        }
        for file in &entry.files {
            if let Some(title_id) = &file.title_id
                && TitleId::parse(title_id).is_ok_and(|parsed| parsed.is_episode())
            {
                ids.insert(title_id.clone());
            }
        }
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

async fn queue_episode(transfers: &Arc<Transfers>, episode_id: &str, quality: &Quality) -> AppResult<()> {
    let locals = library::local_files(transfers, episode_id);
    if let Some(local) = locals.first() {
        let pick = Pick::files_or(episode_id, Some(vec![local.file_index]), Choice::Main);
        transfers.add(&local.info_hash, pick, Kind::Download, false).await?;
        return Ok(());
    }

    let parsed = TitleId::parse(episode_id)?;
    let hints = transfers.local_hints(&parsed);
    let found = transfers.search.ranked_with_hints(&parsed, quality, &hints).await?;
    let Some(best) = found.candidates.iter().find(|candidate| {
        candidate.result.seeders.is_none_or(|seeders| seeders > 0)
            && !candidate.traits.cam
            && !transfers.search.is_failed(&candidate.result.info_hash)
    }) else {
        return Ok(());
    };
    let pick = Pick::files_or(episode_id, best.result.file_index.map(|index| vec![index]), Choice::Main);
    transfers.add(&best.result.info_hash, pick, Kind::Download, false).await?;
    Ok(())
}

pub async fn sync_show(transfers: &Arc<Transfers>, show: &FollowedShow, watched_ids: &HashSet<String>) {
    let episodes = resolve_series_episodes(transfers, &show.series_id).await;
    if episodes.is_empty() {
        return;
    }
    let upcoming = upcoming_episodes(&episodes, watched_ids, show.ahead_count);
    let existing = downloaded_episode_ids(transfers);
    let needed = needed_episodes(&upcoming, &existing);
    if needed.is_empty() {
        return;
    }
    let quality = match show.quality_profile {
        Some(profile) => Quality::default().with_profile(profile),
        None => Quality::default(),
    };
    for episode_id in needed {
        if let Err(error) = queue_episode(transfers, &episode_id, &quality).await {
            tracing::warn!(%episode_id, %error, "followed show sync failed for episode");
        }
    }
}

pub async fn sync_all(transfers: &Arc<Transfers>) {
    let shows = match transfers.db.run(|conn| store::list(conn)).await {
        Ok(shows) if !shows.is_empty() => shows,
        _ => return,
    };
    let watched_ids = transfers
        .db
        .run(|conn| crate::transfers::watched_ids(conn))
        .await
        .unwrap_or_default();
    for show in &shows {
        sync_show(transfers, show, &watched_ids).await;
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
    fn selects_rolling_upcoming_episodes_across_seasons_and_skips_downloaded() {
        let episodes = sample_episodes();

        let none_watched = HashSet::new();
        assert_eq!(
            upcoming_episodes(&episodes, &none_watched, 2),
            vec!["tt0903747:1:1", "tt0903747:1:2"]
        );

        let watched = HashSet::from(["tt0903747:1:1".to_owned(), "tt0903747:1:3".to_owned()]);
        let upcoming = upcoming_episodes(&episodes, &watched, 2);
        assert_eq!(upcoming, vec!["tt0903747:2:1", "tt0903747:2:2"]);

        let downloaded = HashSet::from(["tt0903747:2:1".to_owned()]);
        assert_eq!(needed_episodes(&upcoming, &downloaded), vec!["tt0903747:2:2"]);

        let all_watched: HashSet<String> = episodes.iter().map(|(_, _, id)| id.clone()).collect();
        assert!(upcoming_episodes(&episodes, &all_watched, 3).is_empty());
    }
}
