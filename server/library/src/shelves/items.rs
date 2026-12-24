use std::collections::HashMap;

use rusqlite::Connection;
use watchit_artwork::ArtworkStatus;
use watchit_catalog::{Catalog, MediaKind};
use watchit_core::{AppResult, Region};

use super::types::LibraryItem;
use crate::progress::series_progress_batch;
use crate::titles::LibraryRow;

struct Length {
    minutes: Option<u32>,
    seasons: Option<i64>,
    season_episodes: Option<i64>,
}

pub fn build_items(
    conn: &Connection,
    catalog: &Catalog,
    profile: i64,
    rows: &[LibraryRow],
    region: Option<Region>,
) -> AppResult<(Vec<LibraryItem>, ArtworkStatus)> {
    let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
    let (entries, artwork_status) = catalog.entries(conn, &ids, region)?;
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
    let mut progress_by_series = series_progress_batch(conn, catalog, profile, &series_ids)?;
    let season_pairs: Vec<(String, i64)> = series_ids
        .iter()
        .filter_map(|series_id| {
            let season = progress_by_series
                .get(series_id)
                .and_then(|progress| progress.next.as_ref())
                .and_then(|next| next.season)?;
            Some((series_id.clone(), season))
        })
        .collect();
    let season_episode_counts = catalog.season_episode_counts(conn, &season_pairs)?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(title) = by_id.remove(&row.id) else { continue };
        let progress = (row.kind == MediaKind::Series)
            .then(|| progress_by_series.remove(&row.id))
            .flatten();
        let Length {
            minutes,
            seasons,
            season_episodes,
        } = if row.kind == MediaKind::Series {
            let seasons = seasons_by_series.get(&row.id).copied().unwrap_or(0);
            if seasons == 0 {
                catalog.episodes_pending(conn, &row.id)?;
            }
            let season_episodes = progress
                .as_ref()
                .and_then(|progress| progress.next.as_ref())
                .and_then(|next| next.season)
                .map(|season| season_episode_counts.get(&(row.id.clone(), season)).copied().unwrap_or(0));
            Length {
                minutes: None,
                seasons: (seasons > 0).then_some(seasons),
                season_episodes,
            }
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
