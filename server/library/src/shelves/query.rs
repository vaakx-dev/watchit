use rusqlite::{Connection, params};
use watchit_catalog::CatalogKind;
use watchit_core::AppResult;

use super::types::ShelfCounts;
use crate::query::{PAGE_SIZE, kind_condition, offset};
use crate::status::Status;
use crate::titles::LibraryRow;

#[derive(Clone, Copy, Debug)]
pub enum Shelf {
    Status(Status),
    Favorite,
    Recommended,
    Saved,
    Recent,
}

impl Shelf {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "favorite" => Some(Self::Favorite),
            "recommended" => Some(Self::Recommended),
            "saved" => Some(Self::Saved),
            "recent" => Some(Self::Recent),
            other => Status::parse(other).map(Self::Status),
        }
    }

    fn entry_condition(self) -> Option<String> {
        match self {
            Self::Status(status) => Some(format!("e.status = '{}'", status.as_str())),
            Self::Favorite => Some("e.favorite = 1".into()),
            Self::Recommended => Some("e.recommended = 1".into()),
            Self::Saved => Some("e.saved = 1".into()),
            Self::Recent => None,
        }
    }

    pub fn total(self, counts: &ShelfCounts) -> i64 {
        match self {
            Self::Status(Status::Want) => counts.want,
            Self::Status(Status::Watching) => counts.watching,
            Self::Status(Status::Paused) => counts.paused,
            Self::Status(Status::Watched) => counts.watched,
            Self::Status(Status::Dropped) => counts.dropped,
            Self::Favorite => counts.favorite,
            Self::Recommended => counts.recommended,
            Self::Saved => counts.saved,
            Self::Recent => counts.recent,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum LibrarySort {
    Recent,
    Added,
    Title,
    Newest,
    Rating,
}

impl LibrarySort {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "recent" => Some(Self::Recent),
            "added" => Some(Self::Added),
            "title" => Some(Self::Title),
            "newest" => Some(Self::Newest),
            "rating" => Some(Self::Rating),
            _ => None,
        }
    }

    fn needs_opened(self) -> bool {
        matches!(self, Self::Recent | Self::Rating)
    }

    fn needs_status_time(self) -> bool {
        matches!(self, Self::Added)
    }

    fn page_order(self) -> &'static str {
        match self {
            Self::Recent => "effective_opened_at DESC, titles.title COLLATE NOCASE, titles.id",
            Self::Added => "st.changed_at IS NULL, st.changed_at DESC, titles.title COLLATE NOCASE, titles.id",
            Self::Title => "titles.title COLLATE NOCASE, titles.id",
            Self::Newest => "titles.year DESC, titles.title COLLATE NOCASE, titles.id",
            Self::Rating => "e.rating DESC, e.position IS NULL, e.position, effective_opened_at DESC, titles.title COLLATE NOCASE, titles.id",
        }
    }

    fn final_order(self) -> &'static str {
        match self {
            Self::Recent => "page.effective_opened_at DESC, page.title COLLATE NOCASE, page.id",
            Self::Added => "page.status_changed_at IS NULL, page.status_changed_at DESC, page.title COLLATE NOCASE, page.id",
            Self::Title => "page.title COLLATE NOCASE, page.id",
            Self::Newest => "page.year DESC, page.title COLLATE NOCASE, page.id",
            Self::Rating => "page.rating DESC, page.position IS NULL, page.position, page.effective_opened_at DESC, page.title COLLATE NOCASE, page.id",
        }
    }
}

fn effective_opened(kind_expr: &str, id_expr: &str, opened_expr: &str) -> String {
    format!(
        "CASE
           WHEN {kind_expr} = 'series' THEN
             NULLIF(
               MAX(
                 COALESCE({opened_expr}, ''),
                 COALESCE(
                   (SELECT MAX(ep.opened_at) FROM library_entries ep
                    WHERE ep.profile_id = ?1 AND ep.series_id = {id_expr} AND ep.opened_at IS NOT NULL),
                   ''
                 )
               ),
               ''
             )
           ELSE {opened_expr}
         END"
    )
}

