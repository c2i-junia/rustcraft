//! Where the gateway may carry datagrams: the `to` a page asks for, as the hub hands it to the
//! game, and where the hub reaches it. Nothing else: the gateway is no open proxy.

use std::{
    net::{IpAddr, SocketAddr},
    ops::RangeInclusive,
};

/// What `to` may name.
#[derive(Clone, Debug, Default)]
pub struct Targets {
    worlds: Option<Worlds>,
    relay: Option<Relay>,
    allowed: Vec<Allowed>,
}

/// The worlds' ports at `--realm-host`, reached at `--realm-probe-host`.
#[derive(Clone, Debug)]
struct Worlds {
    /// Lowercase.
    host: String,
    ports: RangeInclusive<u16>,
    reach: String,
}

/// The relay's public `host:port`, reached on the hub's own machine.
#[derive(Clone, Debug)]
struct Relay {
    /// Lowercase.
    host: String,
    port: u16,
    local: SocketAddr,
}

/// An address and its ports that `--gateway-allow` adds: `ip:port` or `ip:port-port`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allowed {
    ip: IpAddr,
    ports: RangeInclusive<u16>,
}

/// Where the hub sends the datagrams of a target: a host (a name or an address) and a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub host: String,
    pub port: u16,
}

impl Targets {
    /// The worlds of `slots` slots from `base_port` (slot `n`: its game on `base_port + 2n`, its
    /// status on the next port), named at `host` and reached at `reach`, as the probes reach them.
    pub fn with_worlds(mut self, host: &str, reach: &str, base_port: u16, slots: u16) -> Self {
        let last = u32::from(base_port) + 2 * u32::from(slots);
        if slots > 0 && last <= u32::from(u16::MAX) + 1 {
            self.worlds = Some(Worlds {
                host: host.trim().to_ascii_lowercase(),
                ports: base_port..=(last - 1) as u16,
                reach: reach.trim().to_owned(),
            });
        }
        self
    }

    /// The relay announced at `public` (`host:port`, as `--relay-public`), listening at `local`.
    pub fn with_relay(mut self, public: &str, local: SocketAddr) -> Self {
        if let Some((host, port)) = split(public) {
            self.relay = Some(Relay {
                host: host.to_ascii_lowercase(),
                port,
                local,
            });
        }
        self
    }

    /// Adds addresses that `to` may name literally, reached as they are.
    pub fn with_allowed(mut self, allowed: impl IntoIterator<Item = Allowed>) -> Self {
        self.allowed.extend(allowed);
        self
    }

    /// Where the datagrams to `to` go, or none when the gateway may not reach it.
    pub fn resolve(&self, to: &str) -> Option<Upstream> {
        let (host, port) = split(to)?;
        if let Some(relay) = &self.relay {
            if port == relay.port && host.eq_ignore_ascii_case(&relay.host) {
                return Some(Upstream {
                    host: relay.local.ip().to_string(),
                    port: relay.local.port(),
                });
            }
        }
        if let Some(worlds) = &self.worlds {
            if worlds.ports.contains(&port) && host.eq_ignore_ascii_case(&worlds.host) {
                return Some(Upstream {
                    host: worlds.reach.clone(),
                    port,
                });
            }
        }
        let ip = literal_ip(host)?;
        self.allowed
            .iter()
            .any(|allowed| allowed.ip == ip && allowed.ports.contains(&port))
            .then(|| Upstream {
                host: ip.to_string(),
                port,
            })
    }
}

/// `host:port`, the port a number above 0; an IPv6 address in brackets.
fn split(text: &str) -> Option<(&str, u16)> {
    let (host, port) = text.trim().rsplit_once(':')?;
    let port: u16 = port.parse().ok().filter(|port| *port > 0)?;
    (!host.is_empty()).then_some((host, port))
}

/// The address of `host`, written as one: `127.0.0.1`, `[::1]`.
fn literal_ip(host: &str) -> Option<IpAddr> {
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    host.parse::<IpAddr>().ok().map(|ip| ip.to_canonical())
}

