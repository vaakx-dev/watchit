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
    transfers.reconcile(Default::default(), 10).await;
    let stalled = transfers.transfer(&first).unwrap();
    assert_eq!(stalled.state, State::Queued);
    assert!(stalled.error.is_some());
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Downloading);
    transfers.reconcile(Default::default(), 18).await;
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Downloading);
    transfers.remove(&next, false).await.unwrap();
    transfers.reconcile(Default::default(), 19).await;
    assert_eq!(transfers.transfer(&first).unwrap().state, State::Downloading);
    transfers.reconcile(Default::default(), 20).await;
    transfers.reconcile(Default::default(), 21).await;
    assert_eq!(transfers.transfer(&first).unwrap().stalled_since, None);
    transfers.reconcile(Default::default(), 22).await;
    let stalled = transfers.transfer(&first).unwrap();
    assert_eq!(stalled.state, State::Downloading);
    assert_eq!(stalled.stalled_since, Some(20));
    let mut stats = transfers.ready_handle(&first).await.unwrap().stats();
    stats.live.as_mut().unwrap().snapshot.fetched_bytes = 1;
    transfers.entries().get_mut(&first).unwrap().engine.as_mut().unwrap().stats = Arc::new(stats);
    transfers.reconcile(Default::default(), 23).await;
    let resumed = transfers.transfer(&first).unwrap();
    assert_eq!(resumed.stalled_since, None);
    assert_eq!(resumed.recovery_attempts, None);
    assert_eq!(resumed.retry_at, None);
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recovery_repeats_without_restarting_the_download() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let id = enqueue(&transfers, FILE).await;
    transfers.reconcile(Default::default(), 0).await;
    let handle = transfers.ready_handle(&id).await.unwrap();
    let original = handle.live().unwrap();
    for (time, attempts, next) in [
        (1, None, None),
        (2, None, None),
        (3, Some(1), Some(11)),
        (10, Some(1), Some(11)),
        (11, Some(2), Some(19)),
        (19, Some(3), Some(27)),
        (27, Some(4), Some(35)),
    ] {
        transfers.reconcile(Default::default(), time).await;
        let download = transfers.transfer(&id).unwrap();
        assert_eq!(download.recovery_attempts, attempts);
        assert_eq!(download.retry_at, next);
        assert_eq!(download.state, State::Downloading);
        assert!(Arc::ptr_eq(&original, &handle.live().unwrap()));
    }
    transfers.pause_all().await.unwrap();
    transfers.reconcile(Default::default(), 35).await;
    let paused = transfers.transfer(&id).unwrap();
    assert_eq!(paused.state, State::Paused);
    assert_eq!(paused.retry_at, None);
    assert_eq!(paused.recovery_attempts, None);
    transfers.remove(&id, false).await.unwrap();
    assert!(transfers.transfer(&id).is_none());
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_file_does_not_report_recovery_or_spin_until_the_next_retry() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let id = enqueue(&transfers, FILE).await;
    transfers.reconcile(Default::default(), 0).await;
    transfers.reconcile(Default::default(), 1).await;
    transfers.entries().get_mut(&id).unwrap().files[0].index = 1;
    transfers.reconcile(Default::default(), 3).await;
    let skipped = transfers.transfer(&id).unwrap();
    assert_eq!(skipped.recovery_attempts, None);
    assert_eq!(skipped.retry_at, Some(11));
    transfers.entries().get_mut(&id).unwrap().files[0].index = 0;
    transfers.reconcile(Default::default(), 4).await;
    assert_eq!(transfers.transfer(&id).unwrap().recovery_attempts, None);
    transfers.reconcile(Default::default(), 11).await;
    assert_eq!(transfers.transfer(&id).unwrap().recovery_attempts, Some(1));
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stalled_download_rejoins_the_queue_ahead_of_new_work() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.settings.write().unwrap().max_active = 1;
    let first = enqueue(&transfers, FILE).await;
    transfers.reconcile(Default::default(), 0).await;
    transfers.reconcile(Default::default(), 1).await;
    transfers.reconcile(Default::default(), 3).await;
    let next = enqueue(&transfers, NEXT).await;
    transfers.reconcile(Default::default(), 10).await;
    assert_eq!(transfers.transfer(&first).unwrap().stalled_since, None);
    transfers.settings.write().unwrap().max_active = 2;
    transfers.reconcile(Default::default(), 17).await;
    let cooling = transfers.transfer(&first).unwrap();
    assert_eq!(cooling.state, State::Queued);
    assert_eq!(cooling.retry_at, Some(18));
    assert!(cooling.error.is_some());
    transfers.settings.write().unwrap().max_active = 1;
    transfers.reconcile(Default::default(), 18).await;
    let waiting = transfers.transfer(&first).unwrap();
    assert_eq!(waiting.state, State::Queued);
    assert_eq!(waiting.retry_at, None);
    assert_eq!(waiting.error, None);
    let last = Bytes::from_static(b"d4:infod6:lengthi1e4:name8:last.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrstee");
    let third = enqueue(&transfers, last).await;
    transfers.remove(&next, false).await.unwrap();
    transfers.reconcile(Default::default(), 19).await;
    assert_eq!(transfers.transfer(&first).unwrap().state, State::Downloading);
    assert_eq!(transfers.transfer(&third).unwrap().state, State::Queued);
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stalled_downloads_cannot_keep_a_third_download_waiting_forever() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.settings.write().unwrap().max_active = 1;
    let first = enqueue(&transfers, FILE).await;
    let next = enqueue(&transfers, NEXT).await;
    let last = enqueue(&transfers, Bytes::from_static(b"d4:infod6:lengthi1e4:name8:last.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrstee")).await;
    for (time, active) in [(0, &first), (1, &first), (10, &next), (11, &next), (20, &last), (21, &last), (30, &first)] {
        transfers.reconcile(Default::default(), time).await;
        assert_eq!(transfers.transfer(active).unwrap().state, State::Downloading, "at {time}");
    }
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moving_a_download_to_the_front_overrides_its_retry_delay() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.settings.write().unwrap().max_active = 1;
    let first = enqueue(&transfers, FILE).await;
    let next = enqueue(&transfers, NEXT).await;
    transfers.reconcile(Default::default(), 0).await;
    transfers.reconcile(Default::default(), 1).await;
    transfers.reconcile(Default::default(), 10).await;
    transfers.move_in_queue(&first, 0).await.unwrap();
    transfers.reconcile(Default::default(), 11).await;
    assert_eq!(transfers.transfer(&first).unwrap().state, State::Downloading);
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Queued);
    transfers.session.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watching_clears_the_stall_and_restores_normal_queue_priority() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.settings.write().unwrap().max_active = 1;
    let first = enqueue(&transfers, FILE).await;
    transfers.reconcile(Default::default(), 0).await;
    transfers.reconcile(Default::default(), 1).await;
    transfers.reconcile(Default::default(), 3).await;
    assert_eq!(transfers.transfer(&first).unwrap().stalled_since, Some(1));
    transfers.settings.write().unwrap().while_watching = crate::bandwidth::WhileWatching::None;
    transfers.entries().get_mut(&first).unwrap().readers = 1;
    transfers.reconcile(Default::default(), 4).await;
    assert_eq!(transfers.transfer(&first).unwrap().stalled_since, None);
    let next = enqueue(&transfers, NEXT).await;
    transfers.reconcile(Default::default(), 5).await;
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Downloading);
    transfers.entries().get_mut(&first).unwrap().readers = 0;
    transfers.reconcile(Default::default(), 6).await;
    assert_eq!(transfers.transfer(&first).unwrap().state, State::Downloading);
    assert_eq!(transfers.transfer(&next).unwrap().state, State::Queued);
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn budget_blocked_download_reports_storage_block_and_resumes_when_budget_is_raised() {
    use crate::queue::BudgetStatus;
    use crate::transfers::model::StorageBlock;
    use crate::transfers::storage::BudgetCheckRequest;

    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    transfers.db.run(|conn| crate::settings::create_table(conn)).await.unwrap();
    transfers.settings.write().unwrap().disk_budget_bytes = Some(1);
    let large = Bytes::from_static(b"d4:infod6:lengthi1024e4:name9:large.mp412:piece lengthi16384e6:pieces20:abcdefghijklmnopqrstee");
    let blocked_id = enqueue(&transfers, large).await;
    transfers.reconcile(Default::default(), 0).await;

    let blocked = transfers.transfer(&blocked_id).unwrap();
    assert_eq!(blocked.state, State::Queued);
    assert_eq!(blocked.storage_block, Some(StorageBlock::DiskBudget));
    assert_eq!(blocked.error.as_deref(), Some("Waiting for room in the disk budget."));

    let check = transfers
        .check_storage_budget(BudgetCheckRequest {
            size_bytes: None,
            info_hash: None,
            transfer_ids: Some(vec![blocked_id.clone()]),
        })
        .unwrap();
    assert_eq!(check.status, BudgetStatus::BudgetExceeded);
    assert_eq!(check.required_bytes, 1024);
    assert_eq!(check.shortfall_bytes, 1023);
    let raised = check.recommended_budget_bytes.unwrap();
    assert!(raised >= check.projected_bytes);

    transfers
        .change_settings(
            move |current| {
                let mut next = current.clone();
                next.disk_budget_bytes = Some(raised);
                Ok(next)
            },
            |_| Ok(()),
        )
        .await
        .unwrap();
    transfers.reconcile(Default::default(), 1).await;

    let resumed = transfers.transfer(&blocked_id).unwrap();
    assert_eq!(resumed.state, State::Downloading);
    assert_eq!(resumed.storage_block, None);
    transfers.session.stop().await;
}
