use std::sync::Arc;

use bytes::Bytes;
use librqbit::TorrentStatsState;

use super::{FILE, Kind, State, Transfers, setup};

const NEXT: Bytes = Bytes::from_static(b"d4:infod6:lengthi1e4:name8:next.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrstee");

async fn enqueue(transfers: &Arc<Transfers>, file: Bytes) -> String {
    let transfer = transfers.add_torrent_bytes(file, None, Kind::Download, false).await.unwrap();
    let handle = transfers.ready_handle(&transfer.id).await.unwrap();
    handle.wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    transfer.id
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notification_controls_only_its_downloads_without_a_webview() {
    use super::super::control::Change;
    use crate::DownloadAction;
    use tokio::sync::mpsc;

    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let movie = enqueue(&transfers, FILE).await;
    let manual = enqueue(&transfers, NEXT).await;
    let stream = Bytes::from_static(b"d4:infod6:lengthi1e4:name8:live.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrstee");
    let stream = transfers.add_torrent_bytes(stream, None, Kind::Stream, false).await.unwrap();
    let pause = Change { paused: Some(true), kind: None, notify_when_ready: None, queue_position: None };
    transfers.change(&manual, pause).await.unwrap();
    transfers.reconcile(Default::default(), 0).await;
    let (send, actions) = mpsc::unbounded_channel();
    let (report, mut reports) = mpsc::unbounded_channel();
    let engine = transfers.clone();
    let monitor = tokio::spawn(async move {
        engine.monitor_downloads(actions, |status| report.send(status).unwrap()).await;
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let running = reports.recv().await.unwrap().unwrap();
        assert_eq!(running.count, 1);
        assert!(!running.paused);
        send.send(DownloadAction::Pause).unwrap();
        let paused = reports.recv().await.unwrap().unwrap();
        assert!(paused.paused);
        assert_eq!(paused.count, 1);
        assert_eq!(transfers.transfer(&movie).unwrap().state, State::Paused);
        send.send(DownloadAction::Resume).unwrap();
        assert_eq!(reports.recv().await.unwrap(), Some(running));
        assert_eq!(transfers.transfer(&manual).unwrap().state, State::Paused);
        send.send(DownloadAction::Stop).unwrap();
        assert_eq!(reports.recv().await.unwrap(), None);
        send.send(DownloadAction::Resume).unwrap();
        drop(send);
        monitor.await.unwrap();
        assert_eq!(transfers.transfer(&movie).unwrap().state, State::Paused);
        assert_eq!(transfers.transfer(&manual).unwrap().state, State::Paused);
        assert_ne!(transfers.transfer(&stream.id).unwrap().state, State::Paused);
    }).await.unwrap();
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stalled_download_yields_to_waiting_work_and_retries_when_capacity_returns() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.settings.write().unwrap().max_active = 1;
    let first = enqueue(&transfers, FILE).await;
    let next = enqueue(&transfers, NEXT).await;
    transfers.reconcile(Default::default(), 0).await;
    assert_eq!(transfers.transfer(&first).unwrap().state, State::Downloading);
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Queued);
    transfers.reconcile(Default::default(), 1).await;
    transfers.reconcile(Default::default(), 100).await;
    let stalled = transfers.transfer(&first).unwrap();
    assert_eq!(stalled.state, State::Queued);
    assert!(stalled.error.is_some());
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Downloading);
    transfers.reconcile(Default::default(), 161).await;
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Downloading);
    transfers.remove(&next, false).await.unwrap();
    transfers.reconcile(Default::default(), 162).await;
    assert_eq!(transfers.transfer(&first).unwrap().state, State::Downloading);
    transfers.reconcile(Default::default(), 163).await;
    transfers.reconcile(Default::default(), 260).await;
    assert_eq!(transfers.transfer(&first).unwrap().state, State::Downloading);
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn verification_and_engine_errors_leave_room_for_another_download() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.settings.write().unwrap().disk_budget_bytes = Some(1);
    let first = enqueue(&transfers, FILE).await;
    let next = enqueue(&transfers, NEXT).await;
    let handle = transfers.ready_handle(&first).await.unwrap();
    let mut stats = handle.stats();
    stats.state = TorrentStatsState::Initializing { paused: true };
    stats.progress_bytes = 1;
    stats.total_bytes = 4;
    stats.file_progress.clear();
    transfers.entries().get_mut(&first).unwrap().engine.as_mut().unwrap().stats = Arc::new(stats);
    let checking = transfers.transfer(&first).unwrap();
    assert_eq!(checking.state, State::Verifying);
    assert_eq!(checking.verification_progress, Some(0.25));
    assert_eq!(checking.progress, 0.0);
    assert_eq!(checking.downloaded_bytes, 0);
    transfers.reconcile(Default::default(), 0).await;
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Downloading);
    let mut stats = handle.stats();
    stats.state = TorrentStatsState::Error;
    stats.error = Some("Read failed".into());
    transfers.entries().get_mut(&first).unwrap().engine.as_mut().unwrap().stats = Arc::new(stats);
    transfers.reconcile(Default::default(), 1).await;
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Downloading);
    transfers.session.stop().await;
}
