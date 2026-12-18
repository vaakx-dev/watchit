use std::path::Path;

use axum::Router;
use axum::http::{HeaderValue, Response, header};
use tower::Layer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

const HASHED: &str = "public, max-age=31536000, immutable";
const REVALIDATE: &str = "no-cache";

fn cache<B>(policy: &'static str) -> SetResponseHeaderLayer<impl Fn(&Response<B>) -> Option<HeaderValue> + Clone> {
    SetResponseHeaderLayer::overriding(header::CACHE_CONTROL, move |response: &Response<B>| {
        response.status().is_success().then(|| HeaderValue::from_static(policy))
    })
}

pub fn router(web_dir: &Path) -> Router {
    let assets = ServeDir::new(web_dir.join("assets"))
        .precompressed_br()
        .precompressed_gzip();
    let index = ServeFile::new(web_dir.join("index.html"))
        .precompressed_br()
        .precompressed_gzip();
    let pages = ServeDir::new(web_dir)
        .precompressed_br()
        .precompressed_gzip()
        .fallback(index);
    Router::new()
        .nest_service("/assets", cache(HASHED).layer(assets))
        .fallback_service(cache(REVALIDATE).layer(pages))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use axum::body::{Body, to_bytes};
    use axum::http::{Request, header};
    use tower::Service;

    use super::router;

    fn temp_web_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("watchit-web-test-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(dir.join("assets")).unwrap();
        dir
    }

    async fn get_asset(app: &mut axum::Router, uri: &str, accept_encoding: &str) -> (axum::http::HeaderMap, Vec<u8>) {
        let request = Request::builder()
            .uri(uri)
            .header(header::ACCEPT_ENCODING, accept_encoding)
            .body(Body::empty())
            .unwrap();
        let response = app.call(request).await.unwrap();
        assert_eq!(response.status(), 200);
        let headers = response.headers().clone();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec();
        (headers, body)
    }

    #[tokio::test]
    async fn negotiates_precompressed_assets_and_falls_back_when_absent() {
        let dir = temp_web_dir("negotiate");
        fs::write(dir.join("index.html"), b"<html>raw</html>").unwrap();
        fs::write(dir.join("index.html.br"), b"br-index").unwrap();
        fs::write(dir.join("assets/app.js"), b"console.log('raw');").unwrap();
        fs::write(dir.join("assets/app.js.br"), b"br-app").unwrap();
        fs::write(dir.join("assets/app.js.gz"), b"gz-app").unwrap();
        fs::write(dir.join("assets/plain.js"), b"console.log('plain');").unwrap();

        let mut app = router(&dir);

        let (br_headers, br_body) = get_asset(&mut app, "/assets/app.js", "br, gzip").await;
        assert_eq!(br_headers.get(header::CONTENT_ENCODING).unwrap(), "br");
        assert_eq!(br_headers.get(header::CACHE_CONTROL).unwrap(), "public, max-age=31536000, immutable");
        assert_eq!(br_body, b"br-app");

        let (gz_headers, gz_body) = get_asset(&mut app, "/assets/app.js", "gzip").await;
        assert_eq!(gz_headers.get(header::CONTENT_ENCODING).unwrap(), "gzip");
        assert_eq!(gz_body, b"gz-app");

        let (raw_headers, raw_body) = get_asset(&mut app, "/assets/app.js", "identity").await;
        assert!(raw_headers.get(header::CONTENT_ENCODING).is_none());
        assert_eq!(raw_body, b"console.log('raw');");

        let (plain_headers, plain_body) = get_asset(&mut app, "/assets/plain.js", "br, gzip").await;
        assert!(plain_headers.get(header::CONTENT_ENCODING).is_none());
        assert_eq!(plain_body, b"console.log('plain');");

        let (spa_headers, spa_body) = get_asset(&mut app, "/movies/123", "br").await;
        assert_eq!(spa_headers.get(header::CONTENT_ENCODING).unwrap(), "br");
        assert_eq!(spa_headers.get(header::CACHE_CONTROL).unwrap(), "no-cache");
        assert_eq!(spa_body, b"br-index");

        let _ = fs::remove_dir_all(&dir);
    }
}
