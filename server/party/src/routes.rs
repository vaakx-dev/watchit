use axum::Json;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Uri, header};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::broadcast;
use watchit_core::{AppError, Viewer};

use crate::Party;
use crate::code::{Invite, is_invite_code};
use crate::hub::{CreateConfig, JoinedRoom};
use crate::p2p::RemoteSession;
use crate::protocol::{ClientMessage, PartyToken, RoomMode, ServerMessage};

const PARTY_TOKEN_PREFIX: &str = "/api/party";
const MAX_WS_MESSAGE_BYTES: usize = 16 * 1024;

fn same_origin(headers: &HeaderMap) -> bool {
    let Some(origin_header) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some(origin) = origin_header
        .to_str()
        .ok()
        .and_then(|value| value.parse::<Uri>().ok())
        .and_then(|uri| uri.authority().map(|auth| auth.as_str().to_ascii_lowercase()))
    else {
        return false;
    };
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.to_ascii_lowercase())
    else {
        return false;
    };
    origin == host
}

#[derive(Deserialize)]
pub struct JoinQuery {
    pub name: Option<String>,
}

enum Session {
    Idle,
    Local(JoinedRoom),
    Remote(RemoteSession),
}

pub async fn token(State(party): State<Party>, viewer: Viewer) -> Json<PartyToken> {
    let token = party.tokens.mint(viewer.profile, PARTY_TOKEN_PREFIX);
    let ws_url = format!("/api/party/ws?token={token}");
    Json(PartyToken { token, ws_url })
}

pub async fn ws(
    State(party): State<Party>,
    _: Viewer,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !same_origin(&headers) {
        return AppError::forbidden("Cross-origin WebSocket connections are not allowed.").into_response();
    }
    upgrade
        .max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| serve_socket(socket, party, None))
}

pub async fn ws_room(
    State(party): State<Party>,
    _: Viewer,
    headers: HeaderMap,
    Path(code): Path<String>,
    Query(query): Query<JoinQuery>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !same_origin(&headers) {
        return AppError::forbidden("Cross-origin WebSocket connections are not allowed.").into_response();
    }
    let auto_join = query.name.map(|name| (code, name));
    upgrade
        .max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| serve_socket(socket, party, auto_join))
}

