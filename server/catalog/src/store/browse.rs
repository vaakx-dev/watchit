use std::collections::HashMap;
use std::sync::Mutex;

use rusqlite::Connection;
use rusqlite::types::Value;
use watchit_artwork::Artwork;
use watchit_core::AppResult;

use crate::genres::{GenreOption, is_minor};
use crate::model::{CatalogKind, CatalogPage, CatalogSort};
use crate::store::entry::{ENTRY_COLUMNS, PAGE_SIZE, freshness, images, offset, page_rows};
use crate::store::schema::TOP_RATED_ORDER;

#[derive(Clone, Debug)]
pub struct BrowseQuery {
    pub page: u32,
    pub query: String,
    pub kind: CatalogKind,
    pub genre: String,
    pub sort: CatalogSort,
}

const MAX_SEARCH_FACETS: usize = 64;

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
        CatalogKind::Movie => "titles.kind = 'movie'",
        CatalogKind::Series => "titles.kind = 'series'",
        CatalogKind::Anime => "titles.kind <> 'episode' AND titles.anime = 1",
    }
}

pub(crate) fn trending_column(kind: CatalogKind) -> &'static str {
    if kind == CatalogKind::Anime { "anime_rank" } else { "trending_rank" }
}

const RELEVANCE_ORDER: &str = "CASE WHEN titles.search = ? THEN 0 WHEN titles.search LIKE ? ESCAPE '\\' THEN 1
    WHEN titles.search LIKE ? ESCAPE '\\' THEN 2 ELSE 3 END, popularity DESC NULLS LAST, imdb_rating DESC NULLS LAST, year DESC, title COLLATE NOCASE, id";

fn trending_order(kind: CatalogKind) -> String {
    let column = trending_column(kind);
    format!("{column} IS NULL, {column}, year DESC, title COLLATE NOCASE, id")
}

fn order(query: &BrowseQuery, parameters: &mut Vec<Value>) -> String {
    match query.sort {
        CatalogSort::Relevance if query.query.is_empty() => trending_order(query.kind),
        CatalogSort::Relevance => {
            let text = query.query.to_lowercase();
            parameters.push(Value::Text(text.clone()));
            parameters.push(Value::Text(format!("{}%", escape(&text))));
            parameters.push(Value::Text(format!("% {}%", escape(&text))));
            RELEVANCE_ORDER.into()
        }
        CatalogSort::Title => "title COLLATE NOCASE, id".into(),
        CatalogSort::TopRated => TOP_RATED_ORDER.into(),
        CatalogSort::Trending => trending_order(query.kind),
        CatalogSort::Newest => "year DESC, title COLLATE NOCASE, id".into(),
    }
}

fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for char in text.chars() {
        if matches!(char, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(char);
    }
    escaped
}

fn search_pattern(query: &str) -> String {
    format!("%{}%", escape(&query.to_lowercase()))
}

fn genre_options(conn: &Connection, facets: &Facets, query: &BrowseQuery, conditions: &[&str], parameters: &[Value]) -> AppResult<Vec<GenreOption>> {
    let facet = (query.kind, query.query.clone());
    if let Some(options) = facets.cache.lock().unwrap().get(&facet) {
        return Ok(options.clone());
    }
    let sql = format!(
        "SELECT title_genres.genre_id, MIN(title_genres.label) FROM title_genres JOIN titles ON titles.id = title_genres.title_id
         WHERE {} GROUP BY title_genres.genre_id",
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
) -> AppResult<CatalogPage> {
    let mut conditions = vec![kind_condition(query.kind)];
    let mut parameters = Vec::new();
    if !query.query.is_empty() {
        conditions.push("titles.search LIKE ? ESCAPE '\\'");
        parameters.push(Value::Text(search_pattern(&query.query)));
    }
    let genres = genre_options(conn, facets, query, &conditions, &parameters)?;
    if !query.genre.is_empty() {
        conditions.push("titles.id IN (SELECT title_id FROM title_genres WHERE genre_id = ?)");
        parameters.push(Value::Text(query.genre.clone()));
    }
    if !excluded.is_empty() {
        conditions.push(excluded_condition(excluded, &mut parameters));
    }
    let filters = conditions.join(" AND ");
    let total = conn
        .prepare_cached(&format!("SELECT COUNT(*) FROM titles WHERE {filters}"))?
        .query_row(rusqlite::params_from_iter(&parameters), |row| row.get(0))?;
    let order = order(query, &mut parameters);
    parameters.push(Value::Integer(PAGE_SIZE as i64 + 1));
    parameters.push(Value::Integer(offset(query.page)));
    let sql = format!("SELECT {ENTRY_COLUMNS} FROM titles WHERE {filters} ORDER BY {order} LIMIT ? OFFSET ?");
    let (rows, has_next) = page_rows(&mut *conn.prepare_cached(&sql)?, rusqlite::params_from_iter(parameters))?;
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
