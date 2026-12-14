use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use watchit_core::{AppError, AppResult, Db};

const CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PcMediaItem {
    pub id: String,
    pub title_id: String,
    pub title: String,
    pub imdb_id: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub file_name: String,
    pub size_bytes: u64,
    pub ready: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PcMediaResponse {
    pub available: bool,
    pub items: Vec<PcMediaItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadState {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PcDownloadProgress {
    pub id: String,
    pub media_id: String,
    pub title_id: String,
    pub file_name: String,
    pub state: DownloadState,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub progress: f64,
    pub local_path: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PcDownloadsResponse {
    pub downloads: Vec<PcDownloadProgress>,
}

fn table_exists(conn: &Connection, table: &str) -> AppResult<bool> {
    let exists: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

fn parse_title_parts(title_id: &str) -> (String, Option<u32>, Option<u32>) {
    let mut parts = title_id.split(':');
    let imdb = parts.next().unwrap_or(title_id).to_owned();
    let season = parts.next().and_then(|value| value.parse::<u32>().ok());
    let episode = parts.next().and_then(|value| value.parse::<u32>().ok());
    (imdb, season, episode)
}

fn parse_media_id(id: &str) -> AppResult<(String, i64)> {
    let (info_hash, index_raw) = id
        .split_once(':')
        .ok_or_else(|| AppError::bad_request("Invalid media id."))?;
    let file_index = index_raw
        .parse::<i64>()
        .map_err(|_| AppError::bad_request("Invalid media file index."))?;
    Ok((info_hash.to_ascii_lowercase(), file_index))
}

fn library_link_map(conn: &Connection) -> AppResult<HashMap<(String, i64), PathBuf>> {
    let mut links = HashMap::new();
    if !table_exists(conn, "library_files")? {
        return Ok(links);
    }
    let mut statement = conn.prepare("SELECT info_hash, file_index, path FROM library_files")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (info_hash, file_index, path) = row?;
        links.insert((info_hash.to_ascii_lowercase(), file_index), PathBuf::from(path));
    }
    Ok(links)
}

fn resolve_file_path(
    links: &HashMap<(String, i64), PathBuf>,
    info_hash: &str,
    file_index: i64,
    download_dir: &str,
    file_name: &str,
) -> Option<PathBuf> {
    if let Some(linked) = links.get(&(info_hash.to_ascii_lowercase(), file_index))
        && linked.is_file()
    {
        return Some(linked.clone());
    }
    let direct = Path::new(download_dir).join(file_name);
    if direct.is_file() {
        return Some(direct);
    }
    None
}

fn lookup_library_link(conn: &Connection, info_hash: &str, file_index: i64) -> AppResult<Option<PathBuf>> {
    if !table_exists(conn, "library_links")? {
        return Ok(None);
    }
    let path: Option<String> = conn
        .prepare_cached("SELECT path FROM library_links WHERE lower(info_hash) = ?1 AND file_index = ?2 LIMIT 1")?
        .query_row(params![info_hash, file_index], |row| row.get(0))
        .optional()?;
    Ok(path.map(PathBuf::from))
}

fn title_name_map_for(conn: &Connection, ids: &[String]) -> AppResult<HashMap<String, String>> {
    let mut names = HashMap::new();
    if ids.is_empty() || !table_exists(conn, "titles")? {
        return Ok(names);
    }
    let list = serde_json::to_string(ids).unwrap_or_default();
    let mut statement = conn.prepare_cached("SELECT id, title FROM titles WHERE id IN (SELECT value FROM json_each(?1))")?;
    let rows = statement.query_map([list], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
    for row in rows {
        let (id, title) = row?;
        names.insert(id, title);
    }
    Ok(names)
}

pub fn list_local_media(conn: &Connection) -> AppResult<Vec<PcMediaItem>> {
    if !table_exists(conn, "transfers")? || !table_exists(conn, "transfer_files")? {
        return Ok(Vec::new());
    }
    let links = library_link_map(conn)?;
    let mut statement = conn.prepare(
        "SELECT f.info_hash, f.file_index, f.name, f.size_bytes, COALESCE(f.title_id, t.title_id), t.name, t.download_dir
         FROM transfer_files f
         JOIN transfers t ON t.info_hash = f.info_hash
         ORDER BY t.last_used_at DESC, f.file_index ASC",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?.max(0) as u64,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut needed_ids = Vec::with_capacity(rows.len() * 2);
    for (_, _, _, _, title_id, _, _) in &rows {
        needed_ids.push(title_id.clone());
        let (imdb_id, _, _) = parse_title_parts(title_id);
        if imdb_id != *title_id {
            needed_ids.push(imdb_id);
        }
    }
    let titles = title_name_map_for(conn, &needed_ids)?;

    let mut items = Vec::new();
    for (info_hash, file_index, file_name, size_bytes, title_id, transfer_name, download_dir) in rows {
        let Some(path) = resolve_file_path(&links, &info_hash, file_index, &download_dir, &file_name) else {
            continue;
        };
        let actual_size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(size_bytes);
        let ready = size_bytes == 0 || actual_size >= size_bytes;
        let (imdb_id, season, episode) = parse_title_parts(&title_id);
        let title = titles
            .get(&title_id)
            .or_else(|| titles.get(&imdb_id))
            .cloned()
            .unwrap_or(transfer_name);
        let display_name = Path::new(&file_name)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&file_name)
            .to_owned();
        items.push(PcMediaItem {
            id: format!("{}:{file_index}", info_hash.to_ascii_lowercase()),
            title_id,
            title,
            imdb_id,
            season,
            episode,
            file_name: display_name,
            size_bytes: actual_size,
            ready,
        });
    }
    Ok(items)
}

pub fn lookup_local_media_file(conn: &Connection, id: &str) -> AppResult<Option<(PathBuf, String)>> {
    if !table_exists(conn, "transfers")? || !table_exists(conn, "transfer_files")? {
        return Ok(None);
    }
    let (info_hash, file_index) = parse_media_id(id)?;
    let found: Option<(String, String)> = conn
        .prepare_cached(
            "SELECT f.name, t.download_dir
             FROM transfer_files f
             JOIN transfers t ON t.info_hash = f.info_hash
             WHERE lower(f.info_hash) = ?1 AND f.file_index = ?2",
        )?
        .query_row(params![info_hash, file_index], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((file_name, download_dir)) = found else {
        return Ok(None);
    };
    let path = match lookup_library_link(conn, &info_hash, file_index)? {
        Some(linked) if linked.is_file() => linked,
        _ => {
            let direct = Path::new(&download_dir).join(&file_name);
            if !direct.is_file() {
                return Ok(None);
            }
            direct
        }
    };
    let display_name = Path::new(&file_name)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&file_name)
        .to_owned();
    Ok(Some((path, display_name)))
}

fn content_type(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase());
    match ext.as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("avi") => "video/x-msvideo",
        Some("mov") => "video/quicktime",
        Some("ts" | "m2ts") => "video/mp2t",
        _ => "application/octet-stream",
    }
}

enum ByteRange {
    Whole,
    Part { start: u64, end: u64 },
    Unsatisfiable,
}

fn parse_range(headers: &HeaderMap, len: u64) -> ByteRange {
    let Some(spec) = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().strip_prefix("bytes="))
    else {
        return ByteRange::Whole;
    };
    if spec.contains(',') {
        return ByteRange::Whole;
    }
    let Some((start_raw, end_raw)) = spec.split_once('-') else {
        return ByteRange::Whole;
    };
    let last = len.saturating_sub(1);
    let (start, end) = match (start_raw.trim().parse::<u64>().ok(), end_raw.trim().parse::<u64>().ok()) {
        (Some(start), Some(end)) => (start, end.min(last)),
        (Some(start), None) if end_raw.trim().is_empty() => (start, last),
        (None, Some(suffix)) if start_raw.trim().is_empty() && suffix > 0 => (len.saturating_sub(suffix), last),
        _ => return ByteRange::Whole,
    };
    if len == 0 || start >= len || start > end {
        return ByteRange::Unsatisfiable;
    }
    ByteRange::Part { start, end }
}

pub async fn serve_local_media_file(
    db: &Db,
    id: String,
    method: Method,
    headers: HeaderMap,
) -> AppResult<Response> {
    let found = db.run(move |conn| lookup_local_media_file(conn, &id)).await?;
    let Some((path, name)) = found else {
        return Err(AppError::not_found("Media file not found."));
    };
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|_| AppError::not_found("Media file not found on disk."))?;
    let len = meta.len();

    let mut out = HeaderMap::new();
    out.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    out.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(&name)));

    let (status, start, take) = match parse_range(&headers, len) {
        ByteRange::Whole => (StatusCode::OK, 0, len),
        ByteRange::Part { start, end } => {
            let value = HeaderValue::from_str(&format!("bytes {start}-{end}/{len}"))
                .map_err(AppError::internal)?;
            out.insert(header::CONTENT_RANGE, value);
            (StatusCode::PARTIAL_CONTENT, start, end - start + 1)
        }
        ByteRange::Unsatisfiable => {
            let value = HeaderValue::from_str(&format!("bytes */{len}")).map_err(AppError::internal)?;
            out.insert(header::CONTENT_RANGE, value);
            return Ok((StatusCode::RANGE_NOT_SATISFIABLE, out).into_response());
        }
    };
    out.insert(header::CONTENT_LENGTH, HeaderValue::from(take));

    if method == Method::HEAD || take == 0 {
        return Ok((status, out).into_response());
    }
    let mut file = File::open(&path).await.map_err(AppError::internal)?;
    if start > 0 {
        file.seek(SeekFrom::Start(start)).await.map_err(AppError::internal)?;
    }
    let stream = ReaderStream::with_capacity(file.take(take), CHUNK_BYTES);
    Ok((status, out, Body::from_stream(stream)).into_response())
}

pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "media.bin".to_owned()
    } else {
        cleaned
    }
}