async fn serve_socket(socket: WebSocket, party: Party, auto_join: Option<(String, String)>) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut session = Session::Idle;

    if let Some((code, name)) = auto_join {
        handle_join(&party, &mut session, &mut ws_tx, code, name).await;
    }

    loop {
        match &mut session {
            Session::Idle => {
                let Some(message) = next_client_message(&mut ws_rx, &mut ws_tx).await else {
                    break;
                };
                if !handle_idle_message(&party, &mut session, &mut ws_tx, message).await {
                    break;
                }
            }
            Session::Local(joined) => {
                tokio::select! {
                    incoming = next_client_message(&mut ws_rx, &mut ws_tx) => {
                        let Some(message) = incoming else {
                            break;
                        };
                        if !handle_active_message(&party, &mut session, &mut ws_tx, message).await {
                            break;
                        }
                    }
                    update = joined.updates.recv() => {
                        match update {
                            Ok(state) => {
                                if !send_ws(&mut ws_tx, &ServerMessage::State { state }).await {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => {
                                if let Some(state) = party.hub.state(&joined.short_code)
                                    && !send_ws(&mut ws_tx, &ServerMessage::State { state }).await
                                {
                                    break;
                                }
                            }
                            Err(broadcast::error::RecvError::Closed) => {
                                session = Session::Idle;
                                if !send_ws(&mut ws_tx, &ServerMessage::Left { reason: Some("Room closed.".to_owned()) }).await {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Session::Remote(remote) => {
                tokio::select! {
                    incoming = next_client_message(&mut ws_rx, &mut ws_tx) => {
                        let Some(message) = incoming else {
                            break;
                        };
                        if !handle_active_message(&party, &mut session, &mut ws_tx, message).await {
                            break;
                        }
                    }
                    from_host = remote.recv() => {
                        match from_host {
                            Some(message) => {
                                if !send_ws(&mut ws_tx, &message).await {
                                    break;
                                }
                            }
                            None => {
                                leave_session(&party, &mut session).await;
                                if !send_ws(&mut ws_tx, &ServerMessage::Left { reason: Some("Host disconnected.".to_owned()) }).await {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    leave_session(&party, &mut session).await;
}

async fn handle_idle_message<S>(
    party: &Party,
    session: &mut Session,
    ws_tx: &mut S,
    message: ClientMessage,
) -> bool
where
    S: SinkExt<Message> + Unpin,
{
    match message {
        ClientMessage::Create {
            mode,
            name,
            title_id,
            info_hash,
            duration,
            anyone_can_control,
        } => {
            handle_create(
                party,
                session,
                ws_tx,
                CreateRequest {
                    mode,
                    name,
                    title_id,
                    info_hash,
                    duration,
                    anyone_can_control,
                },
            )
            .await
        }
        ClientMessage::Join { code, name } => {
            handle_join(party, session, ws_tx, code, name).await
        }
        ClientMessage::Ping { client_unix_ms } => {
            send_ws(
                ws_tx,
                &ServerMessage::Pong {
                    client_unix_ms,
                    server_unix_ms: crate::room::now_unix_ms(),
                },
            )
            .await
        }
        ClientMessage::Leave => send_ws(ws_tx, &ServerMessage::Left { reason: None }).await,
        _ => {
            send_ws(
                ws_tx,
                &ServerMessage::Error {
                    message: "Create or join a room first.".to_owned(),
                },
            )
            .await
        }
    }
}

async fn handle_active_message<S>(
    party: &Party,
    session: &mut Session,
    ws_tx: &mut S,
    message: ClientMessage,
) -> bool
where
    S: SinkExt<Message> + Unpin,
{
    match message {
        ClientMessage::Create { .. } | ClientMessage::Join { .. } => {
            leave_session(party, session).await;
            handle_idle_message(party, session, ws_tx, message).await
        }
        ClientMessage::Leave => {
            leave_session(party, session).await;
            send_ws(ws_tx, &ServerMessage::Left { reason: None }).await
        }
        other => match session {
            Session::Local(joined) => {
                if let Some(reply) = party
                    .hub
                    .handle_message(&joined.short_code, &joined.peer_id, other)
                {
                    return send_ws(ws_tx, &reply).await;
                }
                true
            }
            Session::Remote(remote) => {
                if let Err(error) = remote.send(&other).await {
                    leave_session(party, session).await;
                    return send_ws(
                        ws_tx,
                        &ServerMessage::Left {
                            reason: Some(format!("Connection lost: {error}")),
                        },
                    )
                    .await;
                }
                true
            }
            Session::Idle => true,
        },
    }
}

struct CreateRequest {
    mode: RoomMode,
    name: String,
    title_id: Option<String>,
    info_hash: Option<String>,
    duration: Option<f64>,
    anyone_can_control: bool,
}

async fn enter_local_room<S>(session: &mut Session, ws_tx: &mut S, joined: JoinedRoom) -> bool
where
    S: SinkExt<Message> + Unpin,
{
    let reply = ServerMessage::Joined {
        peer_id: joined.peer_id.clone(),
        state: joined.state.clone(),
    };
    *session = Session::Local(joined);
    send_ws(ws_tx, &reply).await
}

async fn handle_create<S>(
    party: &Party,
    session: &mut Session,
    ws_tx: &mut S,
    request: CreateRequest,
) -> bool
where
    S: SinkExt<Message> + Unpin,
{
    let endpoint_addr = match request.mode {
        RoomMode::Local => None,
        RoomMode::P2p => match party.p2p.addr().await {
            Ok(addr) => Some(addr),
            Err(message) => return send_ws(ws_tx, &ServerMessage::Error { message }).await,
        },
    };
    let joined = party.hub.create(CreateConfig {
        mode: request.mode,
        host_name: request.name,
        title_id: request.title_id,
        info_hash: request.info_hash,
        duration: request.duration,
        anyone_can_control: request.anyone_can_control,
        endpoint_addr,
    });
    enter_local_room(session, ws_tx, joined).await
}

async fn handle_join<S>(
    party: &Party,
    session: &mut Session,
    ws_tx: &mut S,
    code: String,
    name: String,
) -> bool
where
    S: SinkExt<Message> + Unpin,
{
    if is_invite_code(&code) {
        let Some(invite) = Invite::decode(&code) else {
            return send_ws(
                ws_tx,
                &ServerMessage::Error {
                    message: "Invalid invite code.".to_owned(),
                },
            )
            .await;
        };
        if party.p2p.local_id() == Some(invite.endpoint_id)
            && let Ok(joined) = party.hub.join_p2p(&invite.short_code, &invite.secret, &name)
        {
            return enter_local_room(session, ws_tx, joined).await;
        }
        match party.p2p.connect(&invite, &name).await {
            Ok((remote, first)) => {
                if matches!(first, ServerMessage::Joined { .. }) {
                    *session = Session::Remote(remote);
                } else {
                    remote.close().await;
                }
                return send_ws(ws_tx, &first).await;
            }
            Err(message) => return send_ws(ws_tx, &ServerMessage::Error { message }).await,
        }
    }

    match party.hub.join_local(&code, &name) {
        Ok(joined) => enter_local_room(session, ws_tx, joined).await,
        Err(message) => {
            send_ws(
                ws_tx,
                &ServerMessage::Error {
                    message: message.to_owned(),
                },
            )
            .await
        }
    }
}

async fn leave_session(party: &Party, session: &mut Session) {
    match std::mem::replace(session, Session::Idle) {
        Session::Idle => {}
        Session::Local(joined) => party.hub.leave(&joined.short_code, &joined.peer_id),
        Session::Remote(mut remote) => {
            let _ = remote.send(&ClientMessage::Leave).await;
            remote.close().await;
        }
    }
}

async fn next_client_message<R, S>(ws_rx: &mut R, ws_tx: &mut S) -> Option<ClientMessage>
where
    R: StreamExt<Item = Result<Message, axum::Error>> + Unpin,
    S: SinkExt<Message> + Unpin,
{
    loop {
        let frame = ws_rx.next().await?.ok()?;
        match frame {
            Message::Text(text) => match serde_json::from_str::<ClientMessage>(&text) {
                Ok(message) => return Some(message),
                Err(error) => {
                    let _ = send_ws(
                        ws_tx,
                        &ServerMessage::Error {
                            message: format!("Invalid message: {error}"),
                        },
                    )
                    .await;
                }
            },
            Message::Close(_) => return None,
            Message::Ping(_) | Message::Pong(_) | Message::Binary(_) => continue,
        }
    }
}

async fn send_ws<S>(ws_tx: &mut S, message: &ServerMessage) -> bool
where
    S: SinkExt<Message> + Unpin,
{
    let Ok(text) = serde_json::to_string(message) else {
        return false;
    };
    ws_tx.send(Message::Text(text.into())).await.is_ok()
}
