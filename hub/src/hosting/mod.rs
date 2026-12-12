//! Worlds opened from solo to friends, through the relay (`rustcraft_protocol::relay`). The
//! host asks for a session (`POST /v1/hosting`) and gets a code and its token; a friend types
//! the code (`POST /v1/hosting/join`) and gets a guest token. Both bridges then talk UDP to the
//! relay, which forwards the game's packets between them, checking the tokens and where they come
//! from. Everything is in memory: a restart of the hub ends every session.
//!
//! The relay is also where a pair meets to go direct (`rustcraft_protocol::relay::punch`): a
//! bridge that can punch says where it is on its own network, and once the host and a guest
//! did, the relay tells each where the other may be reached and the id of their punches
//! ([`Sessions::route`]). The game's packets then go straight between them where their NATs let
//! them, and through the relay otherwise, as before. A bridge or a relay of before drops these
//! packets, and the pair stays on the relay.
//!
//! The relay runs only when the hub knows its public address (`--relay-public`); the routes
//! answer `relay_unavailable` otherwise. The routes hand out that address, so the relay may run
//! elsewhere one day without the clients knowing.

pub mod history;
pub mod limits;
#[cfg(test)]
mod nat_tests;
pub mod relay;
mod routes;
pub mod server;

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

use tokio::net::UdpSocket;

use crate::ratelimit::HostingJoinLimiter;
pub use relay::{
    ClosedSession, Flow, FriendSession, GuestSnapshot, Limits, Outgoing, Refusal, Refusals,
    RelaySnapshot, SessionSnapshot, Sessions, Totals,
};
pub use routes::routes;

/// The relay's options.
#[derive(Clone, Debug)]
pub struct RelayConfig {
    /// The address announced to the bridges, `host:port`.
    pub public: String,
    pub max_sessions: usize,
}

/// The relay, as the routes and its UDP task share it.
pub struct Relay {
    /// `None`: no relay.
    public: Option<String>,
    sessions: Mutex<Sessions>,
    socket: OnceLock<Arc<UdpSocket>>,
    pub joins: HostingJoinLimiter,
    /// The limits of the command line, which an admin's take the place of.
    defaults: Limits,
    /// When the hub started: the totals count from then.
    started_at: time::OffsetDateTime,
}

impl Default for Relay {
    /// No relay.
    fn default() -> Self {
        Self::new(None)
    }
}

impl Relay {
    pub fn new(config: Option<RelayConfig>) -> Self {
        let max_sessions = config
            .as_ref()
            .map_or(relay::MAX_SESSIONS, |c| c.max_sessions);
        Self {
            public: config.map(|c| c.public),
            sessions: Mutex::new(Sessions::new(max_sessions)),
            socket: OnceLock::new(),
            joins: HostingJoinLimiter::default(),
            defaults: Limits::defaults(max_sessions),
            started_at: time::OffsetDateTime::now_utc(),
        }
    }

    /// The limits of the command line.
    pub fn defaults(&self) -> Limits {
        self.defaults
    }

    /// When the hub started, which the totals count from.
    pub fn started_at(&self) -> time::OffsetDateTime {
        self.started_at
    }

    /// Ends the session of `host`, as `DELETE /v1/hosting` does: its friends are told, the host
    /// plays on alone. Whether it had one.
    pub fn end(&self, host: uuid::Uuid) -> bool {
        let mut out = Vec::new();
        let ended = self.with_sessions(|sessions| {
            let open = sessions.is_open(host);
            sessions.close(host, Instant::now(), &mut out);
            open
        });
        self.send_now(&out);
        ended
    }

    /// The address announced to the bridges, when there is a relay.
    pub fn public(&self) -> Option<&str> {
        self.public.as_deref()
    }

    /// Its sessions and totals now, for the web admin: never a code nor a token, and what
    /// crossed, never what. `enabled` is false on a hub without a relay.
    pub fn snapshot(&self) -> RelaySnapshot {
        let mut snapshot = self.with_sessions(|sessions| sessions.snapshot(Instant::now()));
        snapshot.enabled = self.public.is_some();
        snapshot
    }

    /// The sessions where one of `accounts` is the host or a guest, as the friends' lists read
    /// them ([`Sessions::friends_of`]).
    pub fn friends_of(&self, accounts: &[uuid::Uuid]) -> Vec<FriendSession> {
        self.with_sessions(|sessions| sessions.friends_of(accounts))
    }

    /// Works on the sessions; never across an `await`.
    pub fn with_sessions<T>(&self, f: impl FnOnce(&mut Sessions) -> T) -> T {
        f(&mut self.sessions.lock().unwrap())
    }

    /// Sends control packets from outside the UDP task (a session closed by a route), at once
    /// and at best: a full socket buffer drops them, and the peers time out instead.
    pub fn send_now(&self, out: &[Outgoing]) {
        let Some(socket) = self.socket.get() else {
            return;
        };
        for outgoing in out {
            if let (Some(bytes), Outgoing::Control { to, .. } | Outgoing::Peer { to, .. }) =
                (relay::encode_outgoing(outgoing), outgoing)
            {
                let _ = socket.try_send_to(&bytes, *to);
            }
        }
    }
}

/// Parses `--relay-public`: `host:port`, the port a number.
pub fn parse_public(text: &str) -> anyhow::Result<String> {
    let text = text.trim();
    let valid = text
        .rsplit_once(':')
        .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok_and(|p| p > 0));
    if !valid {
        anyhow::bail!("--relay-public must be host:port, such as relay.example.org:24000");
    }
    Ok(text.to_owned())
}

/// Where the relay listens: every IPv4 address, on `port`.
pub fn listen_address(port: u16) -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_public_address_needs_a_port() {
        assert_eq!(
            parse_public(" relay.example:24000 ").unwrap(),
            "relay.example:24000"
        );
        assert_eq!(
            parse_public("[2001:db8::1]:24000").unwrap(),
            "[2001:db8::1]:24000"
        );
        assert!(parse_public("relay.example").is_err());
        assert!(parse_public("relay.example:0").is_err());
        assert!(parse_public(":24000").is_err());
        assert!(parse_public("relay.example:huge").is_err());
    }
}
