//! The address of a server as the player types it: a host name or an IPv4 address, and a port
//! that defaults to the game's.

use std::fmt::{self, Display};
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::net::ToSocketAddrs;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

use bevy::prelude::Resource;
use shared::DEFAULT_PORT;

/// The address of a server: its host, as typed, and its port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerAddress {
    pub host: String,
    pub port: u16,
}

impl Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

impl ServerAddress {
    /// The same for two addresses of the same server: the host in lower case and the port.
    pub fn key(&self) -> String {
        format!("{}:{}", self.host.to_ascii_lowercase(), self.port)
    }

    /// Whether the host is an IPv4 address, which joining does not need to look up.
    pub fn is_ip(&self) -> bool {
        self.host.parse::<Ipv4Addr>().is_ok()
    }
}

/// The most characters the address field takes.
pub const MAX_ADDRESS_LENGTH: usize = 64;
/// Shown under the address field once it has been typed into and emptied.
pub const EMPTY_ADDRESS: &str = "address.empty";
/// Shown under the address field when the typed text is not `host` or `host:port`.
pub const INVALID_ADDRESS: &str = "address.invalid";
/// Shown under the address field when the port is 0 or above 65535.
pub const INVALID_PORT: &str = "address.invalid_port";
/// Shown under the address field for an IPv6 address: the game socket is IPv4 only.
pub const IPV6_ADDRESS: &str = "address.ipv6";

/// The longest host name DNS allows.
const MAX_HOST_LENGTH: usize = 253;
/// The longest label, a part between dots, of a host name.
const MAX_LABEL_LENGTH: usize = 63;

/// Whether `host` is an IPv4 address or a host name: labels of ASCII letters, digits and `-`,
/// 1 to 63 characters, neither starting nor ending with `-`, joined by dots, the last one not
/// all digits (no top-level domain is numeric), so that a mistyped IPv4 address is refused.
fn is_valid_host(host: &str) -> bool {
    let is_label = |label: &str| {
        (1..=MAX_LABEL_LENGTH).contains(&label.len())
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    let numeric_top_level = host
        .rsplit('.')
        .next()
        .is_some_and(|label| label.bytes().all(|byte| byte.is_ascii_digit()));
    host.parse::<Ipv4Addr>().is_ok()
        || (host.len() <= MAX_HOST_LENGTH && host.split('.').all(is_label) && !numeric_top_level)
}

/// The address `typed` by the player, trimmed: `host` or `host:port`, the port 8000 when it is
/// left out. It is an error, the message to show, when it is empty, is not of this form, has a
/// port out of 1 to 65535, or is an IPv6 address, which the game cannot join.
pub fn parse_server_address(typed: &str) -> Result<ServerAddress, &'static str> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(EMPTY_ADDRESS);
    }
    if typed.starts_with('[') || typed.parse::<Ipv6Addr>().is_ok() {
        return Err(IPV6_ADDRESS);
    }
    let (host, port) = match typed.split_once(':') {
        None => (typed, DEFAULT_PORT),
        Some((host, port)) => {
            if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(INVALID_ADDRESS);
            }
            match port.parse::<u16>() {
                Ok(port) if port != 0 => (host, port),
                _ => return Err(INVALID_PORT),
            }
        }
    };
    if !is_valid_host(host) {
        return Err(INVALID_ADDRESS);
    }
    Ok(ServerAddress {
        host: host.to_string(),
        port,
    })
}

/// How the screens resolve an address to join: `resolve`, replaced by tests.
#[derive(Resource, Clone, Copy)]
pub struct AddressResolver(pub fn(&ServerAddress) -> io::Result<SocketAddr>);

impl Default for AddressResolver {
    fn default() -> Self {
        AddressResolver(resolve)
    }
}

/// The first IPv4 address of `address`. Blocks on DNS: call it from a thread.
#[cfg(not(target_arch = "wasm32"))]
pub fn resolve(address: &ServerAddress) -> io::Result<SocketAddr> {
    (address.host.as_str(), address.port)
        .to_socket_addrs()?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no IPv4 address for {}", address.host),
            )
        })
}

