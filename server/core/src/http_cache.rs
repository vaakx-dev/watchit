use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{AppError, AppResult};

const PRIVATE_REVALIDATE: &str = "private, no-cache";

fn strip_weak(tag: &str) -> &str {
    tag.strip_prefix("W/").unwrap_or(tag)
}

pub fn etag_matches(headers: &HeaderMap, etag: &str) -> bool {
    let target = strip_weak(etag.trim());
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|candidate| candidate == "*" || strip_weak(candidate) == target)
}

pub fn json_cached(headers: &HeaderMap, value: &impl Serialize) -> AppResult<Response> {
    let body = serde_json::to_vec(value).map_err(AppError::internal)?;
    let digest = Sha256::digest(&body);
    let tag = URL_SAFE_NO_PAD.encode(&digest[..16]);
    let etag = format!("\"{tag}\"");
    let mut response_headers = HeaderMap::new();
    response_headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(PRIVATE_REVALIDATE));
    response_headers.insert(header::VARY, HeaderValue::from_static("Accept-Language"));
    response_headers.insert(header::ETAG, HeaderValue::from_str(&etag).map_err(AppError::internal)?);
    if etag_matches(headers, &etag) {
        return Ok((StatusCode::NOT_MODIFIED, response_headers).into_response());
    }
    response_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    Ok((StatusCode::OK, response_headers, Body::from(body)).into_response())
}
