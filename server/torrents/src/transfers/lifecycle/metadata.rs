use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{Duration, timeout},
};

use super::{Kind, setup};
use crate::transfers::control::Change;

async fn announce(listener: &TcpListener) -> TcpStream {
    loop {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while let Ok(byte) = stream.read_u8().await {
            request.push(byte);
            if request.ends_with(b"\r\n\r\n") || request.len() > 8192 {
                break;
            }
        }
        if request.starts_with(b"GET /announce?") {
            return stream;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_an_unresolved_magnet_honors_retry_after() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let other = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hash = "a".repeat(40);
    let uri = format!(
        "magnet:?xt=urn:btih:{hash}&tr=http://{}/announce&tr=http://{}/announce",
        tracker.local_addr().unwrap(),
        other.local_addr().unwrap()
    );
    transfers.add_magnet(&uri, None, Kind::Download, false).await.unwrap();
    let wait = Duration::from_secs(4);
    let mut first = timeout(wait, announce(&tracker)).await.unwrap();
    let pending = timeout(wait, announce(&other)).await.unwrap();
    first
        .write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 120\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    timeout(wait, first.read_to_end(&mut Vec::new())).await.unwrap().unwrap();
    for paused in [true, false] {
        let change = Change {
            paused: Some(paused),
            kind: None,
            notify_when_ready: None,
            queue_position: None,
        };
        transfers.change(&hash, change).await.unwrap();
    }
    drop(pending);
    let _resumed = timeout(wait, announce(&other)).await.unwrap();
    assert!(timeout(Duration::from_millis(500), announce(&tracker)).await.is_err());
    transfers.session.stop().await;
}
