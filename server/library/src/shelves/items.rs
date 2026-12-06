use std::collections::HashMap;

use rusqlite::Connection;
use watchit_artwork::ArtworkStatus;
use watchit_catalog::{Catalog, MediaKind, SeriesProgress};
use watchit_core::AppResult;

use super::types::LibraryItem;
use crate::progress::series_progress;
use crate::titles::LibraryRow;

struct Length {
    minutes: Option<u32>,
    seasons: Option<i64>,
    season_episodes: Option<i64>,
}

fn series_length(
    conn: &Connection,
    catalog: &Catalog,
    series_id: &str,
    seasons: i64,
    progress: Option<&SeriesProgress>,
) -> AppResult<Length> {
    if seasons == 0 {
        catalog.episodes_pending(conn, series_id)?;
    }
    let season_episodes = match progress.and_then(|progress| progress.next.as_ref()).and_then(|next| next.season) {
        Some(season) => Some(catalog.season_episode_count(conn, series_id, season)?),
        None => None,
    };
    Ok(Length {
        minutes: None,
        seasons: (seasons > 0).then_some(seasons),
        season_episodes,
    })
}

pub fn build_items(conn: &Connection, catalog: &Catalog, profile: i64, rows: &[LibraryRow]) -> AppResult<(Vec<LibraryItem>, ArtworkStatus)> {
    let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
    let (entries, artwork_status) = catalog.entries(conn, &ids)?;
    let mut by_id: HashMap<String, _> = entries.into_iter().map(|entry| (entry.id.clone(), entry)).collect();
    let non_series_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.kind != MediaKind::Series)
        .map(|row| row.id.clone())
        .collect();
    let series_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.kind == MediaKind::Series)
        .map(|row| row.id.clone())
        .collect();
    let runtimes = catalog.runtime_minutes_batch(conn, &non_series_ids)?;
    let seasons_by_series = catalog.season_counts(conn, &series_ids)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(title) = by_id.remove(&row.id) else { continue };
        let progress = (row.kind == MediaKind::Series)
            .then(|| series_progress(conn, catalog, profile, &row.id))
            .transpose()?;
        let Length {
            minutes,
            seasons,
            season_episodes,
        } = if row.kind == MediaKind::Series {
            let seasons = seasons_by_series.get(&row.id).copied().unwrap_or(0);
            series_length(conn, catalog, &row.id, seasons, progress.as_ref())?
        } else {
            Length {
                minutes: runtimes.get(&row.id).copied(),
                seasons: None,
                season_episodes: None,
            }
        };
        items.push(LibraryItem {
            title,
            entry: row.entry(),
            opened_at: row.opened_at.clone(),
            progress,
            resume: row.resume,
            status_changed_at: row.status_changed_at.clone(),
            minutes,
            seasons,
            season_episodes,
        });
    }
    Ok((items, artwork_status))
}
