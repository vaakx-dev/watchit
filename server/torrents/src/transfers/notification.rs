use std::sync::Arc;

use tokio::sync::{broadcast, mpsc};

use super::control::Change;
use super::model::{Kind, State, Transfer};
use super::snapshot::snapshot;
use super::{Entry, TransferEvent, Transfers};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DownloadAction {
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadStatus {
    pub count: usize,
    pub name: Option<String>,
    pub percent: Option<u8>,
    pub bytes_per_second: u64,
    pub eta_seconds: Option<u64>,
    pub paused: bool,
}

fn status(items: &[Transfer], paused: bool) -> Option<DownloadStatus> {
    let first = items.first()?;
    let total: u128 = items.iter().map(|item| u128::from(item.size_bytes)).sum();
    let done: u128 = items.iter().map(|item| u128::from(item.downloaded_bytes.min(item.size_bytes))).sum();
    Some(DownloadStatus {
        count: items.len(),
        name: (items.len() == 1).then(|| first.name.clone()),
        percent: (total > 0).then(|| ((done * 100 + total / 2) / total) as u8),
        bytes_per_second: items.iter().map(|item| item.download_bps).sum(),
        eta_seconds: items.iter().filter_map(|item| item.eta_seconds).max(),
        paused,
    })
}

fn active(state: State) -> bool {
    matches!(state, State::Downloading | State::Metadata | State::Verifying)
}

fn eligible(entry: &Entry, action: DownloadAction) -> bool {
    if entry.record.kind != Kind::Download {
        return false;
    }
    if entry.record.paused {
        return entry.notification_paused && action == DownloadAction::Resume && snapshot(entry).state == State::Paused;
    }
    action != DownloadAction::Resume && active(snapshot(entry).state)
}

impl Transfers {
    fn download_status(&self) -> Option<DownloadStatus> {
        let mut running = Vec::new();
        let mut paused = Vec::new();
        for entry in self.entries().values().filter(|entry| entry.record.kind == Kind::Download) {
            let item = snapshot(entry);
            if active(item.state) {
                running.push(item);
            } else if entry.notification_paused && item.state == State::Paused {
                paused.push(item);
            }
        }
        status(&running, false).or_else(|| status(&paused, true))
    }

    async fn download_action(self: &Arc<Self>, action: DownloadAction) {
        let targets: Vec<_> = {
            let mut entries = self.entries();
            if action == DownloadAction::Stop {
                for entry in entries.values_mut() {
                    entry.notification_paused = false;
                }
            }
            entries
                .iter()
                .filter(|(_, entry)| eligible(entry, action))
                .map(|(hash, entry)| (hash.clone(), entry.identity.clone()))
                .collect()
        };
        for (hash, identity) in targets {
            let _mutation = self.mutation(&hash).await;
            let current = self.entries().get(&hash).is_some_and(|entry| {
                Arc::ptr_eq(&entry.identity, &identity) && eligible(entry, action)
            });
            if !current {
                continue;
            }
            let change = Change {
                paused: Some(action != DownloadAction::Resume),
                kind: None,
                queue_position: None,
                notify_when_ready: None,
            };
            if let Err(error) = self.change_locked(hash, change, Some(action)).await {
                tracing::warn!(%error, "could not update background download");
            }
        }
    }

    pub(crate) async fn monitor_downloads(
        self: &Arc<Self>,
        mut actions: mpsc::UnboundedReceiver<DownloadAction>,
        mut publish: impl FnMut(Option<DownloadStatus>) + Send,
    ) {
        let mut events = self.subscribe();
        let mut previous = self.download_status();
        if previous.is_some() {
            publish(previous.clone());
        }
        loop {
            tokio::select! {
                action = actions.recv() => match action {
                    Some(action) => self.download_action(action).await,
                    None => break,
                },
                event = events.recv() => match event {
                    Err(broadcast::error::RecvError::Closed) => break,
                    Ok(TransferEvent::Speed(_) | TransferEvent::Ready(_)) => continue,
                    _ => while events.try_recv().is_ok() {},
                },
            }
            let current = self.download_status();
            if current != previous {
                publish(current.clone());
                previous = current;
            }
        }
    }
}
