use std::collections::HashSet;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use rusqlite::Connection;
use watchit_core::{AppError, AppResult, Region, Viewer, effective_region, json_cached};

use crate::clock::iso;
use crate::model::{EpisodesResponse, Freshness, MediaKind, NavigationResponse, TitleResult};
use crate::regional;
use crate::routes::params::{Params, title_id};
use crate::service::Catalog;
use crate::store::episodes;
use crate::store::record::{Record, is_fresh, load};
use crate::store::titles::{stored, view};

fn not_imported() -> AppError {
    AppError::not_found("This title has not been imported into the local catalog.")
}

impl Catalog {
    fn imported(&self, conn: &Connection, id: &str) -> AppResult<Record> {
        match load(conn, id)? {
            Some(record) => Ok(record),
            None => {
                self.inner.sync.title(conn, id)?;
                Err(not_imported())
            }
        }
    }

    fn title_result(&self, conn: &Connection, viewer: Viewer, region: Option<Region>, id: &str) -> AppResult<TitleResult> {
        let inner = &self.inner;
        let Some(stored) = stored(conn, id)? else {
            inner.sync.title(conn, id)?;
            return Err(not_imported());
        };
        let keys: Vec<_> = stored.poster.iter().cloned().collect();
        let images = inner.artwork.lookup(conn, &keys)?;
        let mut title = view(&stored, &images);
        let regional_target = match title.entry.kind {
            MediaKind::Episode => title.series.as_ref().map(|series| series.id.clone()),
            MediaKind::Movie | MediaKind::Series => Some(title.entry.id.clone()),
        };
        if let Some(target_id) = regional_target.as_deref()
            && let Some(localized) = regional::lookup_one(conn, target_id, region)?
        {
            match title.entry.kind {
                MediaKind::Episode => {
                    if let Some(series) = &mut title.series {
                        series.title = localized;
                    }
                }
                MediaKind::Movie | MediaKind::Series => {
                    title.entry.title = localized;
                }
            }
        }
        let regional_pending = match regional_target {
            Some(target_id) => inner.regional.ensure(conn, &[target_id], true)?,
            None => false,
        };
        title.provider_ids = inner.providers.ids(id)?;
        let fresh = is_fresh(stored.verified_at, inner.metadata.ms());
        let freshness = Freshness {
            updated_at: if stored.updated_at > 0 { iso(stored.updated_at) } else { String::new() },
            stale: !fresh,
        };
        let mut imports = inner.sync.title_known(conn, id, title.entry.kind, fresh)?;
        if regional_pending {
            imports.pending = true;
        }
        let series_id = match title.entry.kind {
            MediaKind::Series => Some(title.entry.id.as_str()),
            MediaKind::Episode => title.series.as_ref().map(|series| series.id.as_str()),
            MediaKind::Movie => None,
        };
        let extras = match self.personal() {
            Some(personal) => personal.title(conn, viewer.profile, &title)?,
            None => self.default_extras(conn, series_id)?,
        };
        Ok(TitleResult {
            title,
            freshness,
            playback_source: extras.playback_source,
            progress: extras.progress,
            resume: extras.resume,
            imports,
            artwork_status: images.status,
        })
    }
}

pub(crate) async fn title(
    State(catalog): State<Catalog>,
    viewer: Viewer,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Response> {
    let id = title_id(&id)?;
    let region = effective_region(viewer, &headers);
    let result = catalog
        .inner
        .db
        .run({
            let catalog = catalog.clone();
            move |conn| catalog.title_result(conn, viewer, region, &id)
        })
        .await?;
    json_cached(&headers, &result)
}

pub(crate) async fn episode_list(
    State(catalog): State<Catalog>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> AppResult<Response> {
    let id = title_id(&id)?;
    let page = Params(params).page()?;
    let response = catalog
        .inner
        .db
        .run({
            let catalog = catalog.clone();
            move |conn| {
                let inner = &catalog.inner;
                if catalog.imported(conn, &id)?.kind != MediaKind::Series {
                    return Err(AppError::bad_request("Episodes are only available for a series."));
                }
                let page = episodes::page(conn, &inner.artwork, &id, page, inner.metadata.ms())?;
                Ok(EpisodesResponse {
                    page,
                    imports: inner.sync.episodes(conn, &id)?,
                })
            }
        })
        .await?;
    json_cached(&headers, &response)
}

pub(crate) async fn navigation(
    State(catalog): State<Catalog>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<Vec<(String, String)>>,
) -> AppResult<Response> {
    let id = title_id(&id)?;
    let params = Params(params);
    let (season, page) = (params.season()?, params.optional_page()?);
    let response = catalog
        .inner
        .db
        .run({
            let catalog = catalog.clone();
            move |conn| {
                let inner = &catalog.inner;
                if catalog.imported(conn, &id)?.kind != MediaKind::Episode {
                    return Err(AppError::bad_request("Episode navigation is only available for an episode."));
                }
                let navigation = episodes::navigation(conn, &inner.artwork, &id, season, page, inner.metadata.ms())?
                    .ok_or_else(|| AppError::not_found("This episode has no local navigation."))?;
                Ok(NavigationResponse {
                    navigation,
                    imports: inner.sync.title(conn, &id)?,
                })
            }
        })
        .await?;
    json_cached(&headers, &response)
}

pub(crate) async fn related(
    State(catalog): State<Catalog>,
    viewer: Viewer,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> AppResult<Response> {
    let id = title_id(&id)?;
    let region = effective_region(viewer, &headers);
    let response = catalog
        .inner
        .db
        .run({
            let catalog = catalog.clone();
            move |conn| {
                let title = catalog.imported(conn, &id)?;
                let settled: HashSet<String> = match catalog.personal() {
                    Some(personal) => personal.settled(conn, viewer.profile)?.into_iter().collect(),
                    None => HashSet::new(),
                };
                catalog.related(conn, &title, &settled, region)
            }
        })
        .await?;
    json_cached(&headers, &response)
}
