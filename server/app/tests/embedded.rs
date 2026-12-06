use std::path::PathBuf;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use watchit_server::{EmbeddedConfig, start_embedded};

fn temp_dir(label: &str) -> PathBuf {
    let suffix = format!(
        "watchit-embedded-test-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let path = std::env::temp_dir().join(suffix);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[tokio::test]
async fn start_embedded_binds_loopback_and_serves_ping() {
    let dir = temp_dir("ping");
    let server = start_embedded(EmbeddedConfig {
        data_dir: dir.clone(),
        port: 0,
        web_dir: None,
        ffmpeg_dir: None,
    })
    .await
    .unwrap();

    assert!(server.port > 0);
    assert!(server.addr.ip().is_loopback());

    let mut stream = TcpStream::connect(server.addr).await.unwrap();
    stream
        .write_all(b"GET /api/pairing/ping HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();

    assert!(response.starts_with("HTTP/1.1 200 OK"));
    assert!(response.contains("\"device_id\""));
    assert!(response.contains("\"device_name\""));

    server.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}
