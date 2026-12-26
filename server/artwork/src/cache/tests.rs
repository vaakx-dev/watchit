use std::time::Duration;

use axum::{Router, http::StatusCode, routing::get};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use super::*;
use crate::prefetch::Prefetch;

fn poster(width: u32) -> Vec<u8> {
    webp::Encoder::from_rgb(&vec![128; width as usize * 3], width, 1)
        .encode_lossless()
        .to_vec()
}

type Responses = mpsc::Receiver<oneshot::Sender<(StatusCode, Vec<u8>)>>;

async fn with_origin(test: impl AsyncFnOnce(Arc<Cache>, ImageKey, Responses)) {
    let (requests, pending) = mpsc::channel(2);
    let origin = Router::new().route(
        "/poster/small/{id}/img",
        get(move || {
            let requests = requests.clone();
            async move {
                let (send, receive) = oneshot::channel();
                requests.send(send).await.unwrap();
                let (status, bytes) = receive.await.unwrap();
                (status, [("content-type", "image/webp")], bytes)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = crate::tests::temp_dir("clear");
    let folder = dir.join("images");
    std::fs::create_dir(&folder).unwrap();
    let db = Db::open(&dir.join("cache.sqlite")).unwrap();
    let source = ImageKey::for_source("https://images.metahub.space/poster/small/tt1/img").unwrap();
    let key = source.0.clone();
    let settings = ImageSettings::default();
    let stale = poster(1);
    let size = stale.len() as i64;
    let now = now_ms();
    db.run_blocking(|conn| {
        records::create(conn)?;
        records::register(conn, &[source])?;
        records::stored(conn, &key, size, now - settings.lifetime_ms(key.jitter()) - 1, now)
    })
    .unwrap();
    let mut cache = Cache::new(db, folder, settings, size);
    cache.transport.origin = Some(listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, origin).await.unwrap() });
    let cache = Arc::new(cache);
    let path = cache.path(&key);
    std::fs::write(&path, stale).unwrap();
    timeout(Duration::from_secs(20), test(cache, key, pending)).await.unwrap();
    server.abort();
    let mut attempts = 0;
    while let Err(error) = std::fs::remove_dir_all(&dir) {
        assert!(cfg!(windows) && error.raw_os_error() == Some(32) && attempts < 20, "{error}");
        attempts += 1;
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn clear_between_lookup_and_request() {
    with_origin(async |cache, key, mut pending| {
        let generation = cache.generation.load(Ordering::Acquire);
        let (record, resident) = cache.lookup(&key).await.unwrap();
        assert!(resident);
        cache.clear().await.unwrap();
        let visible = cache.serve_or_fetch(&record, resident, generation);
        tokio::pin!(visible);
        tokio::select! {
            result = &mut visible => panic!("{result:?}"),
            response = pending.recv() => response.unwrap().send((StatusCode::OK,poster(2))).unwrap(),
        }
        assert!(!visible.await.unwrap().stale);
    })
    .await;
}

#[tokio::test]
async fn clear_detaches_a_running_refresh_without_losing_the_next_request() {
    with_origin(async |cache, key, mut pending| {
        let path = cache.path(&key);
        let size = path.metadata().unwrap().len();
        let mut fetched = cache.fetched.subscribe();
        assert!(cache.image(&key).await.unwrap().stale);
        let first = pending.recv().await.unwrap();
        let refresh = cache.requests.lock().unwrap()[&key].flight.clone();
        assert_eq!(cache.clear().await.unwrap(), size);
        assert!(!path.exists());
        let visible = cache.image(&key);
        tokio::pin!(visible);
        let next = tokio::select! {
            result = &mut visible => panic!("returned before fresh download: {result:?}"),
            request = pending.recv() => request.unwrap(),
        };
        first.send((StatusCode::OK, poster(2))).unwrap();
        assert_eq!(refresh.await.unwrap_err().message(), "Image cache cleared");
        assert!(cache.loading(&key));
        assert!(!path.exists());
        let (record, _) = cache.lookup(&key).await.unwrap();
        assert_eq!((record.fetched_at, record.bytes, record.failures), (None, 0, 0));
        assert!(fetched.try_recv().is_err());

        next.send((StatusCode::OK, poster(3))).unwrap();
        let fresh = visible.await.unwrap();
        assert!(!fresh.stale);
        assert_eq!(image::load_from_memory(&std::fs::read(&path).unwrap()).unwrap().width(), 3);
        assert_eq!(fetched.try_recv().unwrap().fetched_at, fresh.fetched_at);
        assert_eq!(cache.image(&key).await.unwrap().fetched_at, fresh.fetched_at);
    })
    .await;
}

#[tokio::test]
async fn full_cache_skips_speculation_and_does_not_record_capacity_as_origin_failure() {
    with_origin(async |cache, key, mut pending| {
        let limit = 256;
        cache.used.store(limit - 1, Ordering::Relaxed);
        assert!(cache.image(&key).await.unwrap().stale);
        let first = pending.recv().await.unwrap();
        let refresh = cache.requests.lock().unwrap()[&key].flight.clone();
        cache.settings.write().unwrap().image_limit_mb = limit as f64 / 1048576.0;
        let larger = webp::Encoder::from_rgb(&(0..90).map(|i| (i * 79) as u8).collect::<Vec<_>>(), 30, 1)
            .encode_lossless()
            .to_vec();
        first.send((StatusCode::OK, larger)).unwrap();
        assert!(refresh.await.unwrap_err().is_deferred());
        let record = cache.lookup(&key).await.unwrap().0;
        assert!(cache.image(&key).await.unwrap().stale);
        assert_eq!((record.retry_at, record.failures, record.error), (0, 0, None));
        assert!(!cache.loading(&key));
    })
    .await;
}

#[tokio::test]
async fn visible_and_promoted_origin_failures_back_off_once() {
    with_origin(async |cache, key, mut pending| {
        for promoted in [false, true] {
            cache.clear().await.unwrap();
            if promoted {
                drop(cache.request(&key, Priority::Prefetch).unwrap());
            }
            let flight = cache.request(&key, Priority::Visible).unwrap();
            pending.recv().await.unwrap().send((StatusCode::NOT_FOUND, vec![])).unwrap();
            assert!(flight.await.unwrap_err().permanent());
            let record = cache.lookup(&key).await.unwrap().0;
            assert_eq!(record.failures, 1);
            assert!(record.retry_at > now_ms());
            tokio::select! {
                result = cache.image(&key) => assert_eq!(result.unwrap_err().retry_at(),record.retry_at),
                _ = pending.recv() => panic!("retried before the backoff elapsed"),
            }
            assert_eq!(cache.lookup(&key).await.unwrap().0.failures, 1);
        }
    })
    .await;
}

#[tokio::test]
async fn clear_does_not_report_a_prefetch_error() {
    with_origin(async |cache, key, mut pending| {
        let prefetch = Arc::new(Prefetch::new(cache.clone(), cache.db.clone()));
        prefetch.prioritise([key.clone()]);
        let (stop, stopped) = oneshot::channel();
        let runner = tokio::spawn(prefetch.clone().run(async move {
            let _ = stopped.await;
        }));
        let response = pending.recv().await.unwrap();
        cache.clear().await.unwrap();
        cache.settings.write().unwrap().image_limit_mb = 0.0;
        response.send((StatusCode::NOT_FOUND, vec![])).unwrap();
        while prefetch.running(&key) {
            tokio::task::yield_now().await;
        }
        stop.send(()).unwrap();
        runner.await.unwrap();
        assert_eq!(prefetch.overview().error, None);
    })
    .await;
}

#[tokio::test]
async fn corrupted_same_size_cached_file_triggers_refetch() {
    with_origin(async |cache, key, mut pending| {
        let path = cache.path(&key);
        let original = std::fs::read(&path).unwrap();
        let now = now_ms();
        let size = original.len() as i64;
        cache
            .db
            .run({
                let key = key.clone();
                move |conn| records::stored(conn, &key, size, now, now)
            })
            .await
            .unwrap();
        std::fs::write(&path, vec![b'X'; original.len()]).unwrap();
        let (_, resident) = cache.lookup(&key).await.unwrap();
        assert!(!resident);

        let visible = cache.image(&key);
        tokio::pin!(visible);
        tokio::select! {
            result = &mut visible => panic!("served corrupted file without refetch: {result:?}"),
            request = pending.recv() => request.unwrap().send((StatusCode::OK, poster(4))).unwrap(),
        }
        let fresh = visible.await.unwrap();
        assert!(!fresh.stale);
        assert_eq!(image::load_from_memory(&std::fs::read(&path).unwrap()).unwrap().width(), 4);
    })
    .await;
}

#[tokio::test]
async fn clear_handles_stray_non_regular_entry_and_clears_records() {
    with_origin(async |cache, key, _pending| {
        let stray_key = ImageKey::for_source("https://images.metahub.space/poster/small/tt999/img").unwrap().0;
        let stray_dir = cache.path(&stray_key);
        std::fs::create_dir(&stray_dir).unwrap();

        cache.clear().await.unwrap();

        assert!(!stray_dir.exists());
        assert!(!cache.path(&key).exists());
        let (record, resident) = cache.lookup(&key).await.unwrap();
        assert!(!resident);
        assert_eq!((record.fetched_at, record.bytes), (None, 0));
    })
    .await;
}
