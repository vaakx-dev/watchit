use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::{Transfers, store};
use crate::engine::Handle;
use crate::locations::LibraryLink;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PendingDeletion {
    pub path: PathBuf,
    pub stop_dir: PathBuf,
}

pub(super) fn collect_targets(handle: Option<&Handle>, library: &[LibraryLink], download_dir: &Path) -> Vec<PendingDeletion> {
    let mut targets = BTreeSet::new();
    let stop_dir = download_dir.to_path_buf();
    if let Some(handle) = handle {
        let output = handle.output_folder();
        let files = handle
            .with_metadata(|metadata| {
                metadata
                    .file_infos
                    .iter()
                    .map(|info| output.join(&info.relative_filename))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if files.is_empty() && output != download_dir {
            targets.insert(PendingDeletion {
                path: output.to_path_buf(),
                stop_dir: stop_dir.clone(),
            });
        } else {
            for path in files {
                targets.insert(PendingDeletion {
                    path,
                    stop_dir: stop_dir.clone(),
                });
            }
        }
    }
    for link in library {
        targets.insert(PendingDeletion {
            path: link.path.clone(),
            stop_dir: stop_dir.clone(),
        });
    }
    targets.into_iter().collect()
}

pub(super) fn try_remove_targets(targets: Vec<PendingDeletion>) -> Vec<PendingDeletion> {
    let mut remaining = Vec::new();
    for target in targets {
        match std::fs::symlink_metadata(&target.path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                prune_empty_parents(&target.path, &target.stop_dir);
            }
            Ok(metadata) => {
                let result = if metadata.is_dir() {
                    std::fs::remove_dir_all(&target.path)
                } else {
                    std::fs::remove_file(&target.path)
                };
                match result {
                    Ok(()) => prune_empty_parents(&target.path, &target.stop_dir),
                    Err(error) if error.kind() == ErrorKind::NotFound => {
                        prune_empty_parents(&target.path, &target.stop_dir);
                    }
                    Err(_) => remaining.push(target),
                }
            }
            Err(_) => remaining.push(target),
        }
    }
    remaining
}

fn prune_empty_parents(path: &Path, stop_dir: &Path) {
    let mut current = path.parent();
    while let Some(dir) = current {
        if dir == stop_dir || !dir.starts_with(stop_dir) {
            break;
        }
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        current = dir.parent();
    }
}

impl Transfers {
    pub(super) async fn cleanup_or_defer(&self, targets: Vec<PendingDeletion>) {
        if targets.is_empty() {
            return;
        }
        let Ok(remaining) = tokio::task::spawn_blocking(move || try_remove_targets(targets)).await else {
            return;
        };
        if remaining.is_empty() {
            return;
        }
        tracing::warn!(count = remaining.len(), "deferred cleanup for locked files");
        {
            let mut pending = self.pending_deletions.lock().expect("pending deletions lock");
            for item in &remaining {
                pending.insert(item.clone());
            }
        }
        if let Err(error) = self.db.run(move |conn| store::add_pending_deletions(conn, &remaining)).await {
            tracing::warn!(%error, "could not persist deferred file deletions");
        }
    }

    pub(super) async fn load_pending_deletions(&self) {
        let loaded = match self.db.run(|conn| store::load_pending_deletions(conn)).await {
            Ok(items) => items,
            Err(error) => {
                tracing::warn!(%error, "could not load deferred file deletions");
                return;
            }
        };
        if loaded.is_empty() {
            return;
        }
        {
            let mut pending = self.pending_deletions.lock().expect("pending deletions lock");
            pending.extend(loaded);
        }
        self.sweep_pending_deletions().await;
    }

    pub(super) async fn sweep_pending_deletions(&self) {
        let snapshot: Vec<PendingDeletion> = {
            let pending = self.pending_deletions.lock().expect("pending deletions lock");
            if pending.is_empty() {
                return;
            }
            pending.iter().cloned().collect()
        };
        let attempted = snapshot.clone();
        let Ok(remaining) = tokio::task::spawn_blocking(move || try_remove_targets(attempted)).await else {
            return;
        };
        let remaining_set: BTreeSet<PendingDeletion> = remaining.into_iter().collect();
        let removed: Vec<PendingDeletion> = snapshot
            .into_iter()
            .filter(|item| !remaining_set.contains(item))
            .collect();
        if removed.is_empty() {
            return;
        }
        {
            let mut pending = self.pending_deletions.lock().expect("pending deletions lock");
            for item in &removed {
                pending.remove(item);
            }
        }
        if let Err(error) = self.db.run(move |conn| store::remove_pending_deletions(conn, &removed)).await {
            tracing::warn!(%error, "could not clear completed deferred file deletions");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("watchit-cleanup-{label}-{}-{unique}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn deferred_deletion_persists_and_cleans_up_once_unlocked() {
        let root = TempDir::new("locked");
        let torrent_dir = root.0.join("0123456789abcdef0123456789abcdef01234567");
        std::fs::create_dir_all(&torrent_dir).unwrap();
        let media_file = torrent_dir.join("movie.mkv");
        std::fs::write(&media_file, b"video").unwrap();

        let target = PendingDeletion {
            path: media_file.clone(),
            stop_dir: root.0.clone(),
        };

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&media_file).unwrap();
            let remaining = try_remove_targets(vec![target.clone()]);
            assert_eq!(remaining, vec![target.clone()]);
            assert!(media_file.exists());
            drop(lock);
        }

        let conn = rusqlite::Connection::open_in_memory().unwrap();
        store::create_tables(&conn).unwrap();
        store::add_pending_deletions(&conn, std::slice::from_ref(&target)).unwrap();
        let loaded = store::load_pending_deletions(&conn).unwrap();
        assert_eq!(loaded, vec![target.clone()]);

        let after_unlock = try_remove_targets(loaded);
        assert!(after_unlock.is_empty());
        assert!(!media_file.exists());
        assert!(!torrent_dir.exists());
        assert!(root.0.exists());

        store::remove_pending_deletions(&conn, std::slice::from_ref(&target)).unwrap();
        assert!(store::load_pending_deletions(&conn).unwrap().is_empty());
    }
}