/// The address of `address` in a browser page, which has no DNS: an IPv4 address as it is,
/// a host name as the unspecified address with its port. The gateway of the hub resolves the
/// host as typed (`network::gateway::Route`), and netcode is never sent to this address.
#[cfg(target_arch = "wasm32")]
pub fn resolve(address: &ServerAddress) -> io::Result<SocketAddr> {
    let ip = address.host.parse().unwrap_or(Ipv4Addr::UNSPECIFIED);
    Ok(SocketAddr::from((ip, address.port)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(host: &str, port: u16) -> ServerAddress {
        ServerAddress {
            host: host.to_string(),
            port,
        }
    }

    fn key(typed: &str) -> String {
        parse_server_address(typed).unwrap().key()
    }

    #[test]
    fn an_address_is_a_host_and_an_optional_port() {
        assert_eq!(
            parse_server_address("10.0.0.2:8000"),
            Ok(address("10.0.0.2", 8000))
        );
        let named = parse_server_address(" play.Example.com ").unwrap();
        assert_eq!(named, address("play.Example.com", DEFAULT_PORT));
        assert_eq!(named.to_string(), "play.Example.com:8000");
        assert_eq!(
            parse_server_address("localhost:25565"),
            Ok(address("localhost", 25565))
        );
        assert_eq!(
            parse_server_address("a.b1"),
            Ok(address("a.b1", DEFAULT_PORT))
        );
    }

    #[test]
    fn bad_addresses_say_why() {
        let long_label = "x".repeat(64);
        let cases = [
            ("", crate::i18n::tr(EMPTY_ADDRESS)),
            ("   ", crate::i18n::tr(EMPTY_ADDRESS)),
            ("a b", crate::i18n::tr(INVALID_ADDRESS)),
            ("host:", crate::i18n::tr(INVALID_ADDRESS)),
            ("host:x", crate::i18n::tr(INVALID_ADDRESS)),
            (":8000", crate::i18n::tr(INVALID_ADDRESS)),
            ("-bad.com", crate::i18n::tr(INVALID_ADDRESS)),
            ("a..b", crate::i18n::tr(INVALID_ADDRESS)),
            (&long_label, crate::i18n::tr(INVALID_ADDRESS)),
            ("a_b.com", crate::i18n::tr(INVALID_ADDRESS)),
            ("999.1.1.1", crate::i18n::tr(INVALID_ADDRESS)),
            ("10.0.0", crate::i18n::tr(INVALID_ADDRESS)),
            ("8000", crate::i18n::tr(INVALID_ADDRESS)),
            ("1.2.3.4.5", crate::i18n::tr(INVALID_ADDRESS)),
            ("host:0", crate::i18n::tr(INVALID_PORT)),
            ("host:65536", crate::i18n::tr(INVALID_PORT)),
            ("::1", crate::i18n::tr(IPV6_ADDRESS)),
            ("[::1]:8000", crate::i18n::tr(IPV6_ADDRESS)),
        ];
        for (typed, said) in cases {
            assert_eq!(
                parse_server_address(typed).map_err(crate::i18n::tr),
                Err(said),
                "{typed:?}"
            );
        }
    }

    #[test]
    fn two_addresses_are_the_same_server_whatever_the_case_and_the_default_port() {
        assert_eq!(key(" LOCALHOST "), key("localhost:8000"));
        assert_ne!(key("a:8001"), key("a"));
    }

    #[test]
    fn a_host_name_resolves_to_an_ipv4_address() {
        assert_eq!(
            resolve(&address("localhost", 8000)).unwrap(),
            "127.0.0.1:8000".parse().unwrap()
        );
        assert_eq!(
            resolve(&address("10.0.0.2", 9)).unwrap(),
            "10.0.0.2:9".parse().unwrap()
        );
        assert!(resolve(&address("nowhere.invalid", 8000)).is_err());
    }
}