fn run_page(conn: &Connection, sql: &str, profile: i64, number: u32) -> AppResult<(Vec<LibraryRow>, bool)> {
    let mut rows: Vec<LibraryRow> = conn
        .prepare_cached(sql)?
        .query_map(params![profile, PAGE_SIZE as i64 + 1, offset(number)], LibraryRow::read)?
        .collect::<rusqlite::Result<_>>()?;
    let has_next = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    Ok((rows, has_next))
}

fn status_time_clauses(sort: LibrarySort, page_id: &str) -> (&'static str, String, &'static str, &'static str) {
    if sort.needs_status_time() {
        (
            ", st.changed_at AS status_changed_at",
            format!("LEFT JOIN library_status_times st ON st.profile_id = ?1 AND st.id = {page_id}"),
            "page.status_changed_at",
            "",
        )
    } else {
        (
            "",
            String::new(),
            "st.changed_at",
            "LEFT JOIN library_status_times st ON st.profile_id = ?1 AND st.id = page.id",
        )
    }
}

fn entry_page(
    conn: &Connection,
    profile: i64,
    condition: &str,
    kind: CatalogKind,
    sort: LibrarySort,
    number: u32,
) -> AppResult<(Vec<LibraryRow>, bool)> {
    let kind_filter = kind_condition(kind);
    let (page_opened, outer_opened) = if sort.needs_opened() {
        (
            format!("{} AS effective_opened_at", effective_opened("titles.kind", "e.id", "e.opened_at")),
            "page.effective_opened_at".into(),
        )
    } else {
        (
            "NULL AS effective_opened_at".into(),
            effective_opened("page.kind", "page.id", "page.last_opened_at"),
        )
    };
    let (page_st_col, page_st_join, outer_st_col, outer_st_join) = status_time_clauses(sort, "e.id");
    let sql = format!(
        "WITH page AS (
           SELECT titles.id, titles.title, titles.year, titles.kind, titles.anime,
             e.rating, e.status, e.favorite, e.recommended, e.saved,
             e.opened_at AS last_opened_at, {page_opened}, e.position{page_st_col}
           FROM library_entries e
           JOIN titles ON titles.id = e.id AND titles.kind <> 'episode'
           {page_st_join}
           WHERE e.profile_id = ?1 AND e.series_id IS NULL AND {condition} AND {kind_filter}
           ORDER BY {page_order}
           LIMIT ?2 OFFSET ?3
         )
         SELECT page.id, page.title, page.year, page.kind, page.anime,
           page.rating, page.status, page.favorite, page.recommended, page.saved,
           page.last_opened_at, {outer_opened} AS opened_at, page.position,
           w.position_seconds, w.duration_seconds, {outer_st_col} AS status_changed_at
         FROM page
         LEFT JOIN watch_progress w ON w.profile_id = ?1 AND w.id = page.id
         {outer_st_join}
         ORDER BY {final_order}",
        page_order = sort.page_order(),
        final_order = sort.final_order(),
    );
    run_page(conn, &sql, profile, number)
}

