use std::collections::HashMap;
use std::sync::Mutex;

use rusqlite::Connection;
use rusqlite::types::Value;
use watchit_artwork::Artwork;
use watchit_core::{AppResult, Region};

use crate::genres::{GenreOption, canonical_filter_ids, is_minor};
use crate::model::{CatalogKind, CatalogPage, CatalogSort};
use crate::regional;
use crate::store::entry::{ENTRY_COLUMNS, PAGE_SIZE, freshness, images, offset, page_rows};
use crate::store::schema::TOP_RATED_ORDER;
use crate::store::search::{self, TextFilter};

#[derive(Clone, Debug)]
pub struct BrowseQuery {
    pub page: u32,
    pub query: String,
    pub kind: CatalogKind,
    pub genre: String,
    pub sort: CatalogSort,
}

const MAX_SEARCH_FACETS: usize = 64;
const GENRE_INDEX_SCAN_FACTOR: i64 = 4;
const GENRE_IN_CONDITION: &str = "titles.id IN (SELECT title_id FROM title_genres WHERE genre_id = ?)";
const GENRE_EXISTS_CONDITION: &str = "EXISTS (SELECT 1 FROM title_genres WHERE title_genres.title_id = titles.id AND title_genres.genre_id = ?)";
const GENRE_MANY_IN_CONDITION: &str = "titles.id IN (SELECT title_id FROM title_genres WHERE genre_id IN (SELECT value FROM json_each(?)))";
const GENRE_MANY_EXISTS_CONDITION: &str =
    "EXISTS (SELECT 1 FROM title_genres WHERE title_genres.title_id = titles.id AND title_genres.genre_id IN (SELECT value FROM json_each(?)))";

pub(crate) fn excluded_condition(excluded: &[String], parameters: &mut Vec<Value>) -> &'static str {
    parameters.push(Value::Text(serde_json::to_string(excluded).unwrap_or_default()));
    "titles.id NOT IN (SELECT value FROM json_each(?))"
}

#[derive(Default)]
pub(crate) struct Facets {
    cache: Mutex<HashMap<(CatalogKind, String), Vec<GenreOption>>>,
}

impl Facets {
    pub fn clear(&self) {
        self.cache.lock().unwrap().clear();
    }

    fn insert(&self, key: (CatalogKind, String), options: Vec<GenreOption>) {
        let mut cache = self.cache.lock().unwrap();
        if !key.1.is_empty() && cache.keys().filter(|(_, q)| !q.is_empty()).count() >= MAX_SEARCH_FACETS {
            cache.retain(|(_, q), _| q.is_empty());
        }
        cache.insert(key, options);
    }
}

pub(crate) fn kind_condition(kind: CatalogKind) -> &'static str {
    match kind {
        CatalogKind::All => "titles.kind <> 'episode'",
        CatalogKind::Movie => "titles.kind <> 'episode' AND titles.kind = 'movie'",
        CatalogKind::Series => "titles.kind <> 'episode' AND titles.kind = 'series'",
        CatalogKind::Anime => "titles.kind <> 'episode' AND titles.anime = 1",
    }
}

pub(crate) fn trending_column(kind: CatalogKind) -> &'static str {
    if kind == CatalogKind::Anime { "anime_rank" } else { "trending_rank" }
}

const RELEVANCE_ORDER: &str = "CASE WHEN (char(10) || titles.search || char(10)) LIKE ? ESCAPE '\\' THEN 0
    WHEN (char(10) || titles.search) LIKE ? ESCAPE '\\' THEN 1
    WHEN titles.search LIKE ? ESCAPE '\\' THEN 2 ELSE 3 END, popularity DESC NULLS LAST, imdb_rating DESC NULLS LAST, year DESC, title COLLATE NOCASE, id";

fn trending_order(kind: CatalogKind) -> String {
    let column = trending_column(kind);
    format!("{column} IS NULL, {column}, year DESC, title COLLATE NOCASE, id")
}

fn order(query: &BrowseQuery, parameters: &mut Vec<Value>) -> String {
    match query.sort {
        CatalogSort::Relevance if query.query.is_empty() => trending_order(query.kind),
        CatalogSort::Relevance => {
            let text = search::normalize_search(&query.query);
            let escaped = search::escape_like(&text);
            parameters.push(Value::Text(format!("%\n{escaped}\n%")));
            parameters.push(Value::Text(format!("%\n{escaped}%")));
            parameters.push(Value::Text(format!("% {escaped}%")));
            RELEVANCE_ORDER.into()
        }
        CatalogSort::Title => "title COLLATE NOCASE, id".into(),
        CatalogSort::TopRated => TOP_RATED_ORDER.into(),
        CatalogSort::Trending => trending_order(query.kind),
        CatalogSort::Newest => "year DESC, title COLLATE NOCASE, id".into(),
    }
}

fn from_clause(filter: &TextFilter) -> &'static str {
    match filter {
        TextFilter::Fts { .. } => "titles_fts JOIN titles ON titles.rowid = titles_fts.rowid",
        TextFilter::Like(_) | TextFilter::None => "titles",
    }
}

