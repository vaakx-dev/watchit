use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use watchit_catalog::MediaKind;
use watchit_core::{AppResult, Viewer, effective_region, json_cached};

use super::items::build_items;
use super::query::{LibrarySort, Shelf, continue_page, counts, shelf_page};
use super::types::{ContinuePage, LibraryPage};
use crate::Library;
use crate::query::{Params, offset};

pub async fn page(State(library): State<Library>, viewer: Viewer, headers: HeaderMap, params: Params) -> AppResult<Response> {
    let shelf = params.choice("status", "watching", Shelf::parse, "Invalid library status.")?;
    let sort = params.choice("sort", "recent", LibrarySort::parse, "Invalid library sort.")?;
    let kind = params.kind()?;
    let number = params.page()?;
    let region = effective_region(viewer, &headers);
    let catalog = library.catalog.clone();
    let page = library
        .db
        .run(move |conn| {
            let counts = counts(conn, viewer.profile, kind)?;
            let total = shelf.total(&counts);
            let (rows, has_next) = if offset(number) >= total {
                (Vec::new(), false)
            } else {
                shelf_page(conn, viewer.profile, shelf, kind, sort, number)?
            };
            let (items, artwork_status) = build_items(conn, &catalog, viewer.profile, &rows, region)?;
            Ok(LibraryPage {
                items,
                page: number,
                has_next,
                total,
                counts,
                artwork_status,
            })
        })
        .await?;
    json_cached(&headers, &page)
}

pub async fn continuing(State(library): State<Library>, viewer: Viewer, headers: HeaderMap, params: Params) -> AppResult<Response> {
    let kind = params.kind()?;
    let number = params.page()?;
    let region = effective_region(viewer, &headers);
    let catalog = library.catalog.clone();
    let page = library
        .db
        .run(move |conn| {
            let (rows, has_next) = continue_page(conn, viewer.profile, kind, number)?;
            let (items, artwork_status) = build_items(conn, &catalog, viewer.profile, &rows, region)?;
            for item in items.iter().filter(|item| item.title.kind == MediaKind::Series && item.seasons.is_some()) {
                catalog.episodes_pending(conn, &item.title.id)?;
            }
            Ok(ContinuePage {
                items,
                page: number,
                has_next,
                artwork_status,
            })
        })
        .await?;
    json_cached(&headers, &page)
}
