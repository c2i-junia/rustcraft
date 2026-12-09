//! The gateway of the browser game (README.md, "The browser game"). A page cannot send UDP, so
//! the game in a browser opens a WebSocket, `GET /v1/gateway?to=<host>:<port>`, gives its
//! session in its first message, and the hub carries each binary message to that game server as
//! one datagram, and each datagram of the server back as one message, on a UDP socket of the
//! connection's own: each browser has an address of its own for the server, which sees nothing
//! else change. Only the servers the hub hands out are reached ([`Targets`]), within limits
//! ([`Limits`]).

mod connection;
pub mod targets;

use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use axum::{
    extract::{ws::WebSocketUpgrade, ConnectInfo, RawQuery, State},
    http::{header::ORIGIN, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use clap::Args;
use ipnet::IpNet;
use serde::Deserialize;
use sqlx::PgPool;

use crate::{
    ratelimit::{client_ip, subnet},
    web::WebOrigins,
};
pub use targets::{parse_allowed, parse_allowed_list, Allowed, Targets, Upstream};

/// The close codes of the gateway, besides the standard 1009 (a message larger than a datagram),
/// 1003 (a text message once the session is given) and 1011 (the hub failed).
pub mod close {
    /// No datagram either way for [`super::Limits::idle`].
    pub const IDLE: u16 = 4000;
    /// No first message with a live session in time, or one of an account that is not active.
    pub const UNAUTHORIZED: u16 = 4001;
    /// `to` is not a server the gateway may reach.
    pub const NOT_ALLOWED: u16 = 4003;
    /// Over a limit: too many connections, overall or from the address, or too many datagrams.
    pub const OVER_LIMIT: u16 = 4008;
}

/// The defaults of the limits.
pub const MAX_CONNECTIONS: usize = 500;
pub const MAX_PER_IP: usize = 16;
pub const MAX_DATAGRAM: usize = 1500;
pub const IDLE_SECS: u64 = 30;
pub const UP_PACKETS: u32 = 2000;
pub const UP_BYTES: u64 = 2 * 1024 * 1024;
/// How long the first message, the session, may take.
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(10);

/// The gateway's limits.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Connections at once, overall.
    pub max_connections: usize,
    /// Connections at once from an address (an IPv4 address, or an IPv6 /64).
    pub max_per_ip: usize,
    /// The largest datagram, either way: a larger message closes with 1009, a larger datagram of
    /// the server is dropped.
    pub max_datagram: usize,
    /// How long a connection lasts without a datagram either way.
    pub idle: Duration,
    /// How long the first message may take.
    pub auth_timeout: Duration,
    /// The datagrams and bytes a connection may send to its server in a second. The server's
    /// side has no cap: the chunks come at several MB/s in bursts.
    pub up_packets: u32,
    pub up_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_connections: MAX_CONNECTIONS,
            max_per_ip: MAX_PER_IP,
            max_datagram: MAX_DATAGRAM,
            idle: Duration::from_secs(IDLE_SECS),
            auth_timeout: AUTH_TIMEOUT,
            up_packets: UP_PACKETS,
            up_bytes: UP_BYTES,
        }
    }
}

/// The limits on the command line, of the hub and of `rustcraft-web-gateway`.
#[derive(Args, Clone, Debug)]
pub struct LimitArgs {
    /// The most connections of the gateway at once.
    #[arg(long, env = "HUB_GATEWAY_MAX_CONNECTIONS", default_value_t = MAX_CONNECTIONS)]
    pub gateway_max_connections: usize,
    /// The most connections of the gateway at once from an address (IPv4, or IPv6 /64).
    #[arg(long, env = "HUB_GATEWAY_MAX_PER_IP", default_value_t = MAX_PER_IP)]
    pub gateway_max_per_ip: usize,
    /// The largest datagram the gateway carries, either way, in bytes.
    #[arg(long, env = "HUB_GATEWAY_MAX_DATAGRAM", default_value_t = MAX_DATAGRAM)]
    pub gateway_max_datagram: usize,
    /// The seconds a connection of the gateway lasts without a datagram either way.
    #[arg(long, env = "HUB_GATEWAY_IDLE_SECS", default_value_t = IDLE_SECS)]
    pub gateway_idle_secs: u64,
    /// The datagrams a connection may send to its server in a second.
    #[arg(long, env = "HUB_GATEWAY_UP_PACKETS", default_value_t = UP_PACKETS)]
    pub gateway_up_packets: u32,
    /// The bytes a connection may send to its server in a second.
    #[arg(long, env = "HUB_GATEWAY_UP_BYTES", default_value_t = UP_BYTES)]
    pub gateway_up_bytes: u64,
}

impl LimitArgs {
    pub fn limits(&self) -> anyhow::Result<Limits> {
        if !(1..=65507).contains(&self.gateway_max_datagram) {
            anyhow::bail!("--gateway-max-datagram must be 1 to 65507 bytes");
        }
        if self.gateway_idle_secs == 0 {
            anyhow::bail!("--gateway-idle-secs must be 1 second at least");
        }
        Ok(Limits {
            max_connections: self.gateway_max_connections,
            max_per_ip: self.gateway_max_per_ip,
            max_datagram: self.gateway_max_datagram,
            idle: Duration::from_secs(self.gateway_idle_secs),
            auth_timeout: AUTH_TIMEOUT,
            up_packets: self.gateway_up_packets,
            up_bytes: self.gateway_up_bytes,
        })
    }
}

