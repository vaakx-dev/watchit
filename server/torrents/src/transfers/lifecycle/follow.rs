use std::sync::Arc;

use tokio::sync::Notify;

use super::{Kind, TitleName, Titles, Transfers, setup};
use crate::followed::{store, sync};
use crate::transfers::Entry;

const EPISODE: bytes::Bytes = bytes::Bytes::from_static(
        b"d4:infod6:lengthi1e4:name10:S01E01.mp412:piece lengthi16384e6:pieces20:\x11\xf6\xad\x8e\xc5\x2a\x29\x84\xab\xaa\xfd\x7c\x3b\x51\x65\x03\x78\x5c\x20\x727:privatei1eee",
    );

fn shared_profiles(transfers: &Transfers) {
    transfers
        .db
        .run_blocking(|conn| {
            store::create_table(conn)?;
            store::upsert(conn, "tt0903747", Some(1), None, 1)?;
            conn.execute_batch(
                "CREATE TABLE profiles(id INTEGER PRIMARY KEY);
                 CREATE TABLE library_entries(profile_id INTEGER, id TEXT, status TEXT, PRIMARY KEY(profile_id, id));
                 INSERT INTO profiles VALUES (1), (2);
                 INSERT INTO library_entries VALUES (1, 'tt0903747:1:1', 'watched');",
            )?;
            Ok(())
        })
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn completed_episode_is_kept_until_every_profile_watches() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    shared_profiles(&transfers);
    let bytes = EPISODE;
    let (hash, _) = super::engine::parse_torrent_bytes(&transfers.session, bytes.clone()).await.unwrap();
    let output = transfers.settings().torrents_folder().join(&hash);
    std::fs::create_dir_all(&output).unwrap();
    let file = output.join("S01E01.mp4");
    std::fs::write(&file, b"x").unwrap();
    let upload = transfers
        .add_torrent_bytes(bytes, Some("tt0903747:1:1".to_owned()), Kind::Download, false)
        .await
        .unwrap();
    transfers.ready_handle(&hash).await.unwrap().wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    assert_eq!(transfers.transfer(&hash).unwrap().progress, 1.0);
    let now = upload.added_at + crate::transfers::evict::WATCHED_GRACE_SECS + 1;
    transfers.reconcile(transfers.load_watched_ids(true).await, now).await;
    assert_eq!(std::fs::read(&file).unwrap(), b"x");
    assert_eq!(transfers.storage_summary().await.watched_reclaimable_count, 0);
    transfers
        .db
        .run_blocking(|conn| {
            conn.execute("INSERT INTO library_entries VALUES (2, 'tt0903747:1:1', 'watched')", [])?;
            Ok(())
        })
        .unwrap();
    assert_eq!(transfers.storage_summary().await.watched_reclaimable_count, 1);
    transfers.reconcile(transfers.load_watched_ids(true).await, now).await;
    assert!(transfers.transfer(&hash).is_none());
    assert!(!file.exists());
    transfers.session.stop().await;
}

async fn followed_stream(transfers: &Arc<Transfers>) -> String {
    shared_profiles(transfers);
    let stream = transfers
        .add_torrent_bytes(EPISODE, Some("tt0903747:1:1".to_owned()), Kind::Stream, false)
        .await
        .unwrap();
    assert_eq!(stream.files[0].title_id.as_deref(), Some("tt0903747:1:1"));
    stream.id
}

#[derive(Default)]
struct PendingCatalog {
    started: Notify,
    resume: Notify,
}

#[async_trait::async_trait]
impl Titles for PendingCatalog {
    async fn runtime_minutes(&self, _: &str) -> Option<u32> {
        None
    }

    async fn season_episodes(&self, _: &str, _: u32) -> Vec<u32> {
        self.started.notify_one();
        self.resume.notified().await;
        vec![1]
    }

    async fn name(&self, _: &str) -> Option<TitleName> {
        None
    }
}

#[tokio::test]
async fn unfollow_during_lookup_does_not_promote_a_stream() {
    let folder = tempfile::tempdir().unwrap();
    let mut transfers = setup(&folder).await;
    let catalog = Arc::new(PendingCatalog::default());
    Arc::get_mut(&mut transfers).unwrap().titles = catalog.clone();
    let id = followed_stream(&transfers).await;
    let unfollow = async {
        catalog.started.notified().await;
        transfers.db.run(|conn| store::remove(conn, "tt0903747")).await.unwrap();
        catalog.resume.notify_one();
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(sync::sync_all(&transfers), unfollow);
    })
    .await
    .unwrap();
    assert_eq!(transfers.transfer(&id).unwrap().kind, Kind::Stream);
    transfers.session.stop().await;
}

