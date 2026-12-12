//! The hub's gateway, through which the game in a browser page reaches the game servers
//! (hub/README.md, "The gateway"): a WebSocket at `<hub>/v1/gateway?to=<host>:<port>`, whose
//! first message is the session of the account (`{"session": …}`), answered `{"ok":true}`, then
//! one binary message per UDP datagram each way. The netcode of the game crosses it unchanged.
//!
//! What the page and the desktop share of it: where a connection goes (`Route`), the address of
//! the gateway, its first messages, the meaning of its close codes, and the framing of the
//! relay of friends' worlds (`rustcraft_protocol::relay`), which a page speaks itself since it
//! has no bridge. The socket and the transport are in `network::web`.
#![cfg_attr(
    not(target_arch = "wasm32"),
    allow(
        dead_code,
        reason = "the page's transport uses it; the desktop's tests check it"
    )
)]

use rustcraft_protocol::relay::{Packet, PacketKind, RelayToken};

use super::address::parse_server_address;
use super::session::SessionOrigin;

/// The close codes of the gateway (hub/README.md, "The gateway").
pub mod close {
    /// No datagram either way for the idle time of the gateway.
    pub const IDLE: u16 = 4000;
    /// No session in time, another first message, or not a session of an active account.
    pub const SESSION: u16 = 4001;
    /// `to` is not a server the gateway reaches.
    pub const NOT_ALLOWED: u16 = 4003;
    /// The gateway is full, the address has too many connections, or sends too fast.
    pub const LIMITS: u16 = 4008;
}

/// Where a connection of the session goes, besides the address netcode is given: in a page,
/// the `host:port` the gateway sends its datagrams to, as the server list or the hub wrote it
/// (never resolved: a page has no DNS, the gateway resolves it), and the guest token of a
/// friend's world reached through the relay, whose packets are framed for it. The desktop
/// sends to the address it resolved, and its relay bridge frames the packets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Route {
    pub to: String,
    pub relay: Option<RelayToken>,
}

impl Route {
    /// The route of the session `origin`, whose server was resolved to `address`: the address
    /// of the server as typed (`SessionOrigin::Server::ip`), with the port the game's when it is
    /// left out, else `address` itself.
    pub fn of(origin: Option<&SessionOrigin>, address: std::net::SocketAddr) -> Self {
        let typed = match origin {
            Some(SessionOrigin::Server { ip, .. }) => parse_server_address(ip).ok(),
            _ => None,
        };
        Self {
            to: typed.map_or_else(|| address.to_string(), |typed| typed.to_string()),
            relay: None,
        }
    }

    /// A route to `address` itself.
    pub fn direct(address: std::net::SocketAddr) -> Self {
        Self {
            to: address.to_string(),
            relay: None,
        }
    }
}

/// The address of the gateway of the hub at `hub` (`https://hub.example`, as `--hub` takes it)
/// for the server `to` (`host:port`): `wss://hub.example/v1/gateway?to=host:port`. `None` when
/// `hub` is not an http(s) URL.
pub fn gateway_url(hub: &str, to: &str) -> Option<String> {
    let hub = rustcraft_protocol::hub_base(hub.trim());
    let base = if let Some(rest) = hub.strip_prefix("https://") {
        format!("wss://{rest}")
    } else {
        format!("ws://{}", hub.strip_prefix("http://")?)
    };
    // a host name, an IPv4 address and a port: nothing to escape but what a typo would bring
    let to: String = to
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b':' => {
                char::from(byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect();
    Some(format!("{base}/v1/gateway?to={to}"))
}

/// The first message of a connection: the session of the account, or an empty one without an
/// account, which only a gateway of a test takes.
pub fn session_message(session: &str) -> String {
    serde_json::json!({ "session": session }).to_string()
}

/// Whether `text`, a text message of the gateway, accepts the session: `{"ok":true}`.
pub fn accepts_session(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .is_ok_and(|answer| answer.get("ok") == Some(&serde_json::Value::Bool(true)))
}

/// How a connection of the gateway ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GatewayClose {
    /// The close code: the gateway's own (`close`), or the WebSocket's (1006 when the browser
    /// lost it or could not open it).
    pub code: u16,
    pub reason: String,
    /// Whether the WebSocket had opened: one that never did could not reach the hub, or was
    /// refused before the upgrade (a page of another origin, 403).
    pub opened: bool,
}

/// Why the gateway would not carry a connection, as the error card and the server list tell
/// it. A connection that ends otherwise (idle, the hub restarted, the network lost) is the
/// game's own `NoAnswer` or `ConnectionLost`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GatewayRefusal {
    /// 4003: the server is not one the gateway reaches (the worlds and the network of the hub,
    /// its relay): a page cannot join it.
    NotAllowed,
    /// 4001: the hub does not know the session: logged out, or expired.
    Session,
    /// 4008: too many connections, or too many datagrams in a second.
    Busy,
    /// The WebSocket never opened: the hub, at this host, cannot be reached from the page.
    Unreachable(String),
}

