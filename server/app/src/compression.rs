use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, Request};
use axum::http::{Extensions, HeaderMap, StatusCode, Version, header};
use axum::middleware::Next;
use axum::response::Response;
use tower_http::CompressionLevel;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate, SizeAbove};

const MIN_COMPRESS_BYTES: u64 = 1024;
const TEXT_TYPES: [&str; 6] = [
    "application/json",
    "text/html",
    "text/css",
    "text/javascript",
    "image/svg+xml",
    "text/vtt",
];

#[derive(Clone, Copy)]
struct Loopback;

fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
    }
}

pub async fn mark_loopback(request: Request, next: Next) -> Response {
    let loopback = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|ConnectInfo(addr)| is_loopback(addr.ip()));
    let mut response = next.run(request).await;
    if loopback {
        response.extensions_mut().insert(Loopback);
    }
    response
}

fn should_compress(_: StatusCode, _: Version, headers: &HeaderMap, extensions: &Extensions) -> bool {
    if extensions.get::<Loopback>().is_some() {
        return false;
    }
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    TEXT_TYPES.iter().any(|text| content_type.starts_with(text))
}

pub fn layer() -> CompressionLayer<impl Predicate> {
    CompressionLayer::new()
        .quality(CompressionLevel::Fastest)
        .compress_when(SizeAbove::new(MIN_COMPRESS_BYTES).and(should_compress))
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

    use axum::Router;
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Request, header};
    use axum::middleware;
    use axum::routing::get;
    use tower::Service;

    use super::{layer, mark_loopback};

    fn test_app() -> Router {
        let large_json = format!(r#"{{"items":[{}]}}"#, (0..400).map(|i| i.to_string()).collect::<Vec<_>>().join(","));
        let large_bin = vec![b'x'; 2048];
        Router::new()
            .route(
                "/large.json",
                get(move || {
                    let body = large_json.clone();
                    async move { ([(header::CONTENT_TYPE, "application/json")], body) }
                }),
            )
            .route(
                "/small.json",
                get(|| async { ([(header::CONTENT_TYPE, "application/json")], r#"{"ok":true}"#) }),
            )
            .route(
                "/large.bin",
                get(move || {
                    let body = large_bin.clone();
                    async move { ([(header::CONTENT_TYPE, "application/octet-stream")], body) }
                }),
            )
            .layer(middleware::from_fn(mark_loopback))
            .layer(layer())
    }

    async fn send(app: &mut Router, path: &str, remote: SocketAddr, accept_encoding: &str) -> axum::response::Response {
        let mut request = Request::builder()
            .uri(path)
            .header(header::ACCEPT_ENCODING, accept_encoding)
            .body(Body::empty())
            .unwrap();
        request.extensions_mut().insert(ConnectInfo(remote));
        app.call(request).await.unwrap()
    }

    #[tokio::test]
    async fn skips_dynamic_compression_on_loopback_addresses() {
        let mut app = test_app();
        let loopback_addrs = [
            SocketAddr::from((Ipv4Addr::LOCALHOST, 40000)),
            SocketAddr::from((Ipv6Addr::LOCALHOST, 40001)),
            SocketAddr::from((Ipv4Addr::LOCALHOST.to_ipv6_mapped(), 40002)),
        ];
        for addr in loopback_addrs {
            let response = send(&mut app, "/large.json", addr, "br, gzip").await;
            assert_eq!(response.status(), 200);
            assert!(response.headers().get(header::CONTENT_ENCODING).is_none());
        }
    }

    #[tokio::test]
    async fn compresses_large_text_for_remote_clients_only() {
        let mut app = test_app();
        let remote = SocketAddr::from((Ipv4Addr::new(192, 168, 1, 50), 40003));

        let br = send(&mut app, "/large.json", remote, "br").await;
        assert_eq!(br.headers().get(header::CONTENT_ENCODING).unwrap(), "br");

        let gzip = send(&mut app, "/large.json", remote, "gzip").await;
        assert_eq!(gzip.headers().get(header::CONTENT_ENCODING).unwrap(), "gzip");

        let small = send(&mut app, "/small.json", remote, "br, gzip").await;
        assert!(small.headers().get(header::CONTENT_ENCODING).is_none());

        let binary = send(&mut app, "/large.bin", remote, "br, gzip").await;
        assert!(binary.headers().get(header::CONTENT_ENCODING).is_none());
    }
}