fn facets_from_clause(filter: &TextFilter) -> &'static str {
    match filter {
        TextFilter::Fts { .. } => {
            "titles_fts CROSS JOIN titles ON titles.rowid = titles_fts.rowid CROSS JOIN title_genres ON title_genres.title_id = titles.id"
        }
        TextFilter::Like(_) => "titles CROSS JOIN title_genres ON title_genres.title_id = titles.id",
        TextFilter::None => "title_genres JOIN titles ON titles.id = title_genres.title_id",
    }
}

fn push_text_filter(filter: &TextFilter, conditions: &mut Vec<&'static str>, parameters: &mut Vec<Value>) {
    match filter {
        TextFilter::None => {}
        TextFilter::Like(pattern) => {
            conditions.push("titles.search LIKE ? ESCAPE '\\'");
            parameters.push(Value::Text(pattern.clone()));
        }
        TextFilter::Fts { match_query, like_pattern } => {
            conditions.push("titles_fts MATCH ?");
            parameters.push(Value::Text(match_query.clone()));
            conditions.push("titles.search LIKE ? ESCAPE '\\'");
            parameters.push(Value::Text(like_pattern.clone()));
        }
    }
}

fn genre_options(
    conn: &Connection,
    facets: &Facets,
    query: &BrowseQuery,
    filter: &TextFilter,
    conditions: &[&str],
    parameters: &[Value],
) -> AppResult<Vec<GenreOption>> {
    let facet = (query.kind, query.query.to_lowercase());
    if let Some(options) = facets.cache.lock().unwrap().get(&facet) {
        return Ok(options.clone());
    }
    let from = facets_from_clause(filter);
    let sql = format!(
        "SELECT title_genres.genre_id, MIN(title_genres.label) FROM {from} WHERE {} GROUP BY title_genres.genre_id",
        conditions.join(" AND ")
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let rows = statement.query_map(rusqlite::params_from_iter(parameters), |row| {
        let id: String = row.get(0)?;
        Ok(GenreOption {
            minor: is_minor(&id),
            id,
            label: row.get(1)?,
        })
    })?;
    let mut options: Vec<GenreOption> = rows.collect::<rusqlite::Result<_>>()?;
    options.sort_by_cached_key(|option| option.label.to_lowercase());
    facets.insert(facet, options.clone());
    Ok(options)
}

pub(crate) fn browse(
    conn: &Connection,
    artwork: &Artwork,
    facets: &Facets,
    query: &BrowseQuery,
    excluded: &[String],
    metadata_ms: i64,
    region: Option<Region>,
) -> AppResult<CatalogPage> {
    let filter = search::text_filter(&query.query);
    let from = from_clause(&filter);
    let mut conditions = vec![kind_condition(query.kind)];
    let mut parameters = Vec::new();
    push_text_filter(&filter, &mut conditions, &mut parameters);
    let genres = genre_options(conn, facets, query, &filter, &conditions, &parameters)?;
    let genre_condition = if !query.genre.is_empty() {
        let index = conditions.len();
        let genre_ids = canonical_filter_ids(&query.genre);
        let many = genre_ids.len() > 1;
        if many {
            conditions.push(GENRE_MANY_IN_CONDITION);
            parameters.push(Value::Text(serde_json::to_string(&genre_ids).unwrap_or_default()));
        } else {
            conditions.push(GENRE_IN_CONDITION);
            parameters.push(Value::Text(genre_ids[0].to_owned()));
        }
        Some((index, many))
    } else {
        None
    };
    if !excluded.is_empty() {
        conditions.push(excluded_condition(excluded, &mut parameters));
    }
    let count_filters = conditions.join(" AND ");
    let total: u32 = conn
        .prepare_cached(&format!("SELECT COUNT(*) FROM {from} WHERE {count_filters}"))?
        .query_row(rusqlite::params_from_iter(&parameters), |row| row.get(0))?;
    let page_offset = offset(query.page);
    if total == 0 || page_offset >= i64::from(total) {
        let images = images(conn, artwork, [])?;
        return Ok(CatalogPage {
            items: Vec::new(),
            page: query.page,
            has_next: false,
            total,
            genres,
            freshness: freshness(&[], metadata_ms),
            artwork_status: images.status,
        });
    }
    if let Some((index, many)) = genre_condition
        && matches!(filter, TextFilter::None)
        && i64::from(total) > (page_offset + PAGE_SIZE as i64) * GENRE_INDEX_SCAN_FACTOR
    {
        conditions[index] = if many { GENRE_MANY_EXISTS_CONDITION } else { GENRE_EXISTS_CONDITION };
    }
    let page_filters = conditions.join(" AND ");
    let order = order(query, &mut parameters);
    parameters.push(Value::Integer(PAGE_SIZE as i64 + 1));
    parameters.push(Value::Integer(page_offset));
    let sql = format!("SELECT {ENTRY_COLUMNS} FROM {from} WHERE {page_filters} ORDER BY {order} LIMIT ? OFFSET ?");
    let (mut rows, has_next) = page_rows(&mut *conn.prepare_cached(&sql)?, rusqlite::params_from_iter(parameters))?;
    regional::apply_rows(conn, &mut rows, region)?;
    let images = images(conn, artwork, &rows)?;
    Ok(CatalogPage {
        items: rows.iter().map(|row| row.entry(&images)).collect(),
        page: query.page,
        has_next,
        total,
        genres,
        freshness: freshness(&rows, metadata_ms),
        artwork_status: images.status,
    })
}
