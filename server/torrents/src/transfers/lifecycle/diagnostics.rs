use super::{Bytes, Kind, setup};
use crate::transfers::model::StallReason;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_private_transfer_distinguishes_unknown_from_zero_without_sharing_tracker_details() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/announce?key=testsecret", tracker.local_addr().unwrap());
    let metadata = format!(
        "d8:announce{}:{url}4:infod6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrst7:privatei1eee",
        url.len()
    );
    let upload = transfers
        .add_torrent_bytes(Bytes::from(metadata), None, Kind::Download, false)
        .await
        .unwrap();
    let handle = transfers.ready_handle(&upload.id).await.unwrap();
    handle.wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    let queued = transfers.transfer(&upload.id).unwrap();
    assert_eq!(queued.peers, None);
    assert_eq!(queued.peer_stats, None);
    transfers.reconcile(Default::default(), 0).await;
    transfers.reconcile(Default::default(), 1).await;
    transfers.reconcile(Default::default(), 95).await;
    let stalled = transfers.transfer(&upload.id).unwrap();
    assert_eq!(stalled.peers, Some(0));
    assert_eq!(stalled.peer_stats.as_ref().unwrap().seen, 0);
    assert_eq!(stalled.stall_reason, Some(StallReason::NoPeersSeen));
    assert_eq!(stalled.configured_trackers, Some(1));
    let response = serde_json::to_string(&stalled).unwrap();
    assert!(!response.contains("testsecret"));
    assert!(!response.contains("127.0.0.1"));
    transfers.session.stop().await;
}