#[tokio::test]
async fn failed_download_does_not_block_promoting_a_local_stream_for_another_viewer() {
    let folder = tempfile::tempdir().unwrap();
    let mut transfers = setup(&folder).await;
    let catalog = Arc::new(PendingCatalog::default());
    catalog.resume.notify_one();
    Arc::get_mut(&mut transfers).unwrap().titles = catalog;
    let id = followed_stream(&transfers).await;
    let mut failed = transfers.entries()[&id].record.clone();
    failed.info_hash = "a".repeat(40);
    failed.kind = Kind::Download;
    failed.error = Some("Metadata timed out".to_owned());
    transfers.entries().insert(failed.info_hash.clone(), Entry::new(failed, Vec::new()));
    sync::sync_all(&transfers).await;
    assert_eq!(transfers.transfer(&id).unwrap().kind, Kind::Download);
    transfers.session.stop().await;
}

#[tokio::test]
async fn idle_saves_do_not_write_and_accounting_preserves_file_rows() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let upload = transfers.add_torrent_bytes(EPISODE, None, Kind::Download, false).await.unwrap();
    transfers
        .db
        .run_blocking(|conn| {
            conn.execute_batch(
                "CREATE TABLE changes(kind TEXT);
                 CREATE TRIGGER updates AFTER UPDATE ON transfers BEGIN INSERT INTO changes VALUES ('transfer'); END;
                 CREATE TRIGGER rewrites AFTER DELETE ON transfer_files BEGIN INSERT INTO changes VALUES ('file'); END;",
            )?;
            Ok(())
        })
        .unwrap();
    transfers.persist_all().await;
    transfers.entries().get_mut(&upload.id).unwrap().record.uploaded_bytes += 10;
    transfers.persist_all().await;
    transfers.persist_all().await;
    transfers
        .db
        .run_blocking(|conn| {
            let bytes: i64 = conn.query_row("SELECT uploaded_bytes FROM transfers", [], |row| row.get(0))?;
            let writes: i64 = conn.query_row("SELECT count(*) FROM changes", [], |row| row.get(0))?;
            assert_eq!((bytes, writes), (10, 1));
            Ok(())
        })
        .unwrap();
    transfers.session.stop().await;
}

#[tokio::test]
async fn batch_persist_saves_multiple_dirty_transfers_and_reloads_ordered_files() {
    use crate::transfers::FileRecord;

    let folder = tempfile::tempdir().unwrap();
    let transfers = setup(&folder).await;
    let first = transfers.add_torrent_bytes(EPISODE, None, Kind::Download, false).await.unwrap();
    let second_torrent = bytes::Bytes::from_static(
        b"d4:infod6:lengthi1e4:name10:second.mp412:piece lengthi16384e6:pieces20:11111111111111111111ee",
    );
    let second = transfers.add_torrent_bytes(second_torrent, None, Kind::Download, false).await.unwrap();

    {
        let mut entries = transfers.entries();
        let entry_a = entries.get_mut(&first.id).unwrap();
        entry_a.record.uploaded_bytes += 42;
        entry_a.files = vec![
            FileRecord { index: 2, name: "ep2.mkv".into(), size_bytes: 200, title_id: None },
            FileRecord { index: 0, name: "ep0.mkv".into(), size_bytes: 100, title_id: None },
        ];
        entries.get_mut(&second.id).unwrap().record.uploaded_bytes += 99;
    }

    transfers.persist_all().await;

    let loaded = transfers
        .db
        .run_blocking(|conn| crate::transfers::store::load(conn))
        .unwrap();
    assert_eq!(loaded.len(), 2);
    let (rec_a, files_a) = loaded.iter().find(|(record, _)| record.info_hash == first.id).unwrap();
    let (rec_b, files_b) = loaded.iter().find(|(record, _)| record.info_hash == second.id).unwrap();
    assert_eq!(rec_a.uploaded_bytes, 42);
    assert_eq!(rec_b.uploaded_bytes, 99);
    assert_eq!(files_a.iter().map(|file| file.index).collect::<Vec<_>>(), vec![0, 2]);
    assert_eq!(files_b.len(), 1);
    assert!(!transfers.entries()[&first.id].needs_save());
    assert!(!transfers.entries()[&second.id].needs_save());
    transfers.session.stop().await;
}
