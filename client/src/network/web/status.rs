//! The status of a server asked from a page: the same request and reply as on the desktop
//! (`network::status`), through the hub's gateway to the status port of the server. A server
//! the gateway does not reach, or a page the hub does not let in, has no status there:
//! `ServerStatus::Unavailable`, not an error.

use web_time::{Duration, Instant};

use bevy::tasks::futures_lite::future;
use shared::status::{status_port, StatusReply, StatusRequest};
use shared::PROTOCOL_ID;

use super::socket::GatewaySocket;
use crate::network::address::parse_server_address;
use crate::network::gateway::gateway_url;
use crate::network::status::{ServerStatus, RESEND_EVERY, STATUS_TIMEOUT};

/// A connection of the gateway to the status port of a server, asked once or again and again
/// (a world that starts): one WebSocket for all its questions.
pub struct StatusLine {
    socket: GatewaySocket,
    hub: String,
}

impl StatusLine {
    /// Opens the gateway to the status port of the server at `typed` (a `ServerItem::ip`, or
    /// `host:port` from the hub); or the status the server is said to have at once.
    pub fn open(typed: &str) -> Result<Self, ServerStatus> {
        let address = parse_server_address(typed).map_err(|_| ServerStatus::BadAddress)?;
        let port = status_port(address.port).ok_or(ServerStatus::Offline)?;
        let gateway = super::gateway().ok_or(ServerStatus::Unavailable)?;
        let url = gateway_url(&gateway.hub, &format!("{}:{port}", address.host))
            .ok_or(ServerStatus::Unavailable)?;
        let socket =
            GatewaySocket::open(&url, &gateway.session).map_err(|_| ServerStatus::Unavailable)?;
        Ok(Self {
            socket,
            hub: gateway.hub,
        })
    }

    /// Asks the status, again every `RESEND_EVERY` in case a request or its reply was lost, for
    /// `timeout` at most: the latency from the send of the request answered. The gateway that
    /// refuses the server, or cannot be reached, makes it `Unavailable`.
    pub async fn ask(&mut self, timeout: Duration) -> ServerStatus {
        let start = Instant::now();
        let deadline = start + timeout;
        let mut sent: Vec<(u64, Instant)> = Vec::new();
        let mut next_send = start;
        loop {
            for datagram in self.socket.receive() {
                let Some(reply) = StatusReply::decode(&datagram) else {
                    continue;
                };
                let Some(&(_, at)) = sent.iter().find(|(nonce, _)| *nonce == reply.nonce) else {
                    continue;
                };
                return if reply.protocol == PROTOCOL_ID {
                    ServerStatus::Online {
                        players: reply.players,
                        max_players: reply.max_players,
                        latency: at.elapsed(),
                    }
                } else {
                    ServerStatus::Incompatible
                };
            }
            if let Some(closed) = self.socket.closed() {
                // a gateway that would not carry it: no status in a page; else no answer
                return match closed.refusal(&self.hub) {
                    Some(_) => ServerStatus::Unavailable,
                    None => ServerStatus::Offline,
                };
            }
            let now = Instant::now();
            if now >= deadline {
                return ServerStatus::Offline;
            }
            // the latency counts from the send, not from the opening of the gateway
            let accepted = self.socket.accepted();
            if accepted && now >= next_send {
                let nonce = rand::random();
                self.socket.send(&StatusRequest { nonce }.encode());
                sent.push((nonce, Instant::now()));
                next_send = now + RESEND_EVERY;
            }
            let wake_at = if accepted {
                next_send.min(deadline)
            } else {
                deadline
            };
            let wait = wake_at.saturating_duration_since(Instant::now());
            future::or(self.socket.changed(), super::sleep(wait)).await;
        }
    }
}

/// The status of the server at `typed`, asked through the gateway.
pub async fn query_status(typed: String) -> ServerStatus {
    match StatusLine::open(&typed) {
        Ok(mut line) => line.ask(STATUS_TIMEOUT).await,
        Err(status) => status,
    }
}
