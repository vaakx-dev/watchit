use std::time::Duration;

use reqwest::header::AUTHORIZATION;
use serde::{Deserialize, Serialize};
use watchit_core::{AppError, AppResult, Db};

use crate::pairing::{PingResponse, normalize_base_url};
use crate::state::{self, SyncRecord};
use crate::store::{self, SyncPeer, Transport};

pub const LAN_PROBE_TIMEOUT: Duration = Duration::from_millis(800);
pub const TAILSCALE_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeOutcome {
    pub transport: Transport,
    pub active_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExchangeRequest {
    pub peer_id: String,
    pub peer_name: String,
    pub revision: i64,
    pub since_revision: i64,
    pub changes: Vec<SyncRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExchangeResponse {
    pub revision: i64,
    pub acknowledged_revision: i64,
    pub changes: Vec<SyncRecord>,
}

async fn ping(client: &reqwest::Client, base_url: &str, timeout: Duration) -> Option<PingResponse> {
    let url = format!("{base_url}/api/pairing/ping");
    let response = client.get(url).timeout(timeout).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    response.json::<PingResponse>().await.ok()
}

pub async fn probe_peer(client: &reqwest::Client, peer: &SyncPeer) -> ProbeOutcome {
    let lan_candidates: Vec<String> = peer
        .lan_urls
        .iter()
        .filter_map(|candidate| normalize_base_url(candidate))
        .collect();
    let tailscale_candidate = peer.tailscale_url.as_deref().and_then(normalize_base_url);

    let tailscale_handle = tailscale_candidate.map(|url| {
        let client = client.clone();
        let expected = peer.peer_id.clone();
        tokio::spawn(async move {
            ping(&client, &url, TAILSCALE_PROBE_TIMEOUT)
                .await
                .filter(|device| device.device_id == expected)
                .map(|_| url)
        })
    });

    let mut lan_probes = tokio::task::JoinSet::new();
    for base in lan_candidates {
        let client = client.clone();
        let expected = peer.peer_id.clone();
        lan_probes.spawn(async move {
            ping(&client, &base, LAN_PROBE_TIMEOUT)
                .await
                .filter(|device| device.device_id == expected)
                .map(|_| base)
        });
    }

    while let Some(result) = lan_probes.join_next().await {
        if let Ok(Some(base)) = result {
            lan_probes.abort_all();
            if let Some(handle) = tailscale_handle {
                handle.abort();
            }
            return ProbeOutcome {
                transport: Transport::Lan,
                active_url: Some(base),
            };
        }
    }

    if let Some(handle) = tailscale_handle
        && let Ok(Some(tailscale)) = handle.await
    {
        return ProbeOutcome {
            transport: Transport::Tailscale,
            active_url: Some(tailscale),
        };
    }

    ProbeOutcome {
        transport: Transport::Offline,
        active_url: None,
    }
}

pub async fn exchange_with_peer(
    client: &reqwest::Client,
    db: &Db,
    peer: &SyncPeer,
    active_url: &str,
) -> AppResult<ExchangeResponse> {
    let token_hash = store::hash_token(&peer.token);
    let request = db
        .run(move |conn| {
            let device = store::ensure_device(conn)?;
            let (sent, received) = state::peer_cursors(conn, &token_hash)?;
            let (revision, changes) = state::export_changes(conn, sent)?;
            let request = ExchangeRequest {
                peer_id: device.device_id,
                peer_name: device.device_name,
                revision,
                since_revision: received,
                changes,
            };
            Ok(request)
        })
        .await?;
    let url = format!("{active_url}/api/sync/exchange");
    let response = client
        .post(url)
        .header(AUTHORIZATION, format!("Bearer {}", peer.token))
        .timeout(EXCHANGE_TIMEOUT)
        .json(&request)
        .send()
        .await
        .map_err(|error| AppError::bad_gateway(format!("Sync exchange failed: {error}")))?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(AppError::bad_gateway("The PC no longer recognizes this phone. Unpair and use a new code."));
    }
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(AppError::bad_gateway(format!("Peer rejected sync exchange ({status}): {body}")));
    }
    let payload: ExchangeResponse = response
        .json()
        .await
        .map_err(|error| AppError::bad_gateway(format!("Invalid sync exchange response: {error}")))?;
    if payload.acknowledged_revision != request.revision || payload.revision < request.since_revision {
        return Err(AppError::bad_gateway("Invalid sync acknowledgement."));
    }
    Ok(payload)
}