/// Parses one target of `--gateway-allow`: `ip:port` or `ip:port-port`.
pub fn parse_allowed(text: &str) -> anyhow::Result<Allowed> {
    let wrong = || {
        anyhow::anyhow!(
            "{text} is not ip:port or ip:port-port, such as 127.0.0.1:8000 or [::1]:25000-25039"
        )
    };
    let (host, ports) = text.trim().rsplit_once(':').ok_or_else(wrong)?;
    let ip = literal_ip(host).ok_or_else(wrong)?;
    let port = |text: &str| text.parse::<u16>().ok().filter(|port| *port > 0);
    let ports = match ports.split_once('-') {
        Some((first, last)) => port(first).zip(port(last)).filter(|(a, b)| a <= b),
        None => port(ports).map(|port| (port, port)),
    }
    .ok_or_else(wrong)?;
    Ok(Allowed {
        ip,
        ports: ports.0..=ports.1,
    })
}

/// Parses `--gateway-allow`, its empty items left out.
pub fn parse_allowed_list<S: AsRef<str>>(
    items: impl IntoIterator<Item = S>,
) -> anyhow::Result<Vec<Allowed>> {
    items
        .into_iter()
        .filter(|item| !item.as_ref().trim().is_empty())
        .map(|item| parse_allowed(item.as_ref()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upstream(host: &str, port: u16) -> Option<Upstream> {
        Some(Upstream {
            host: host.into(),
            port,
        })
    }

    #[test]
    fn the_worlds_are_their_slots_ports_at_the_realm_host_reached_at_the_probe_host() {
        let slots = 3;
        let targets = Targets::default().with_worlds("Play.Example", "172.30.80.1", 25000, slots);
        let last = 25000 + 2 * slots - 1;
        // the game port of slot 0 and the status port of the last slot
        assert_eq!(
            targets.resolve("play.example:25000"),
            upstream("172.30.80.1", 25000)
        );
        assert_eq!(
            targets.resolve(&format!("PLAY.example:{last}")),
            upstream("172.30.80.1", last)
        );
        assert_eq!(targets.resolve("play.example:24999"), None);
        assert_eq!(targets.resolve(&format!("play.example:{}", last + 1)), None);
        assert_eq!(targets.resolve("other.example:25000"), None);
        assert_eq!(
            targets.resolve("172.30.80.1:25000"),
            None,
            "only by its name"
        );
        for wrong in [
            "play.example",
            "play.example:",
            ":25000",
            "play.example:x",
            "",
        ] {
            assert_eq!(targets.resolve(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_relay_is_its_public_address_reached_on_the_hub() {
        let local: SocketAddr = "127.0.0.1:24000".parse().unwrap();
        let targets = Targets::default()
            .with_worlds("play.example", "172.30.80.1", 25000, 20)
            .with_relay("play.example:24000", local);
        assert_eq!(
            targets.resolve("play.example:24000"),
            upstream("127.0.0.1", 24000)
        );
        assert_eq!(targets.resolve("play.example:24001"), None);
        assert_eq!(Targets::default().resolve("play.example:24000"), None);
    }

    #[test]
    fn allowed_addresses_are_reached_as_they_are_and_nothing_else() {
        let targets = Targets::default()
            .with_allowed(parse_allowed_list(["127.0.0.1:8000", " [::1]:9000-9002 ", ""]).unwrap());
        assert_eq!(
            targets.resolve("127.0.0.1:8000"),
            upstream("127.0.0.1", 8000)
        );
        assert_eq!(targets.resolve("127.0.0.1:8001"), None);
        assert_eq!(targets.resolve("[::1]:9002"), upstream("::1", 9002));
        assert_eq!(targets.resolve("[::1]:9003"), None);
        assert_eq!(targets.resolve("localhost:8000"), None, "only addresses");
        assert_eq!(targets.resolve("10.0.0.1:8000"), None);
    }

    #[test]
    fn a_wrong_allowed_target_is_refused() {
        for wrong in [
            "127.0.0.1",
            "localhost:8000",
            "127.0.0.1:0",
            "127.0.0.1:9000-8000",
            "127.0.0.1:x",
            "::1:8000-",
        ] {
            assert!(parse_allowed(wrong).is_err(), "{wrong}");
        }
    }
}
