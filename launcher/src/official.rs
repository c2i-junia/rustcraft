//! The official server: whether it is up, and which protocol it speaks, from the hub's public
//! `GET /v1/status` (no session needed). The launcher runs the build of that protocol.

use serde::Deserialize;

use crate::{index::Protocol, net};

pub const HUB_URL: &str = "https://hub.rustcraft.dev";
/// Reads the status of another hub: a test, or a hub of one's own.
pub const HUB_VARIABLE: &str = "RUSTCRAFT_LAUNCHER_HUB";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Official {
    pub network: Network,
    /// Missing from a hub older than the launcher: the version is then unknown.
    #[serde(default)]
    pub version: Option<Version>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Network {
    /// `asleep`, `starting` or `open`.
    #[serde(default)]
    pub lobby: String,
    #[serde(default)]
    pub players: u32,
    #[serde(default)]
    pub games: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Version {
    #[serde(default)]
    pub commit: Option<String>,
    pub protocol: Protocol,
}

impl Official {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }
    pub fn protocol_hash(&self) -> Option<u64> {
        self.version.as_ref()?.protocol.hash_value()
    }
}

pub fn fetch() -> Result<Official, net::Error> {
    let hub = std::env::var(HUB_VARIABLE).unwrap_or_else(|_| HUB_URL.to_string());
    Ok(Official::parse(&net::get_text(&format!(
        "{}/v1/status",
        hub.trim_end_matches('/')
    ))?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_of_an_older_hub_has_no_version() {
        let old = Official::parse(
            r#"{"network":{"lobby":"asleep","players":0,"games":0},"season":{"number":1}}"#,
        )
        .unwrap();
        assert_eq!(old.network.lobby, "asleep");
        assert_eq!(old.protocol_hash(), None);
    }

    #[test]
    fn the_status_gives_the_protocol_the_server_speaks() {
        let new = Official::parse(
            r#"{"network":{"lobby":"open","players":4,"games":1},
                "version":{"commit":"ba8bab002","protocol":{"id":166,"hash":"0x1b9bec6e9ab5d655"}}}"#,
        )
        .unwrap();
        assert_eq!(new.network.players, 4);
        assert_eq!(new.protocol_hash(), Some(0x1b9bec6e9ab5d655));
    }
}
