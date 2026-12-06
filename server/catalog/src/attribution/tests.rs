use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::{MAX_PENDING_IDS, Pending};
use crate::attribution::files::prune;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("watchit-attribution-{name}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn pending_queue_deduplicates_and_bounds_capacity() {
    let mut pending = Pending::default();
    assert!(pending.push(vec!["a".into(), "b".into(), "a".into()]));
    assert!(!pending.push(vec!["a".into(), "b".into()]));
    assert_eq!(pending.drain(), vec!["a".to_owned(), "b".to_owned()]);

    let overflow: Vec<String> = (0..MAX_PENDING_IDS + 25).map(|index| format!("tt{index}")).collect();
    assert!(pending.push(overflow));
    let drained = pending.drain();
    assert_eq!(drained.len(), MAX_PENDING_IDS);
    assert_eq!(drained.first().map(String::as_str), Some("tt25"));
    assert_eq!(drained.last().map(String::as_str), Some(format!("tt{}", MAX_PENDING_IDS + 24).as_str()));
}

#[test]
fn prune_bounds_json_files_and_keeps_non_json_untouched() {
    let dir = temp_dir("prune");
    let readme = dir.join("README.md");
    std::fs::write(&readme, b"keep").unwrap();

    for index in 0..15 {
        let path = dir.join(format!("item-{index:02}.json"));
        std::fs::write(&path, b"{}").unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }

    let removed = prune(&dir, 10).unwrap();
    assert_eq!(removed, 6);
    assert!(readme.exists());

    let remaining = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .count();
    assert_eq!(remaining, 9);

    let _ = std::fs::remove_dir_all(&dir);
}
