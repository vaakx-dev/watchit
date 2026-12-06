pub mod code;
pub mod hub;
mod p2p;
pub mod protocol;
pub mod room;
mod routes;

use std::sync::Arc;

use axum::Router;
use axum::routing::get;
use ts_rs::{Config, ExportError, TS};
use watchit_core::{Context, StreamTokens};

use crate::hub::Hub;
use crate::p2p::P2pNode;

pub use protocol::{
    ClientMessage, IntentAction, PartyToken, Peer, RoomMode, RoomState, ServerMessage,
};

#[derive(Clone)]
pub struct Party {
    pub(crate) hub: Hub,
    pub(crate) p2p: Arc<P2pNode>,
    pub(crate) tokens: StreamTokens,
}

impl Party {
    pub fn open(context: &Context) -> Self {
        let hub = Hub::new();
        let p2p = Arc::new(P2pNode::new(hub.clone(), context.background.clone()));
        Self {
            hub,
            p2p,
            tokens: context.tokens.clone(),
        }
    }
}

pub fn router(party: Party) -> Router {
    Router::new()
        .route("/api/party/token", get(routes::token))
        .route("/api/party/ws", get(routes::ws))
        .route("/api/party/{code}/ws", get(routes::ws_room))
        .with_state(party)
}

pub fn export_types(config: &Config) -> Result<(), ExportError> {
    PartyToken::export_all(config)?;
    ClientMessage::export_all(config)?;
    ServerMessage::export_all(config)
}
