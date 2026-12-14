use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures::StreamExt;
use reqwest::header::AUTHORIZATION;
use serde::{Deserialize, Serialize};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::sync::Notify;
use watchit_core::{AppError, AppResult, Background, Context, Db};

use crate::media::{
    self, DownloadState, PcDownloadProgress, PcDownloadsResponse, PcMediaItem, PcMediaResponse,
    sanitize_filename,
};
use crate::pairing::{self, PairingInfo, PairingPayload, PingResponse, normalize_base_url};
use crate::state;
use crate::store::{self, PairedDevice, SyncPeer, Transport};
use crate::transport::{self, ExchangeRequest, ExchangeResponse};

const BACKGROUND_SYNC_INTERVAL: Duration = Duration::from_secs(5 * 60);
const MEDIA_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct SyncRuntime {
    syncing: bool,
    last_error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyncStatus {
    pub paired: bool,
    pub peer_name: Option<String>,
    pub transport: Transport,
    pub active_url: Option<String>,
    pub lan_urls: Vec<String>,
    pub tailscale_url: Option<String>,
    pub prefer_pc_on_lan: bool,
    pub last_synced_at: Option<i64>,
    pub syncing: bool,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PairRequest {
    pub pairing_code: Option<String>,
    pub peer_id: Option<String>,
    pub name: Option<String>,
    pub token: Option<String>,
    pub lan_urls: Option<Vec<String>>,
    pub tailscale_url: Option<String>,
    pub prefer_pc_on_lan: Option<bool>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SyncConfigPatch {
    pub prefer_pc_on_lan: Option<bool>,
    pub lan_urls: Option<Vec<String>>,
    pub tailscale_url: Option<Option<String>>,
}

#[derive(Clone)]
pub struct SyncService {
    db: Db,
    listen: SocketAddr,
    offline_dir: PathBuf,
    http: reqwest::Client,
    runtime: Arc<Mutex<SyncRuntime>>,
    downloads: Arc<Mutex<HashMap<String, PcDownloadProgress>>>,
    download_cancels: Arc<Mutex<HashMap<String, tokio::sync::watch::Sender<bool>>>>,
    download_updates: tokio::sync::watch::Sender<u64>,
    notify: Arc<Notify>,
    background: Background,
}

fn clean_urls(urls: Vec<String>) -> Vec<String> {
    let mut cleaned = Vec::new();
    for raw in urls {
        if let Some(url) = normalize_base_url(&raw)
            && !cleaned.contains(&url)
        {
            cleaned.push(url);
        }
    }
    cleaned
}

fn build_peer_from_request(request: PairRequest) -> AppResult<SyncPeer> {
    if let Some(code) = request.pairing_code.as_deref().filter(|code| !code.trim().is_empty()) {
        let payload = PairingPayload::decode(code)?;
        return Ok(SyncPeer {
            peer_id: payload.id,
            name: payload.name,
            token: payload.token,
            lan_urls: clean_urls(payload.lan),
            tailscale_url: payload.ts.as_deref().and_then(normalize_base_url),
            prefer_pc_on_lan: request.prefer_pc_on_lan.unwrap_or(true),
            last_synced_at: None,
            active_transport: Transport::Offline,
            active_url: None,
        });
    }
    let token = request
        .token
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::bad_request("Pairing code or token is required."))?;
    let lan_urls = clean_urls(request.lan_urls.unwrap_or_default());
    let tailscale_url = request.tailscale_url.as_deref().and_then(normalize_base_url);
    if lan_urls.is_empty() && tailscale_url.is_none() {
        return Err(AppError::bad_request("At least one LAN or Tailscale URL is required."));
    }
    let name = request
        .name
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Watchit PC".to_owned());
    let peer_id = request
        .peer_id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| format!("pc-{}", &store::hash_token(&token)[..12]));
    Ok(SyncPeer {
        peer_id,
        name,
        token,
        lan_urls,
        tailscale_url,
        prefer_pc_on_lan: request.prefer_pc_on_lan.unwrap_or(true),
        last_synced_at: None,
        active_transport: Transport::Offline,
        active_url: None,
    })
}

impl SyncService {
    pub fn open(context: &Context, listen: SocketAddr) -> AppResult<Self> {
        context.db.run_blocking(|conn| {
            store::create_tables(conn)?;
            store::ensure_device(conn)?;
            Ok(())
        })?;
        let offline_dir = context.paths.folder("offline_media")?;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .map_err(AppError::internal)?;
        let service = Self {
            db: context.db.clone(),
            listen,
            offline_dir,
            http,
            runtime: Arc::new(Mutex::new(SyncRuntime::default())),
            downloads: Arc::new(Mutex::new(HashMap::new())),
            download_cancels: Arc::new(Mutex::new(HashMap::new())),
            download_updates: tokio::sync::watch::channel(0).0,
            notify: Arc::new(Notify::new()),
            background: context.background.clone(),
        };
        service.spawn_background_loop();
        Ok(service)
    }

    fn spawn_background_loop(&self) {
        let service = self.clone();
        let stopping = self.background.stopping();
        self.background.spawn(async move {
            let mut stopping = std::pin::pin!(stopping);
            let mut interval = tokio::time::interval(BACKGROUND_SYNC_INTERVAL);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            interval.tick().await;
            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        let _ = service.sync_if_paired().await;
                    }
                    _ = service.notify.notified() => {
                        let _ = service.sync_if_paired().await;
                    }
                    () = &mut stopping => {
                        return;
                    }
                }
            }
        });
    }

    async fn sync_if_paired(&self) -> AppResult<()> {
        let peer = self.db.run(|conn| store::load_peer(conn)).await?;
        if peer.is_some() {
            let _ = self.sync_now().await;
        }
        Ok(())
    }

    pub fn trigger_background_sync(&self) {
        self.notify.notify_one();
    }

    pub async fn pairing_info(&self) -> AppResult<PairingInfo> {
        pairing::build_info(&self.db, self.listen).await
    }

    pub async fn ping(&self) -> AppResult<PingResponse> {
        let device = self.db.run(|conn| store::ensure_device(conn)).await?;
        Ok(PingResponse {
            device_id: device.device_id,
            device_name: device.device_name,
            version: env!("CARGO_PKG_VERSION").to_owned(),
        })
    }

    pub async fn list_paired_devices(&self) -> AppResult<Vec<PairedDevice>> {
        self.db.run(|conn| store::list_paired_devices(conn)).await
    }

    pub async fn revoke_paired_device(&self, id: String) -> AppResult<bool> {
        self.db.run(move |conn| store::revoke_paired_device(conn, &id)).await
    }

    pub async fn authenticate_peer(
        &self,
        headers: &HeaderMap,
        peer_id: Option<String>,
        peer_name: Option<String>,
    ) -> AppResult<String> {
        let token = pairing::extract_bearer(headers)
            .ok_or_else(|| AppError::unauthorized("Missing pairing bearer token."))?
            .to_owned();
        let authenticated = self
            .db
            .run(move |conn| {
                store::authenticate_peer_token(conn, &token, peer_id.as_deref(), peer_name.as_deref())
            })
            .await?;
        authenticated.ok_or_else(|| AppError::unauthorized("Invalid or revoked pairing token."))
    }

    pub async fn handle_exchange(
        &self,
        headers: &HeaderMap,
        request: ExchangeRequest,
    ) -> AppResult<ExchangeResponse> {
        self.authenticate_peer(headers, Some(request.peer_id.clone()), Some(request.peer_name.clone()))
            .await?;
        let since_ts = request.since_ts;
        let incoming = request.changes;
        self.db
            .run(move |conn| {
                let (server_ts, changes) = state::exchange_changes(conn, &incoming, since_ts)?;
                Ok(ExchangeResponse { server_ts, changes })
            })
            .await
    }

    pub async fn pair(&self, request: PairRequest) -> AppResult<SyncStatus> {
        let peer = build_peer_from_request(request)?;
        let probe = transport::probe_peer(&self.http, &peer).await;
        self.sync_peer(peer, Some(probe)).await
    }

    pub async fn unpair(&self) -> AppResult<()> {
        self.db.run(|conn| store::delete_peer(conn)).await?;
        let mut runtime = self.runtime.lock().unwrap();
        runtime.syncing = false;
        runtime.last_error = None;
        Ok(())
    }

    pub async fn status(&self) -> AppResult<SyncStatus> {
        let peer = self.db.run(|conn| store::load_peer(conn)).await?;
        let runtime = self.runtime.lock().unwrap();
        Ok(match peer {
            Some(peer) => SyncStatus {
                paired: true,
                peer_name: Some(peer.name),
                transport: peer.active_transport,
                active_url: peer.active_url,
                lan_urls: peer.lan_urls,
                tailscale_url: peer.tailscale_url,
                prefer_pc_on_lan: peer.prefer_pc_on_lan,
                last_synced_at: peer.last_synced_at,
                syncing: runtime.syncing,
                last_error: runtime.last_error.clone(),
            },
            None => SyncStatus {
                paired: false,
                peer_name: None,
                transport: Transport::Offline,
                active_url: None,
                lan_urls: Vec::new(),
                tailscale_url: None,
                prefer_pc_on_lan: true,
                last_synced_at: None,
                syncing: false,
                last_error: None,
            },
        })
    }

    pub async fn update_config(&self, patch: SyncConfigPatch) -> AppResult<SyncStatus> {
        let mut peer = self
            .db
            .run(|conn| store::load_peer(conn))
            .await?
            .ok_or_else(|| AppError::bad_request("Not paired with a PC."))?;
        if let Some(prefer) = patch.prefer_pc_on_lan {
            peer.prefer_pc_on_lan = prefer;
        }
        if let Some(lan_urls) = patch.lan_urls {
            peer.lan_urls = clean_urls(lan_urls);
        }
        if let Some(tailscale_url) = patch.tailscale_url {
            peer.tailscale_url = tailscale_url.as_deref().and_then(normalize_base_url);
        }
        let saved = peer.clone();
        self.db.run(move |conn| store::save_peer(conn, &saved)).await?;
        self.status().await
    }

    pub async fn sync_now(&self) -> AppResult<SyncStatus> {
        let Some(peer) = self.db.run(|conn| store::load_peer(conn)).await? else {
            return self.status().await;
        };
        self.sync_peer(peer, None).await
    }

    async fn sync_peer(&self, mut peer: SyncPeer, preprobed: Option<transport::ProbeOutcome>) -> AppResult<SyncStatus> {
        {
            let mut runtime = self.runtime.lock().unwrap();
            runtime.syncing = true;
            runtime.last_error = None;
        }

        let probe = match preprobed {
            Some(probe) => probe,
            None => transport::probe_peer(&self.http, &peer).await,
        };
        peer.active_transport = probe.transport;
        peer.active_url = probe.active_url.clone();

        let sync_error = if let Some(active_url) = probe.active_url.as_deref() {
            match transport::exchange_with_peer(&self.http, &self.db, &peer, active_url).await {
                Ok(synced_at) => {
                    peer.last_synced_at = Some(synced_at);
                    None
                }
                Err(error) => Some(error.to_string()),
            }
        } else {
            None
        };

        let saved = peer.clone();
        self.db.run(move |conn| store::save_peer(conn, &saved)).await?;
        {
            let mut runtime = self.runtime.lock().unwrap();
            runtime.syncing = false;
            runtime.last_error = sync_error;
        }
        self.status().await
    }

    async fn probe_and_save_peer(&self, mut peer: SyncPeer) -> AppResult<Option<(SyncPeer, String)>> {
        let probe = transport::probe_peer(&self.http, &peer).await;
        peer.active_transport = probe.transport;
        peer.active_url = probe.active_url.clone();
        let saved = peer.clone();
        self.db.run(move |conn| store::save_peer(conn, &saved)).await?;
        Ok(probe.active_url.map(|url| (peer, url)))
    }

    async fn resolve_active_peer(&self) -> AppResult<Option<(SyncPeer, String)>> {
        let Some(peer) = self.db.run(|conn| store::load_peer(conn)).await? else {
            return Ok(None);
        };
        if let Some(url) = peer.active_url.clone() {
            return Ok(Some((peer, url)));
        }
        self.probe_and_save_peer(peer).await
    }

    pub async fn list_local_media(&self, headers: &HeaderMap) -> AppResult<PcMediaResponse> {
        self.authenticate_peer(headers, None, None).await?;
        let items = self.db.run(|conn| media::list_local_media(conn)).await?;
        Ok(PcMediaResponse {
            available: true,
            items,
        })
    }

    pub async fn serve_local_media_file(
        &self,
        headers: HeaderMap,
        id: String,
        method: Method,
    ) -> AppResult<Response> {
        self.authenticate_peer(&headers, None, None).await?;
        media::serve_local_media_file(&self.db, id, method, headers).await
    }

    pub async fn proxy_pc_media(&self) -> AppResult<PcMediaResponse> {
        let Some((peer, active_url)) = self.resolve_active_peer().await? else {
            return Ok(PcMediaResponse {
                available: false,
                items: Vec::new(),
            });
        };
        if let Some(payload) = self.fetch_pc_media(&active_url, &peer.token).await {
            return Ok(payload);
        }
        if let Some((updated, retry_url)) = self.probe_and_save_peer(peer).await?
            && retry_url != active_url
            && let Some(payload) = self.fetch_pc_media(&retry_url, &updated.token).await
        {
            return Ok(payload);
        }
        Ok(PcMediaResponse {
            available: false,
            items: Vec::new(),
        })
    }

    async fn fetch_pc_media(&self, active_url: &str, token: &str) -> Option<PcMediaResponse> {
        let url = format!("{active_url}/api/sync/media");
        let response = self
            .http
            .get(url)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .timeout(MEDIA_REQUEST_TIMEOUT)
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        response.json::<PcMediaResponse>().await.ok()
    }

    pub async fn proxy_pc_media_stream(
        &self,
        id: String,
        method: Method,
        headers: HeaderMap,
    ) -> AppResult<Response> {
        let (peer, active_url) = self
            .resolve_active_peer()
            .await?
            .ok_or_else(|| AppError::bad_gateway("Paired PC is currently offline."))?;
        let url = format!("{active_url}/api/sync/media/{id}/file");
        let mut request = if method == Method::HEAD {
            self.http.head(url)
        } else {
            self.http.get(url)
        };
        request = request.header(AUTHORIZATION, format!("Bearer {}", peer.token));
        if let Some(range) = headers.get(header::RANGE).and_then(|value| value.to_str().ok()) {
            request = request.header(header::RANGE, range);
        }
        let upstream = request
            .send()
            .await
            .map_err(|error| AppError::bad_gateway(format!("PC media stream failed: {error}")))?;
        let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        let mut out = HeaderMap::new();
        for name in [
            header::CONTENT_TYPE,
            header::CONTENT_LENGTH,
            header::CONTENT_RANGE,
            header::ACCEPT_RANGES,
        ] {
            if let Some(value) = upstream.headers().get(&name)
                && let Ok(cloned) = HeaderValue::from_bytes(value.as_bytes())
            {
                out.insert(name, cloned);
            }
        }
        if method == Method::HEAD {
            return Ok((status, out).into_response());
        }
        let stream = upstream.bytes_stream().map(|chunk| chunk.map_err(std::io::Error::other));
        Ok((status, out, Body::from_stream(stream)).into_response())
    }

    pub async fn start_pc_media_download(&self, id: String) -> AppResult<PcDownloadProgress> {
        let (peer, active_url) = self
            .resolve_active_peer()
            .await?
            .ok_or_else(|| AppError::bad_gateway("Paired PC is currently offline."))?;
        let item: Option<PcMediaItem> = self
            .fetch_pc_media(&active_url, &peer.token)
            .await
            .and_then(|listing| listing.items.into_iter().find(|entry| entry.id == id));
        let file_name = item
            .as_ref()
            .map(|entry| entry.file_name.clone())
            .unwrap_or_else(|| format!("{}.bin", sanitize_filename(&id)));
        let title_id = item.as_ref().map(|entry| entry.title_id.clone()).unwrap_or_default();
        let total_bytes = item.as_ref().map(|entry| entry.size_bytes).unwrap_or(0);

        let initial = PcDownloadProgress {
            id: id.clone(),
            media_id: id.clone(),
            title_id,
            file_name: file_name.clone(),
            state: DownloadState::Queued,
            downloaded_bytes: 0,
            total_bytes,
            progress: 0.0,
            local_path: None,
            error: None,
        };
        self.downloads.lock().unwrap().insert(id.clone(), initial.clone());

        let http = self.http.clone();
        let downloads = Arc::clone(&self.downloads);
        let download_cancels = Arc::clone(&self.download_cancels);
        let download_updates = self.download_updates.clone();
        let offline_dir = self.offline_dir.clone();
        let token = peer.token.clone();
        let media_id = id.clone();
        let (cancel_tx, mut cancel_rx) = tokio::sync::watch::channel(false);
        download_cancels.lock().unwrap().insert(media_id.clone(), cancel_tx);

        self.background.spawn(async move {
            let safe_name = format!("{}_{}", sanitize_filename(&media_id), sanitize_filename(&file_name));
            let final_path = offline_dir.join(&safe_name);
            let temp_path = offline_dir.join(format!("{safe_name}.part"));
            let url = format!("{active_url}/api/sync/media/{media_id}/file");

            if let Some(entry) = downloads.lock().unwrap().get_mut(&media_id) {
                if *cancel_rx.borrow() {
                    entry.state = DownloadState::Paused;
                    download_cancels.lock().unwrap().remove(&media_id);
                    download_updates.send_modify(|rev| *rev = rev.wrapping_add(1));
                    return;
                }
                entry.state = DownloadState::Downloading;
            }

            let mut paused = false;
            let result: Result<(u64, PathBuf), String> = async {
                let response = http
                    .get(url)
                    .header(AUTHORIZATION, format!("Bearer {token}"))
                    .send()
                    .await
                    .map_err(|error| format!("Download request failed: {error}"))?;
                if !response.status().is_success() {
                    return Err(format!("PC returned HTTP {}", response.status()));
                }
                let content_len = response.content_length().unwrap_or(total_bytes);
                if content_len > 0
                    && let Some(entry) = downloads.lock().unwrap().get_mut(&media_id)
                {
                    entry.total_bytes = content_len;
                }
                let mut file = File::create(&temp_path)
                    .await
                    .map_err(|error| format!("Could not create local file: {error}"))?;
                let mut stream = response.bytes_stream();
                let mut downloaded = 0u64;
                loop {
                    let next = tokio::select! {
                        _ = cancel_rx.changed() => {
                            if *cancel_rx.borrow() {
                                paused = true;
                                return Ok((downloaded, final_path));
                            }
                            continue;
                        }
                        chunk = stream.next() => chunk,
                    };
                    let Some(chunk) = next else {
                        break;
                    };
                    let bytes = chunk.map_err(|error| format!("Stream read error: {error}"))?;
                    file.write_all(&bytes)
                        .await
                        .map_err(|error| format!("Disk write error: {error}"))?;
                    downloaded += bytes.len() as u64;
                    if let Some(entry) = downloads.lock().unwrap().get_mut(&media_id) {
                        entry.downloaded_bytes = downloaded;
                        if entry.total_bytes > 0 {
                            entry.progress = (downloaded as f64 / entry.total_bytes as f64).clamp(0.0, 1.0);
                        }
                    }
                }
                file.flush()
                    .await
                    .map_err(|error| format!("Disk flush error: {error}"))?;
                drop(file);
                tokio::fs::rename(&temp_path, &final_path)
                    .await
                    .map_err(|error| format!("Could not finalize download: {error}"))?;
                Ok((downloaded, final_path))
            }
            .await;

            download_cancels.lock().unwrap().remove(&media_id);
            let remove_temp = {
                let mut guard = downloads.lock().unwrap();
                match guard.get_mut(&media_id) {
                    Some(entry) if paused => {
                        entry.state = DownloadState::Paused;
                        entry.error = None;
                        true
                    }
                    Some(entry) => match result {
                        Ok((downloaded, path)) => {
                            entry.state = DownloadState::Completed;
                            entry.downloaded_bytes = downloaded;
                            if entry.total_bytes == 0 {
                                entry.total_bytes = downloaded;
                            }
                            entry.progress = 1.0;
                            entry.local_path = Some(path.to_string_lossy().into_owned());
                            entry.error = None;
                            false
                        }
                        Err(error) => {
                            entry.state = DownloadState::Failed;
                            entry.error = Some(error);
                            true
                        }
                    },
                    None => paused || result.is_err(),
                }
            };
            if remove_temp {
                let _ = tokio::fs::remove_file(&temp_path).await;
            }
            download_updates.send_modify(|rev| *rev = rev.wrapping_add(1));
        });

        Ok(initial)
    }

    pub fn subscribe_downloads(&self) -> tokio::sync::watch::Receiver<u64> {
        self.download_updates.subscribe()
    }

    pub fn pause_all_downloads(&self) -> usize {
        let cancels: Vec<tokio::sync::watch::Sender<bool>> = {
            let mut map = self.download_cancels.lock().unwrap();
            map.drain().map(|(_, sender)| sender).collect()
        };
        for sender in cancels {
            let _ = sender.send(true);
        }
        let mut guard = self.downloads.lock().unwrap();
        let mut paused = 0usize;
        for entry in guard.values_mut() {
            if matches!(entry.state, DownloadState::Queued | DownloadState::Downloading) {
                entry.state = DownloadState::Paused;
                paused += 1;
            }
        }
        paused
    }

    pub fn list_pc_media_downloads(&self) -> PcDownloadsResponse {
        let mut downloads: Vec<PcDownloadProgress> = self.downloads.lock().unwrap().values().cloned().collect();
        downloads.sort_by(|left, right| left.id.cmp(&right.id));
        PcDownloadsResponse { downloads }
    }
}
