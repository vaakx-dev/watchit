use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{OnceCell, broadcast};
use watchit_core::Background;

use crate::code::Invite;
use crate::hub::{Hub, JoinedRoom};
use crate::protocol::{ClientMessage, ServerMessage};

const ALPN: &[u8] = b"watchit/party/1";
const ONLINE_TIMEOUT: Duration = Duration::from_secs(4);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_FRAME_BYTES: usize = 64 * 1024;

#[derive(Serialize, Deserialize)]
struct WireHello {
    short_code: String,
    secret: String,
    name: String,
}

pub struct RemoteSession {
    send: SendStream,
    recv: BufReader<RecvStream>,
    connection: Connection,
}

impl RemoteSession {
    pub async fn send(&mut self, message: &ClientMessage) -> Result<(), String> {
        write_frame(&mut self.send, message).await
    }

    pub async fn recv(&mut self) -> Option<ServerMessage> {
        read_frame(&mut self.recv).await.ok().flatten()
    }

    pub async fn close(mut self) {
        let _ = self.send.finish();
        self.connection.close(0u32.into(), b"left");
    }
}

pub struct P2pNode {
    endpoint: OnceCell<Endpoint>,
    hub: Hub,
    background: Background,
}

impl P2pNode {
    pub fn new(hub: Hub, background: Background) -> Self {
        Self {
            endpoint: OnceCell::new(),
            hub,
            background,
        }
    }

    pub async fn endpoint(&self) -> Result<&Endpoint, String> {
        self.endpoint
            .get_or_try_init(|| async {
                let endpoint = Endpoint::builder(presets::N0)
                    .alpns(vec![ALPN.to_vec()])
                    .bind()
                    .await
                    .map_err(|error| format!("Failed to start P2P endpoint: {error}"))?;
                let _ = tokio::time::timeout(ONLINE_TIMEOUT, endpoint.online()).await;
                spawn_accept_loop(endpoint.clone(), self.hub.clone(), &self.background);
                Ok(endpoint)
            })
            .await
    }

    pub fn local_id(&self) -> Option<EndpointId> {
        self.endpoint.get().map(Endpoint::id)
    }

    pub async fn addr(&self) -> Result<EndpointAddr, String> {
        let endpoint = self.endpoint().await?;
        let _ = tokio::time::timeout(ONLINE_TIMEOUT, endpoint.online()).await;
        Ok(endpoint.addr())
    }

    pub async fn connect(
        &self,
        invite: &Invite,
        name: &str,
    ) -> Result<(RemoteSession, ServerMessage), String> {
        let endpoint = self.endpoint().await?;
        let connection = tokio::time::timeout(
            CONNECT_TIMEOUT,
            endpoint.connect(invite.endpoint_addr(), ALPN),
        )
        .await
        .map_err(|_| "Timed out connecting to host.".to_owned())?
        .map_err(|error| format!("Could not connect to host: {error}"))?;
        let (mut send, recv) = connection
            .open_bi()
            .await
            .map_err(|error| format!("Could not open P2P stream: {error}"))?;
        let hello = WireHello {
            short_code: invite.short_code.clone(),
            secret: invite.secret.clone(),
            name: name.to_owned(),
        };
        write_frame(&mut send, &hello).await?;
        let mut reader = BufReader::new(recv);
        let first: ServerMessage = tokio::time::timeout(CONNECT_TIMEOUT, read_frame(&mut reader))
            .await
            .map_err(|_| "Timed out waiting for host response.".to_owned())?
            .map_err(|error| format!("Invalid host response: {error}"))?
            .ok_or_else(|| "Host closed the connection.".to_owned())?;
        Ok((
            RemoteSession {
                send,
                recv: reader,
                connection,
            },
            first,
        ))
    }
}

fn spawn_accept_loop(endpoint: Endpoint, hub: Hub, background: &Background) {
    let stopping = background.stopping();
    let background_clone = background.clone();
    background.spawn(async move {
        let mut stopping = std::pin::pin!(stopping);
        loop {
            tokio::select! {
                incoming = endpoint.accept() => {
                    let Some(incoming) = incoming else {
                        break;
                    };
                    let hub = hub.clone();
                    background_clone.spawn(async move {
                        if let Ok(connection) = incoming.await {
                            serve_connection(connection, hub).await;
                        }
                    });
                }
                () = &mut stopping => {
                    endpoint.close().await;
                    return;
                }
            }
        }
    });
}

async fn serve_connection(connection: Connection, hub: Hub) {
    let Ok((mut send, recv)) = connection.accept_bi().await else {
        return;
    };
    let mut reader = BufReader::new(recv);
    let Ok(Some(hello)) = read_frame::<WireHello>(&mut reader).await else {
        return;
    };
    let joined = match hub.join_p2p(&hello.short_code, &hello.secret, &hello.name) {
        Ok(joined) => joined,
        Err(message) => {
            let _ = write_frame(
                &mut send,
                &ServerMessage::Error {
                    message: message.to_owned(),
                },
            )
            .await;
            let _ = send.finish();
            return;
        }
    };
    serve_guest_stream(send, reader, hub, joined).await;
}

async fn serve_guest_stream(
    mut send: SendStream,
    mut reader: BufReader<RecvStream>,
    hub: Hub,
    mut joined: JoinedRoom,
) {
    let welcome = ServerMessage::Joined {
        peer_id: joined.peer_id.clone(),
        state: joined.state,
    };
    if write_frame(&mut send, &welcome).await.is_err() {
        hub.leave(&joined.short_code, &joined.peer_id);
        return;
    }
    loop {
        tokio::select! {
            incoming = read_frame::<ClientMessage>(&mut reader) => {
                match incoming {
                    Ok(Some(ClientMessage::Leave)) | Ok(None) | Err(_) => break,
                    Ok(Some(message)) => {
                        if let Some(reply) = hub.handle_message(&joined.short_code, &joined.peer_id, message)
                            && write_frame(&mut send, &reply).await.is_err()
                        {
                            break;
                        }
                    }
                }
            }
            update = joined.updates.recv() => {
                match update {
                    Ok(state) => {
                        if write_frame(&mut send, &ServerMessage::State { state }).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
    hub.leave(&joined.short_code, &joined.peer_id);
    let _ = send.finish();
}

async fn write_frame<T: Serialize>(send: &mut SendStream, value: &T) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    send.write_all(&bytes)
        .await
        .map_err(|error| error.to_string())
}

async fn read_frame<T: for<'de> Deserialize<'de>>(
    reader: &mut BufReader<RecvStream>,
) -> Result<Option<T>, String> {
    let mut line = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .await
            .map_err(|error| error.to_string())?;
        if available.is_empty() {
            return Ok(None);
        }
        if let Some(pos) = available.iter().position(|byte| *byte == b'\n') {
            line.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            if line.len() > MAX_FRAME_BYTES {
                return Err("Frame exceeds size limit.".to_owned());
            }
            let decoded = serde_json::from_slice(&line).map_err(|error| error.to_string())?;
            return Ok(Some(decoded));
        }
        line.extend_from_slice(available);
        let consumed = available.len();
        reader.consume(consumed);
        if line.len() > MAX_FRAME_BYTES {
            return Err("Frame exceeds size limit.".to_owned());
        }
    }
}