impl GatewayClose {
    /// Why the gateway of the hub `hub` refused the connection, if it did.
    pub fn refusal(&self, hub: &str) -> Option<GatewayRefusal> {
        match self.code {
            close::NOT_ALLOWED => Some(GatewayRefusal::NotAllowed),
            close::SESSION => Some(GatewayRefusal::Session),
            close::LIMITS => Some(GatewayRefusal::Busy),
            // a server silent for long, which the session tells as it would without a gateway
            close::IDLE => None,
            _ if !self.opened => Some(GatewayRefusal::Unreachable(
                rustcraft_protocol::hub_host(hub).to_string(),
            )),
            _ => None,
        }
    }
}

/// The netcode packet `payload` of the guest `token`, framed for the relay, into `out`: its
/// length, or `None` when it does not fit a relay packet.
pub fn frame_for_relay(token: RelayToken, payload: &[u8], out: &mut [u8]) -> Option<usize> {
    Packet::data(token, payload).encode_into(out)
}

/// A `Hello` or a `Close` of the guest `token` for the relay.
pub fn relay_control(token: RelayToken, kind: PacketKind) -> Option<Vec<u8>> {
    Packet::control(token, kind).encode()
}

/// What a datagram of the relay to the guest `token` brings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromRelay {
    /// A netcode packet, at this offset of the datagram to its end.
    Data(usize),
    /// The relay answered a `Hello`: the token works.
    Hello,
    /// The host closed the world to this guest, or the relay ended the session.
    Close,
    /// Not a packet of this guest: dropped.
    Other,
}

