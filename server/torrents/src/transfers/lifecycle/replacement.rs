use std::sync::Arc;

use bytes::Bytes;

use super::{Kind, Transfers, engine, restore::open};
use crate::transfers::model::Transfer;

const TITLE: &str = "tt9999999";

async fn upload(transfers: &Arc<Transfers>, digest: &[u8; 20], content: Option<u8>) -> Transfer {
    let mut raw = b"d4:infod6:lengthi1e4:name8:clip.mp412:piece lengthi16384e6:pieces20:".to_vec();
    raw.extend_from_slice(digest);
    raw.extend_from_slice(b"ee");
    let bytes = Bytes::from(raw);
    let (hash, _) = engine::parse_torrent_bytes(&transfers.session, bytes.clone()).await.unwrap();
    if let Some(value) = content {
        let folder = transfers.settings().torrents_folder().join(&hash);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("clip.mp4"), [value]).unwrap();
    }
    transfers
        .add_torrent_bytes(bytes, Some(TITLE.to_owned()), Kind::Download, false)
        .await
        .unwrap();
    transfers.ready_handle(&hash).await.unwrap().wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    transfers.transfer(&hash).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_verified_content_can_replace_a_download_after_reload() {
    let folder = tempfile::tempdir().unwrap();
    let transfers = open(&folder).await;
    let first = upload(
        &transfers,
        b"\x86\xf7\xe4\x37\xfa\xa5\xa7\xfc\xe1\x5d\x1d\xdc\xb9\xea\xea\xea\x37\x76\x67\xb8",
        Some(b'a'),
    )
    .await;
    let pending = upload(&transfers, b"abcdefghijklmnopqrst", None).await;
    let original = transfers.replacement_origin(Some(&first.id), TITLE).unwrap();
    transfers.register_replacement(original, std::slice::from_ref(&pending)).await.unwrap();
    transfers.finish_replacements().await;
    assert_eq!(transfers.transfer(&first.id).unwrap().progress, 1.0);
    transfers.remove(&pending.id, true).await.unwrap();
    let next = upload(
        &transfers,
        b"\xe9\xd7\x1f\x5e\xe7\xc9\x2d\x6d\xc9\xe9\x2f\xfd\xad\x17\xb8\xbd\x49\x41\x8f\x98",
        Some(b'b'),
    )
    .await;
    let original = transfers.replacement_origin(Some(&first.id), TITLE).unwrap();
    transfers.register_replacement(original, std::slice::from_ref(&next)).await.unwrap();
    transfers.session.stop().await;
    drop(transfers);
    let transfers = open(&folder).await;
    transfers.ready_handle(&next.id).await.unwrap().wait_until_initialized().await.unwrap();
    transfers.refresh_engine().await;
    transfers.finish_replacements().await;
    assert!(transfers.transfer(&first.id).is_none());
    let path = transfers.ready_handle(&next.id).await.unwrap().output_folder().join("clip.mp4");
    assert_eq!(std::fs::read(path).unwrap(), b"b");
    transfers.session.stop().await;
}