fn recent_page(conn: &Connection, profile: i64, kind: CatalogKind, sort: LibrarySort, number: u32) -> AppResult<(Vec<LibraryRow>, bool)> {
    let kind_filter = kind_condition(kind);
    let (page_st_col, page_st_join, outer_st_col, outer_st_join) = status_time_clauses(sort, "opened.id");
    let sql = format!(
        "WITH opened AS (
           SELECT COALESCE(series_id, id) AS id, MAX(opened_at) AS opened_at
           FROM library_entries WHERE profile_id = ?1 AND opened_at IS NOT NULL GROUP BY 1
         ), page AS (
           SELECT titles.id, titles.title, titles.year, titles.kind, titles.anime,
             e.rating, e.status, COALESCE(e.favorite, 0) AS favorite, COALESCE(e.recommended, 0) AS recommended,
             COALESCE(e.saved, 0) AS saved, e.opened_at AS last_opened_at, opened.opened_at AS effective_opened_at, e.position{page_st_col}
           FROM opened
           JOIN titles ON titles.id = opened.id AND titles.kind <> 'episode'
           LEFT JOIN library_entries e ON e.profile_id = ?1 AND e.id = opened.id
           {page_st_join}
           WHERE {kind_filter}
           ORDER BY {page_order}
           LIMIT ?2 OFFSET ?3
         )
         SELECT page.id, page.title, page.year, page.kind, page.anime,
           page.rating, page.status, page.favorite, page.recommended, page.saved,
           page.last_opened_at, page.effective_opened_at AS opened_at, page.position,
           w.position_seconds, w.duration_seconds, {outer_st_col} AS status_changed_at
         FROM page
         LEFT JOIN watch_progress w ON w.profile_id = ?1 AND w.id = page.id
         {outer_st_join}
         ORDER BY {final_order}",
        page_order = sort.page_order(),
        final_order = sort.final_order(),
    );
    run_page(conn, &sql, profile, number)
}

pub fn counts(conn: &Connection, profile: i64, kind: CatalogKind) -> AppResult<ShelfCounts> {
    let kind_filter = kind_condition(kind);
    let sql = format!(
        "SELECT
           COUNT(*) FILTER (WHERE e.status = 'want'),
           COUNT(*) FILTER (WHERE e.status = 'watching'),
           COUNT(*) FILTER (WHERE e.status = 'paused'),
           COUNT(*) FILTER (WHERE e.status = 'watched'),
           COUNT(*) FILTER (WHERE e.status = 'dropped'),
           COUNT(*) FILTER (WHERE e.favorite = 1),
           COUNT(*) FILTER (WHERE e.recommended = 1),
           COUNT(*) FILTER (WHERE e.saved = 1),
           COUNT(*) FILTER (WHERE e.opened_at IS NOT NULL) + (
             SELECT COUNT(*)
             FROM (
               SELECT DISTINCT ep.series_id AS id
               FROM library_entries ep
               WHERE ep.profile_id = ?1 AND ep.series_id IS NOT NULL AND ep.opened_at IS NOT NULL
             ) ep
             JOIN titles ON titles.id = ep.id AND titles.kind <> 'episode'
             LEFT JOIN library_entries e ON e.profile_id = ?1 AND e.id = ep.id
             WHERE e.opened_at IS NULL AND {kind_filter}
           )
         FROM library_entries e
         JOIN titles ON titles.id = e.id AND titles.kind <> 'episode'
         WHERE e.profile_id = ?1 AND e.series_id IS NULL AND {kind_filter}"
    );
    let counts = conn.prepare_cached(&sql)?.query_row([profile], |row| {
        Ok(ShelfCounts {
            want: row.get(0)?,
            watching: row.get(1)?,
            paused: row.get(2)?,
            watched: row.get(3)?,
            dropped: row.get(4)?,
            favorite: row.get(5)?,
            recommended: row.get(6)?,
            saved: row.get(7)?,
            recent: row.get(8)?,
        })
    })?;
    Ok(counts)
}

pub fn shelf_page(
    conn: &Connection,
    profile: i64,
    shelf: Shelf,
    kind: CatalogKind,
    sort: LibrarySort,
    number: u32,
) -> AppResult<(Vec<LibraryRow>, bool)> {
    match shelf.entry_condition() {
        Some(condition) => entry_page(conn, profile, &condition, kind, sort, number),
        None => recent_page(conn, profile, kind, sort, number),
    }
}

pub fn continue_page(conn: &Connection, profile: i64, kind: CatalogKind, number: u32) -> AppResult<(Vec<LibraryRow>, bool)> {
    entry_page(conn, profile, "e.status IN ('watching', 'paused')", kind, LibrarySort::Recent, number)
}