/// The gateway: who may open it, where it goes, its limits, and what it carried.
#[derive(Debug, Default)]
pub struct Gateway {
    pub origins: Arc<WebOrigins>,
    pub targets: Targets,
    pub limits: Limits,
    connections: Mutex<Connections>,
    pub totals: Totals,
}

/// The connections open, overall and by address.
#[derive(Debug, Default)]
struct Connections {
    open: usize,
    by_ip: HashMap<IpAddr, usize>,
}

/// What the gateway carried since the hub started; the bytes are the datagrams', either way.
#[derive(Debug, Default)]
pub struct Totals {
    pub opened: AtomicU64,
    pub up_bytes: AtomicU64,
    pub down_bytes: AtomicU64,
}

impl Totals {
    /// The bytes carried both ways.
    pub fn bytes(&self) -> u64 {
        self.up_bytes.load(Ordering::Relaxed) + self.down_bytes.load(Ordering::Relaxed)
    }
}

/// Why a connection is refused before its session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    NotAllowed,
    Full,
    TooManyFromAddress,
}

impl Refusal {
    fn close(self) -> (u16, &'static str) {
        match self {
            Refusal::NotAllowed => (
                close::NOT_ALLOWED,
                "The gateway does not reach this server.",
            ),
            Refusal::Full => (close::OVER_LIMIT, "The gateway is full. Try again later."),
            Refusal::TooManyFromAddress => {
                (close::OVER_LIMIT, "Too many connections from your address.")
            }
        }
    }
}

/// A connection counted as open until it is dropped.
pub(crate) struct Permit {
    gateway: Arc<Gateway>,
    address: IpAddr,
}

impl Drop for Permit {
    fn drop(&mut self) {
        let mut connections = self.gateway.connections.lock().unwrap();
        connections.open -= 1;
        if let Some(count) = connections.by_ip.get_mut(&self.address) {
            *count -= 1;
            if *count == 0 {
                connections.by_ip.remove(&self.address);
            }
        }
    }
}

impl Gateway {
    pub fn new(origins: Arc<WebOrigins>, targets: Targets, limits: Limits) -> Self {
        Self {
            origins,
            targets,
            limits,
            connections: Default::default(),
            totals: Default::default(),
        }
    }

    /// The connections open now, their session given or not yet.
    pub fn open(&self) -> usize {
        self.connections.lock().unwrap().open
    }

    /// Where `to` goes, and a place among the connections for `client`.
    fn admit(
        self: &Arc<Self>,
        client: IpAddr,
        to: Option<&str>,
    ) -> Result<(Permit, Upstream), Refusal> {
        let upstream = to
            .and_then(|to| self.targets.resolve(to))
            .ok_or(Refusal::NotAllowed)?;
        let address = subnet(client);
        let mut connections = self.connections.lock().unwrap();
        if connections.open >= self.limits.max_connections {
            return Err(Refusal::Full);
        }
        let from_address = connections.by_ip.get(&address).copied().unwrap_or(0);
        if from_address >= self.limits.max_per_ip {
            return Err(Refusal::TooManyFromAddress);
        }
        connections.by_ip.insert(address, from_address + 1);
        connections.open += 1;
        drop(connections);
        Ok((
            Permit {
                gateway: self.clone(),
                address,
            },
            upstream,
        ))
    }
}

/// What the route of the gateway needs.
#[derive(Clone)]
pub struct GatewayState {
    pub gateway: Arc<Gateway>,
    /// The database whose game sessions the first message must give; none for the gateway alone
    /// (`rustcraft-web-gateway`), which takes any session.
    pub sessions: Option<PgPool>,
    /// The reverse proxies whose `X-Forwarded-For` gives the browser's address.
    pub trusted_proxies: Arc<[IpNet]>,
}

/// `GET /v1/gateway`.
pub fn routes(state: GatewayState) -> Router {
    Router::new()
        .route("/v1/gateway", get(upgrade))
        .with_state(state)
}

#[derive(Deserialize)]
struct GatewayQuery {
    to: Option<String>,
}

/// The WebSocket is refused with 403 to a page of another origin. Every other refusal is a close
/// code, which a page can read, unlike the status of a failed upgrade.
async fn upgrade(
    State(state): State<GatewayState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let origin = headers.get(ORIGIN);
    if !origin.is_some_and(|origin| state.gateway.origins.allows(origin.as_bytes())) {
        tracing::debug!(origin = ?origin, "gateway: a page of another origin");
        return (
            StatusCode::FORBIDDEN,
            "Only the pages of the game may open the gateway.",
        )
            .into_response();
    }
    let to = query
        .and_then(|query| serde_urlencoded::from_str::<GatewayQuery>(&query).ok())
        .and_then(|query| query.to);
    let client = client_ip(peer.ip(), &headers, &state.trusted_proxies);
    let admission = state.gateway.admit(client, to.as_deref());
    // A message larger than a datagram is read and refused with 1009; this is the most read at
    // all, past which the WebSocket fails (and is closed with 1009 too).
    let most = (state.gateway.limits.max_datagram + 1).max(connection::MESSAGE_CAP);
    ws.read_buffer_size(connection::READ_BUFFER)
        .max_message_size(most)
        .max_frame_size(most)
        .on_upgrade(move |socket| connection::run(state, socket, to.unwrap_or_default(), admission))
}
