#[cfg(test)]
mod tests;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use bytes::Bytes;
use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, TrackerHandoff};
use serde::{Deserialize, Serialize};

use super::magnet::magnet;
use super::{FALLBACK_TRACKERS, Handle};

pub const METADATA_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct Discovery {
    pub fallback_trackers: Vec<String>,
    pub metadata_timeout: Duration,
}

impl Discovery {
    pub fn for_session(session: &Session) -> Self {
        let fallback_trackers = if session.listen_addr().is_some() {
            FALLBACK_TRACKERS.iter().map(|url| (*url).to_owned()).collect()
        } else {
            Vec::new()
        };
        Self {
            fallback_trackers,
            metadata_timeout: METADATA_TIMEOUT,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MetadataFile {
    pub index: usize,
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub enum Trackers {
    Magnet(Vec<String>),
    Public(Vec<String>),
    Private,
    #[serde(untagged)]
    Legacy(Vec<String>),
}

fn merge_trackers(target: &mut Vec<String>, extra: impl IntoIterator<Item = String>) -> bool {
    let mut changed = false;
    for tracker in extra {
        if !tracker.is_empty() && !target.iter().any(|existing| existing == &tracker) {
            target.push(tracker);
            changed = true;
        }
    }
    changed
}

impl Trackers {
    pub fn update(&mut self, incoming: Self) -> bool {
        match (&mut *self, incoming) {
            (Self::Private, _) => false,
            (_, Self::Private) => {
                *self = Self::Private;
                true
            }
            (Self::Public(current), Self::Public(trackers)) => merge_trackers(current, trackers),
            (Self::Magnet(current), Self::Public(trackers)) if current.is_empty() => {
                *self = Self::Public(trackers);
                true
            }
            (Self::Legacy(_), Self::Public(trackers)) => {
                *self = Self::Public(trackers);
                true
            }
            (Self::Magnet(current), Self::Magnet(trackers)) => merge_trackers(current, trackers),
            _ => false,
        }
    }

    pub fn remember_public_sources(&mut self, handle: &Handle, fallback_trackers: &[String]) {
        let Self::Public(sources) = self else { return };
        for tracker in &handle.shared().trackers {
            let url = tracker.as_str();
            if !FALLBACK_TRACKERS.contains(&url)
                && !fallback_trackers.iter().any(|fallback| fallback == url)
                && !sources.iter().any(|source| source == url)
            {
                sources.push(url.to_owned());
            }
        }
    }
}

fn public_sources(fallback_trackers: &[String], mut sources: Vec<String>) -> Vec<String> {
    merge_trackers(&mut sources, fallback_trackers.iter().cloned());
    sources
}

pub struct Metadata {
    private: bool,
    pub name: String,
    pub files: Vec<MetadataFile>,
    torrent_bytes: Bytes,
    seen_peers: Vec<SocketAddr>,
}

pub struct AddRequest {
    pub output_folder: PathBuf,
    pub only_files: Vec<usize>,
    pub paused: bool,
    pub trackers: Trackers,
    pub tracker_handoff: Option<TrackerHandoff>,
}

async fn list_torrent(session: &Arc<Session>, source: AddTorrent<'_>, tracker_handoff: Option<TrackerHandoff>) -> anyhow::Result<(String, Metadata)> {
    let options = AddTorrentOptions {
        list_only: true,
        tracker_handoff,
        ..Default::default()
    };
    let response = session.add_torrent(source, Some(options)).await?;
    let AddTorrentResponse::ListOnly(listed) = response else {
        anyhow::bail!("torrent metadata was not listed");
    };
    let info_hash = listed.info_hash.as_string().to_ascii_lowercase();
    let files = listed
        .info
        .iter_file_details()
        .enumerate()
        .filter(|(_, details)| !details.attrs().padding)
        .map(|(index, details)| MetadataFile {
            index,
            path: details.filename.to_vec().join("/"),
            size_bytes: details.len,
        })
        .collect();
    let name = listed.info.name().map(|name| name.into_owned()).unwrap_or_else(|| info_hash.clone());
    Ok((
        info_hash,
        Metadata {
            private: listed.info.info().private,
            name,
            files,
            torrent_bytes: listed.torrent_bytes,
            seen_peers: listed.seen_peers,
        },
    ))
}

pub async fn parse_torrent_bytes(session: &Arc<Session>, raw: Bytes) -> anyhow::Result<(String, Metadata)> {
    list_torrent(session, AddTorrent::from_bytes(raw), None).await
}

pub async fn cached_metadata(session: &Arc<Session>, folder: &Path, hash: &str) -> anyhow::Result<Metadata> {
    let raw = tokio::fs::read(folder.join(format!("{hash}.torrent"))).await?;
    let (actual, metadata) = parse_torrent_bytes(session, raw.into()).await?;
    anyhow::ensure!(actual == hash, "Cached metadata belongs to another torrent.");
    Ok(metadata)
}

pub async fn resolve(
    session: &Arc<Session>,
    info_hash: &str,
    trackers: &Trackers,
    fallback_trackers: &[String],
    handoff: TrackerHandoff,
) -> anyhow::Result<Metadata> {
    let sources = match trackers {
        Trackers::Magnet(sources) => sources.clone(),
        Trackers::Public(sources) => public_sources(fallback_trackers, sources.clone()),
        Trackers::Private | Trackers::Legacy(_) => anyhow::bail!("Missing torrent metadata. Add the original .torrent file again."),
    };
    let (_, metadata) = list_torrent(session, AddTorrent::from_url(magnet(info_hash, &sources)), Some(handoff))
        .await
        .map_err(|error| {
            let message = format!("{error:#}");
            if message.contains("no known way to resolve peers") {
                anyhow::anyhow!("Could not fetch torrent details because no trackers or peer discovery are available.")
            } else {
                error
            }
        })?;
    Ok(metadata)
}

impl Metadata {
    pub fn verify(&self, trackers: &mut Trackers) {
        if self.private {
            *trackers = Trackers::Private;
        } else if let Trackers::Legacy(sources) | Trackers::Magnet(sources) = trackers {
            *trackers = Trackers::Public(std::mem::take(sources));
        }
    }

    pub fn trackers(&self, sources: Vec<String>) -> Trackers {
        if self.private { Trackers::Private } else { Trackers::Public(sources) }
    }

    pub fn of(handle: &Handle) -> anyhow::Result<Self> {
        let (torrent_bytes, private) = handle.with_metadata(|metadata| (metadata.torrent_bytes.clone(), metadata.info.info().private))?;
        let name = handle.name().unwrap_or_else(|| handle.info_hash().as_string());
        Ok(Self {
            private,
            name,
            files: files_of(handle)?,
            torrent_bytes,
            seen_peers: Vec::new(),
        })
    }
}

pub async fn add_resolved(
    session: &Arc<Session>,
    metadata: &Metadata,
    request: AddRequest,
    fallback_trackers: &[String],
) -> anyhow::Result<Handle> {
    let options = AddTorrentOptions {
        paused: request.paused,
        only_files: Some(request.only_files),
        overwrite: true,
        output_folder: Some(request.output_folder.to_str().context("download folder is not valid unicode")?.to_owned()),
        initial_peers: (!metadata.private).then(|| metadata.seen_peers.clone()),
        tracker_handoff: request.tracker_handoff,
        trackers: match request.trackers {
            Trackers::Public(sources) if !metadata.private => Some(public_sources(fallback_trackers, sources)),
            _ => None,
        },
        ..Default::default()
    };
    let response = session
        .add_torrent(AddTorrent::from_bytes(metadata.torrent_bytes.clone()), Some(options))
        .await?;
    response.into_handle().context("torrent was not added")
}

pub fn files_of(handle: &Handle) -> anyhow::Result<Vec<MetadataFile>> {
    handle.with_metadata(|metadata| {
        metadata
            .file_infos
            .iter()
            .enumerate()
            .filter(|(_, info)| !info.attrs.padding)
            .map(|(index, info)| MetadataFile {
                index,
                path: info
                    .relative_filename
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
                size_bytes: info.len,
            })
            .collect()
    })
}
