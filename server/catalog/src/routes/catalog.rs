use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use rusqlite::Connection;
use serde_json::{Map, Value};
use watchit_artwork::{Artwork, ImageSettings, ImageSettingsPatch};
use watchit_core::{AppError, AppResult, JsonBody, Viewer, effective_region, json_cached};

use crate::model::{CacheSettings, CacheStatus, CatalogResponse, ImportStatus, TrendingResponse};
use crate::routes::params::Params;
use crate::service::Catalog;
use crate::settings::MetadataHours;
use crate::store::browse::{BrowseQuery, browse};
use crate::store::trending;

impl Catalog {
    pub(crate) fn hidden(&self, conn: &Connection, viewer: Viewer, statuses: &[String]) -> AppResult<Vec<String>> {
        if statuses.is_empty() {
            return Ok(Vec::new());
        }
        match self.personal() {
            Some(personal) => personal.hidden(conn, viewer.profile, statuses),
            None => Ok(Vec::new()),
        }
    }

    fn cache_status(&self, conn: &Connection) -> AppResult<CacheStatus> {
        let images = Artwork::usage(conn)?;
        let metadata_count = conn.query_row("SELECT COUNT(*) FROM titles WHERE updated_at > 0", [], |row| row.get(0))?;
        let ImageSettings {
            images_days,
            max_stale_days,
            image_limit_mb,
        } = self.inner.artwork.settings();
        Ok(CacheStatus {
            settings: CacheSettings {
                metadata_hours: self.inner.metadata.hours(),
                images_days,
                max_stale_days,
                image_limit_mb,
            },
            image_bytes: images.image_bytes,
            image_count: images.image_count,
            metadata_count,
        })
    }
}

pub(crate) async fn list(
    State(catalog): State<Catalog>,
    viewer: Viewer,
    headers: HeaderMap,
    Query(params): Query<Vec<(String, String)>>,
) -> AppResult<Response> {
    let params = Params(params);
    let query = BrowseQuery {
        page: params.page()?,
        query: params.query()?,
        kind: params.kind()?,
        genre: params.genre()?,
        sort: params.sort()?,
    };
    let hide = params.hide()?;
    let region = effective_region(viewer, &headers);
    let response = catalog
        .inner
        .db
        .run({
            let catalog = catalog.clone();
            move |conn| {
                let inner = &catalog.inner;
                let excluded = catalog.hidden(conn, viewer, &hide)?;
                let page = browse(conn, &inner.artwork, &inner.facets, &query, &excluded, inner.metadata.ms(), region)?;
                for item in page.items.iter().filter(|item| item.artwork.is_empty()) {
                    inner.sync.title(conn, &item.id)?;
                }
                let page_ids: Vec<String> = page.items.iter().map(|item| item.id.clone()).collect();
                let regional_pending = inner.regional.ensure(conn, &page_ids, !query.query.is_empty())?
                    || (!query.query.is_empty() && page.items.is_empty() && inner.regional.has_pending());
                let mut imports = inner.sync.catalog(conn, &query, page.items.is_empty())?;
                if regional_pending {
                    imports.pending = true;
                }
                Ok(CatalogResponse { page, imports })
            }
        })
        .await?;
    json_cached(&headers, &response)
}

pub(crate) async fn trending_list(
    State(catalog): State<Catalog>,
    viewer: Viewer,
    headers: HeaderMap,
    Query(params): Query<Vec<(String, String)>>,
) -> AppResult<Response> {
    let params = Params(params);
    let (kind, page, hide, hero) = (params.kind()?, params.page()?, params.hide()?, params.hero()?);
    let region = effective_region(viewer, &headers);
    let response = catalog
        .inner
        .db
        .run({
            let catalog = catalog.clone();
            move |conn| {
                let excluded = catalog.hidden(conn, viewer, &hide)?;
                let page = trending::page(conn, &catalog.inner.artwork, kind, page, &excluded, hero, region)?;
                let page_ids: Vec<String> = page.items.iter().map(|item| item.entry.id.clone()).collect();
                let regional_pending = catalog.inner.regional.ensure(conn, &page_ids, false)?;
                let mut imports = catalog.inner.sync.trending(kind);
                if regional_pending {
                    imports.pending = true;
                }
                Ok(TrendingResponse { page, imports })
            }
        })
        .await?;
    json_cached(&headers, &response)
}

pub(crate) async fn imports(State(catalog): State<Catalog>) -> Json<ImportStatus> {
    Json(catalog.inner.sync.status())
}

pub(crate) async fn clear_cache(State(catalog): State<Catalog>) -> AppResult<Json<Value>> {
    let freed_bytes = catalog.inner.artwork.clear_cache().await?;
    catalog.inner.db.run(crate::store::record::clear_details).await?;
    catalog.inner.facets.clear();
    Ok(Json(serde_json::json!({ "ok": true, "freed_bytes": freed_bytes })))
}

pub(crate) async fn cache(State(catalog): State<Catalog>) -> AppResult<Json<CacheStatus>> {
    let status = catalog.inner.db.run({
        let catalog = catalog.clone();
        move |conn| catalog.cache_status(conn)
    });
    Ok(Json(status.await?))
}

pub(crate) async fn update_cache(State(catalog): State<Catalog>, JsonBody(body): JsonBody<Map<String, Value>>) -> AppResult<Json<CacheStatus>> {
    let mut metadata_hours = None;
    let mut images = ImageSettingsPatch::default();
    for (key, value) in &body {
        let known = key == "metadata_hours" || ImageSettings::KEYS.contains(&key.as_str());
        if !known {
            return Err(AppError::bad_request(format!("Unknown cache setting: {key}.")));
        }
        let Some(number) = value.as_f64().filter(|number| number.is_finite()) else {
            return Err(AppError::bad_request(format!("{key} must be a finite number.")));
        };
        if key == "metadata_hours" {
            MetadataHours::validate(number)?;
            metadata_hours = Some(number);
        } else {
            images.set(key, number);
        }
    }
    images.validate()?;
    let status = catalog.inner.db.run({
        let catalog = catalog.clone();
        move |conn| {
            let transaction = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            catalog.inner.artwork.update_settings(&transaction, &images)?;
            if let Some(hours) = metadata_hours {
                catalog.inner.metadata.set(&transaction, hours)?;
            }
            transaction.commit()?;
            catalog.cache_status(conn)
        }
    });
    Ok(Json(status.await?))
}
