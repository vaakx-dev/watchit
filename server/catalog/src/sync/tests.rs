use crate::cinemeta::source::SourceQuery;
use crate::clock::{DAY_MS, now_ms};
use crate::model::CatalogKind;
use crate::sync::jobs::{Job, Priority, Queue, Work};

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

fn discovery(kind: CatalogKind) -> Job {
    Job::new(
        format!("discover:{}", kind.as_str()),
        Work::Catalog {
            query: SourceQuery {
                kind,
                query: String::new(),
                genre: String::new(),
            },
            discovery: true,
            previous: Vec::new(),
            details: Default::default(),
            has_next: false,
        },
    )
}

fn title_job(id: &str) -> Job {
    Job::new(
        format!("title:{id}"),
        Work::Title {
            id: id.to_owned(),
            kind: None,
        },
    )
}

#[test]
fn queue_prioritises_visible_over_backfill_over_crawl_and_respects_pause() {
    let now = now_ms();
    let metadata_ms = DAY_MS;
    let mut queue = Queue::default();

    queue.ensure(discovery(CatalogKind::Movie), Priority::Crawl, metadata_ms);
    queue.ensure(title_job("tt1"), Priority::Backfill, metadata_ms);
    queue.ensure(title_job("tt2"), Priority::Visible, metadata_ms);

    assert_eq!(queue.next(now, metadata_ms).map(|job| job.key.as_str()), Some("title:tt2"));

    queue.active.insert("title:tt2".into());
    assert_eq!(queue.next(now, metadata_ms).map(|job| job.key.as_str()), Some("title:tt1"));

    queue.active.insert("title:tt1".into());
    assert_eq!(queue.next(now, metadata_ms).map(|job| job.key.as_str()), Some("discover:movie"));

    queue.next_retry_at = Some(now + 60_000);
    assert!(queue.paused(now));
    assert!(queue.next(now, metadata_ms).is_none());

    queue.active.remove("title:tt1");
    assert_eq!(queue.next(now, metadata_ms).map(|job| job.key.as_str()), Some("title:tt1"));
}

#[test]
fn ensure_promotes_priority_and_requeues_completed_detail_jobs() {
    let metadata_ms = DAY_MS;
    let mut queue = Queue::default();

    let created = queue.ensure(discovery(CatalogKind::Anime), Priority::Crawl, metadata_ms);
    assert!(created.is_some());
    assert!(queue.ensure(discovery(CatalogKind::Anime), Priority::Crawl, metadata_ms).is_none());

    let promoted = queue.ensure(discovery(CatalogKind::Anime), Priority::Visible, metadata_ms).unwrap();
    assert_eq!(promoted.priority, Priority::Visible);

    let mut detail = title_job("tt9");
    detail.complete = true;
    detail.page = 3;
    detail.error = Some("transient".into());
    detail.retry_at = now_ms() + 10_000;
    queue.insert(detail);

    let refreshed = queue.ensure(title_job("tt9"), Priority::Backfill, metadata_ms).unwrap();
    assert!(!refreshed.complete);
    assert_eq!(refreshed.page, 1);
    assert_eq!(refreshed.retry_at, 0);
    assert_eq!(refreshed.error, None);
}

#[test]
fn status_and_group_status_track_enabled_pending_running_and_errors() {
    let now = now_ms();
    let metadata_ms = DAY_MS;
    let mut queue = Queue::default();

    let mut trending_movie = Job::new(
        "trending:movie".into(),
        Work::Trending {
            kind: CatalogKind::Movie,
            ids: Vec::new(),
        },
    );
    trending_movie.complete = true;
    trending_movie.updated_at = now;
    queue.insert(trending_movie);

    let trending_series = Job::new(
        "trending:series".into(),
        Work::Trending {
            kind: CatalogKind::Series,
            ids: Vec::new(),
        },
    );
    queue.insert(trending_series);
    queue.active.insert("trending:series".into());

    let disabled = queue.status(None, false, 42, metadata_ms);
    assert!(!disabled.enabled);
    assert!(!disabled.pending);
    assert!(!disabled.running);
    assert_eq!(disabled.imported, 42);

    let movie_only = queue.group_status(&["trending:movie".into()], true, 42, metadata_ms);
    assert!(!movie_only.pending);
    assert!(!movie_only.running);

    let both = queue.group_status(&["trending:movie".into(), "trending:series".into()], true, 42, metadata_ms);
    assert!(both.pending);
    assert!(both.running);
}

#[test]
fn seeded_sync_queue_state_machine_invariants() {
    let mut rng = Rng(0xC0DE_5EED_CAFE_BABE);
    let metadata_ms = DAY_MS;
    let mut queue = Queue::default();
    let keys = ["tt1", "tt2", "tt3", "tt4", "tt5"];

    for step in 0..200 {
        let now = now_ms() + step * 500;
        match rng.below(5) {
            0 => {
                let id = keys[rng.below(keys.len())];
                let priority = match rng.below(3) {
                    0 => Priority::Crawl,
                    1 => Priority::Backfill,
                    _ => Priority::Visible,
                };
                queue.ensure(title_job(id), priority, metadata_ms);
            }
            1 => {
                if let Some(next) = queue.next(now, metadata_ms) {
                    let key = next.key.clone();
                    assert!(!queue.active.contains(&key));
                    assert!(next.retry_at <= now);
                    assert!(next.pending(now, metadata_ms));
                    queue.active.insert(key);
                }
            }
            2 => {
                if let Some(key) = queue.active.iter().next().cloned() {
                    queue.active.remove(&key);
                    if let Some(mut job) = queue.take(&key) {
                        if rng.below(2) == 0 {
                            job.complete = true;
                            job.updated_at = now;
                            job.error = None;
                            job.retry_at = 0;
                        } else {
                            job.error = Some("upstream".into());
                            job.retry_at = now + 5_000;
                        }
                        if !job.finished_detail() {
                            queue.insert(job);
                        }
                    }
                }
            }
            3 => {
                queue.next_retry_at = (rng.below(2) == 0).then_some(now + 10_000);
            }
            _ => {
                let status = queue.status(None, true, 10, metadata_ms);
                assert_eq!(status.running, !queue.active.is_empty());
                let off = queue.status(None, false, 10, metadata_ms);
                assert!(!off.pending && !off.running);
            }
        }
        assert!(queue.wait(now, metadata_ms) > 0);
    }
}