/// Reads a datagram of the relay to the guest `token`.
pub fn read_from_relay(token: RelayToken, datagram: &[u8]) -> FromRelay {
    match Packet::decode(datagram) {
        Some(packet) if packet.token == token => match packet.kind {
            PacketKind::Data => FromRelay::Data(datagram.len() - packet.payload.len()),
            PacketKind::Hello => FromRelay::Hello,
            PacketKind::Close => FromRelay::Close,
            // a page never says it can punch: no relay pairs it
            PacketKind::Candidates
            | PacketKind::Peer
            | PacketKind::Punch
            | PacketKind::PunchAck => FromRelay::Other,
        },
        _ => FromRelay::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcraft_protocol::relay::MAX_PACKET_BYTES;
    use std::net::SocketAddr;

    #[test]
    fn the_gateway_is_the_hub_over_websocket() {
        assert_eq!(
            gateway_url("https://hub.example/", "play.example:25000").as_deref(),
            Some("wss://hub.example/v1/gateway?to=play.example:25000")
        );
        assert_eq!(
            gateway_url("http://127.0.0.1:8090", "127.0.0.1:8000").as_deref(),
            Some("ws://127.0.0.1:8090/v1/gateway?to=127.0.0.1:8000")
        );
        // nothing of `to` can add a parameter or a path
        let url = gateway_url("https://hub.example", "a&b=c/d:1").unwrap();
        assert!(url.ends_with("?to=a%26b%3Dc%2Fd:1"), "{url}");
        assert_eq!(gateway_url("ftp://hub.example", "a:1"), None);
    }

    /// The gateway is given the server as the player or the hub wrote it, never an address a
    /// page could not have resolved.
    #[test]
    fn a_session_routes_to_its_server_as_typed() {
        let resolved: SocketAddr = "0.0.0.0:8000".parse().unwrap();
        let origin = |ip: &str| SessionOrigin::Server {
            name: "A server".into(),
            ip: ip.into(),
            address: resolved,
            realm: None,
            network: None,
        };
        let route = |ip: &str| Route::of(Some(&origin(ip)), resolved).to;
        assert_eq!(route("Play.Example.com"), "Play.Example.com:8000");
        assert_eq!(route("10.0.0.2:25001"), "10.0.0.2:25001");
        // a session without a typed address: the address it was given
        let world = SessionOrigin::World { name: "w".into() };
        assert_eq!(Route::of(Some(&world), resolved).to, "0.0.0.0:8000");
        assert_eq!(Route::of(None, resolved).to, "0.0.0.0:8000");
    }

    #[test]
    fn the_session_goes_first_and_only_ok_accepts_it() {
        let message: serde_json::Value = serde_json::from_str(&session_message("a\"b")).unwrap();
        assert_eq!(message["session"], "a\"b");
        assert!(accepts_session(r#"{"ok":true}"#));
        assert!(accepts_session(r#"{ "ok": true }"#));
        assert!(!accepts_session(r#"{"ok":false}"#));
        assert!(!accepts_session("ok"));
    }

    #[test]
    fn the_gateway_s_refusals_are_told_apart_from_a_lost_connection() {
        let closed = |code, opened| GatewayClose {
            code,
            reason: String::new(),
            opened,
        };
        let hub = "https://hub.example";
        assert_eq!(
            closed(close::NOT_ALLOWED, true).refusal(hub),
            Some(GatewayRefusal::NotAllowed)
        );
        assert_eq!(
            closed(close::SESSION, true).refusal(hub),
            Some(GatewayRefusal::Session)
        );
        assert_eq!(
            closed(close::LIMITS, true).refusal(hub),
            Some(GatewayRefusal::Busy)
        );
        // never opened: the hub cannot be reached
        assert_eq!(
            closed(1006, false).refusal(hub),
            Some(GatewayRefusal::Unreachable("hub.example".into()))
        );
        // idle, or lost on the way: the session's own failure
        assert_eq!(closed(close::IDLE, true).refusal(hub), None);
        assert_eq!(closed(1006, true).refusal(hub), None);
        assert_eq!(closed(1011, true).refusal(hub), None);
    }

    /// A page speaks the relay's packets as the guest bridge of the desktop does.
    #[test]
    fn a_guest_frames_its_packets_for_the_relay() {
        let token = RelayToken([7; 16]);
        let mut out = [0; MAX_PACKET_BYTES];
        let len = frame_for_relay(token, b"netcode", &mut out).unwrap();
        assert_eq!(
            read_from_relay(token, &out[..len]),
            FromRelay::Data(len - 7)
        );
        let FromRelay::Data(offset) = read_from_relay(token, &out[..len]) else {
            unreachable!()
        };
        assert_eq!(&out[offset..len], b"netcode");

        let hello = relay_control(token, PacketKind::Hello).unwrap();
        assert_eq!(read_from_relay(token, &hello), FromRelay::Hello);
        let close = relay_control(token, PacketKind::Close).unwrap();
        assert_eq!(read_from_relay(token, &close), FromRelay::Close);
        // another guest's packets, and what is not a packet, are dropped
        assert_eq!(
            read_from_relay(RelayToken([8; 16]), &hello),
            FromRelay::Other
        );
        assert_eq!(read_from_relay(token, b"short"), FromRelay::Other);
    }
}
