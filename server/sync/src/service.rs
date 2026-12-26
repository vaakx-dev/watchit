use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures::StreamExt;
use reqwest::header::AUTHORIZATION;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use watchit_core::{AppError, AppResult, Background, Context, Db};

use crate::media::{self, PcDownloadProgress, PcDownloadsResponse, PcMediaResponse};
use crate::offline::{Copies, valid_id};
use crate::pairing::{self, PairingInfo, PairingPayload, PingResponse, normalize_base_url};
use crate::state;
use crate::store::{self, PairedDevice, SyncPeer, Transport};
use crate::transport::{self, ExchangeRequest, ExchangeResponse};

const BACKGROUND_SYNC_INTERVAL: Duration = Duration::from_secs(5 * 60);
const MEDIA_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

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

pub type ProfileMutationGuard = Box<dyn Send + 'static>;
pub type ProfileMutationHook = Arc<dyn Fn() -> ProfileMutationGuard + Send + Sync>;

#[derive(Clone)]
pub struct SyncService {
    db: Db,
    listen: SocketAddr,
    tokens: watchit_core::StreamTokens,
    http: reqwest::Client,
    operation: Arc<tokio::sync::Mutex<()>>,
    unpaired: tokio::sync::watch::Sender<()>,
    last_error: Arc<Mutex<Option<String>>>,
    copies: Arc<Copies>,
    notify: Arc<Notify>,
    background: Background,
    on_profile_mutation: Arc<OnceLock<ProfileMutationHook>>,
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
        let manual = request.lan_urls.is_some() || request.tailscale_url.is_some();
        let (lan, tailscale) = if manual {
            (request.lan_urls.unwrap_or_default(), request.tailscale_url)
        } else {
            (payload.lan, payload.ts)
        };
        return Ok(SyncPeer {
            peer_id: payload.id,
            name: payload.name,
            token: payload.token,
            lan_urls: clean_urls(lan),
            tailscale_url: tailscale.as_deref().and_then(normalize_base_url),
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
        .ok_or_else(|| AppError::bad_request("Missing PC ID."))?;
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
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .build()
            .map_err(AppError::internal)?;
        let service = Self {
            db: context.db.clone(),
            listen,
            tokens: context.tokens.clone(),
            http,
            operation: Arc::default(),
            unpaired: tokio::sync::watch::channel(()).0,
            last_error: Arc::default(),
            copies: Arc::new(Copies::open(offline_dir)?),
            notify: Arc::new(Notify::new()),
            background: context.background.clone(),
            on_profile_mutation: Arc::new(OnceLock::new()),
        };
        service.spawn_background_loop();
        Ok(service)
    }

    pub fn with_profile_mutation_hook(self, hook: ProfileMutationHook) -> Self {
        let _ = self.on_profile_mutation.set(hook);
        self
    }

    fn begin_profile_mutation(&self, records: &[state::SyncRecord]) -> Option<ProfileMutationGuard> {
        if !state::has_profile_changes(records) {
            return None;
        }
        self.on_profile_mutation.get().map(|hook| hook())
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

    pub async fn enroll(
        &self,
        headers: &HeaderMap,
        device: pairing::Enrollment,
        client: Option<String>,
    ) -> AppResult<pairing::Credential> {
        let code = pairing::extract_bearer(headers)
            .ok_or_else(|| AppError::unauthorized("Missing pairing code."))?
            .to_owned();
        let scope = client.unwrap_or_else(|| "global".to_owned());
        let token = self
            .db
            .run(move |conn| store::enroll_device_for_client(conn, &code, &device.id, &device.name, &scope))
            .await?;
        Ok(pairing::Credential { token })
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
        let guard = self.begin_profile_mutation(&request.changes);
        self.db
            .run(move |conn| {
                let _guard = guard;
                let (revision, changes) = state::exchange_changes(conn, &request.changes, request.since_revision)?;
                Ok(ExchangeResponse {
                    revision,
                    acknowledged_revision: request.revision,
                    changes,
                })
            })
            .await
    }

    fn accept_exchange(conn: &mut rusqlite::Connection, peer: &mut SyncPeer, response: ExchangeResponse) -> AppResult<()> {
        state::accept_response(
            conn,
            &store::hash_token(&peer.token),
            response.acknowledged_revision,
            response.revision,
            &response.changes,
        )?;
        peer.last_synced_at = Some(crate::clock::now_ms());
        Ok(())
    }

    pub async fn pair(&self, request: PairRequest) -> AppResult<SyncStatus> {
        let mut peer = build_peer_from_request(request)?;
        let mut unpaired = self.unpaired.subscribe();
        let operation = self.operation.clone().lock_owned().await;
        let response = tokio::select! {
            biased;
            _ = unpaired.changed() => return Err(AppError::bad_request("Pairing cancelled.")),
            result = async {
                let url = self.probe(&mut peer).await?;
                peer.token = pairing::enroll(&self.http, &self.db, &url, &peer.token).await?;
                transport::exchange_with_peer(&self.http, &self.db, &peer, &url).await
            } => result?,
        };
        let guard = self.begin_profile_mutation(&response.changes);
        let operation = self.db.run(move |conn| {
            let _guard = guard;
            Self::accept_exchange(conn, &mut peer, response)?;
            store::pair_peer(conn, &peer)?;
            Ok(operation)
        }).await?;
        *self.last_error.lock().unwrap() = None;
        drop(operation);
        self.status().await
    }

    pub async fn unpair(&self) -> AppResult<()> {
        self.unpaired.send_replace(());
        let _operation = self.operation.lock().await;
        self.db.run(|conn| store::delete_peer(conn)).await?;
        *self.last_error.lock().unwrap() = None;
        Ok(())
    }

    pub async fn status(&self) -> AppResult<SyncStatus> {
        let peer = self.db.run(|conn| store::load_peer(conn)).await?;
        let syncing = self.operation.try_lock().is_err();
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
                syncing,
                last_error: self.last_error.lock().unwrap().clone(),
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
        self.db.run(move |conn| {
            let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let mut peer = store::load_peer(&tx)?.ok_or_else(|| AppError::bad_request("Not paired with a PC."))?;
            if let Some(prefer) = patch.prefer_pc_on_lan {
                peer.prefer_pc_on_lan = prefer;
            }
            if let Some(lan_urls) = patch.lan_urls {
                peer.lan_urls = clean_urls(lan_urls);
                peer.active_url = None;
            }
            if let Some(tailscale_url) = patch.tailscale_url {
                peer.tailscale_url = tailscale_url.as_deref().and_then(normalize_base_url);
                peer.active_url = None;
            }
            store::update_config(&tx, &peer)?;
            tx.commit()?;
            Ok(())
        }).await?;
        self.status().await
    }

    async fn probe(&self, peer: &mut SyncPeer) -> AppResult<String> {
        let probe = transport::probe_peer(&self.http, peer).await;
        peer.active_transport = probe.transport;
        peer.active_url = probe.active_url;
        peer.active_url.clone().ok_or_else(|| AppError::bad_gateway("Could not reach the paired PC. Check the address and connection."))
    }

    pub async fn sync_now(&self) -> AppResult<SyncStatus> {
        let mut unpaired = self.unpaired.subscribe();
        let operation = self.operation.clone().lock_owned().await;
        if let Some(mut peer) = self.db.run(|conn| store::load_peer(conn)).await? {
            let result = tokio::select! {
                biased;
                _ = unpaired.changed() => return Err(AppError::bad_request("Sync cancelled.")),
                result = async {
                    let url = self.probe(&mut peer).await?;
                    transport::exchange_with_peer(&self.http, &self.db, &peer, &url).await
                } => result,
            };
            let guard = result
                .as_ref()
                .ok()
                .and_then(|response| self.begin_profile_mutation(&response.changes));
            let last_error = self.last_error.clone();
            self.db.run(move |conn| {
                let _operation = operation;
                let _guard = guard;
                let error = match result {
                    Ok(response) => {
                        Self::accept_exchange(conn, &mut peer, response)?;
                        None
                    }
                    Err(error) => Some(error.to_string()),
                };
                if store::update_connection(conn, &peer)? {
                    *last_error.lock().unwrap() = error;
                }
                Ok(())
            }).await?;
        }
        self.status().await
    }

    async fn probe_and_save_peer(&self, mut peer: SyncPeer) -> AppResult<Option<(SyncPeer, String)>> {
        let probe = transport::probe_peer(&self.http, &peer).await;
        peer.active_transport = probe.transport;
        peer.active_url = probe.active_url.clone();
        let mut saved = peer.clone();
        saved.last_synced_at = None;
        if !self.db.run(move |conn| store::update_connection(conn, &saved)).await? {
            return Ok(None);
        }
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
        let mut listing = response.json::<PcMediaResponse>().await.ok()?;
        listing.items.retain(|item| valid_id(&item.id) && media::is_video(&item.file_name));
        Some(listing)
    }

    pub async fn proxy_pc_media_stream(
        &self,
        id: String,
        method: Method,
        headers: HeaderMap,
    ) -> AppResult<Response> {
        if !valid_id(&id) { return Err(AppError::bad_request("Invalid media id.")); }
        if let Some((path, name)) = self.copies.saved(&id) {
            return media::serve_file(path, name, method, headers).await;
        }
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
        let item = self.fetch_pc_media(&active_url, &peer.token).await
            .and_then(|listing| listing.items.into_iter().find(|entry| entry.id == id))
            .ok_or_else(|| AppError::not_found("Video is not available on your PC."))?;
        let (progress, cancel) = self.copies.start(item)?;
        if let Some(cancel) = cancel {
            let request = self.http.get(format!("{active_url}/api/sync/media/{id}/file"))
                .header(AUTHORIZATION, format!("Bearer {}", peer.token));
            let copies = self.copies.clone();
            self.background.spawn(async move { copies.run(request, id, cancel).await });
        }
        Ok(progress)
    }

    pub fn subscribe_downloads(&self) -> tokio::sync::watch::Receiver<u64> {
        self.copies.subscribe()
    }

    pub fn pause_all_downloads(&self) -> usize {
        self.copies.pause_all()
    }

    pub fn list_pc_media_downloads(&self) -> PcDownloadsResponse {
        PcDownloadsResponse { downloads: self.copies.list() }
    }

    pub fn delete_pc_media_download(&self, id: &str) -> AppResult<()> {
        self.copies.delete(id)
    }

    pub fn stream_url(&self, profile: i64, id: &str) -> String {
        self.tokens.url(profile, &format!("/api/sync/pc-media/{id}/stream"))
    }
}
