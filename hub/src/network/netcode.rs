//! The authenticated transport of the official network (`rustcraft_protocol::netcode`): each
//! start of a lobby or a game has a netcode private key of its own, which its server reads in its
//! config, and the hub hands out connect tokens made with it, for one account and that server,
//! with the places it gives (the lobby of `GET /v1/network`, those of the queue).
//!
//! The key is not stored: it is derived from the hash of the realm token of that start, which
//! the hub keeps and the server can prove it holds, so it changes with each start as the token
//! does, and dies with it. The tokens name the server by the addresses of `--realm-host`,
//! resolved once as the hub starts (`Hosting::ips`): a hub that cannot resolve it gives no key
//! and no token, and its servers run with the unauthenticated transport of the hosted worlds,
//! which it warns about.

use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rustcraft_protocol::{
    api::NetcodeConfig,
    identity::key_to_hex,
    netcode::{connect_token, encode_token, KEY_BYTES},
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::realms::Hosting;

/// What the key of a start is derived from, before the hash of its realm token.
const KEY_CONTEXT: &[u8] = b"rustcraft netcode private key v1\0";

/// The netcode private key of the start of a realm whose token hashes to `token_hash`.
pub fn private_key(token_hash: &[u8]) -> [u8; KEY_BYTES] {
    let mut hasher = Sha256::new();
    hasher.update(KEY_CONTEXT);
    hasher.update(token_hash);
    hasher.finalize().into()
}

/// The addresses of the realm in `slot`, which its tokens name.
fn addresses(hosting: &Hosting, slot: i16) -> Vec<SocketAddr> {
    let port = hosting.game_port(slot);
    // a token names 32 addresses at most
    hosting
        .ips
        .iter()
        .take(32)
        .map(|ip| SocketAddr::new(*ip, port))
        .collect()
}

/// The netcode setup of the realm in `slot` whose token hashes to `token_hash`, for its config;
/// `None` when the hub knows none of its addresses.
pub(crate) fn config(hosting: &Hosting, token_hash: &[u8], slot: i16) -> Option<NetcodeConfig> {
    let addresses = addresses(hosting, slot);
    if addresses.is_empty() {
        return None;
    }
    Some(NetcodeConfig {
        private_key: key_to_hex(&private_key(token_hash)),
        addresses: addresses.iter().map(SocketAddr::to_string).collect(),
    })
}

/// A connect token for `account` to the realm in `slot` whose token hashes to `token_hash`, in
/// its text form; `None` when the hub knows none of its addresses.
pub(crate) fn token(
    hosting: &Hosting,
    token_hash: &[u8],
    slot: i16,
    account: Uuid,
) -> Option<String> {
    let addresses = addresses(hosting, slot);
    if addresses.is_empty() {
        return None;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    match connect_token(&private_key(token_hash), &account, addresses, now) {
        Ok(bytes) => Some(encode_token(&bytes)),
        Err(err) => {
            tracing::error!(%account, err, "could not make a connect token");
            None
        }
    }
}

/// The address `host` is, when it is one (`203.0.113.5`, `::1` or `[::1]`), with no lookup.
pub fn literal_ips(host: &str) -> Vec<IpAddr> {
    let bare = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(host);
    bare.parse().into_iter().collect()
}

/// The addresses `host` names, looked up; none when it names none, with a warning: the official
/// network then runs without its authenticated transport.
pub async fn resolve(host: &str) -> Vec<IpAddr> {
    let literal = literal_ips(host);
    if !literal.is_empty() {
        return literal;
    }
    let mut ips: Vec<IpAddr> = match tokio::net::lookup_host((host, 0)).await {
        Ok(found) => found.map(|address| address.ip()).collect(),
        Err(err) => {
            tracing::warn!(host, %err, "cannot resolve --realm-host");
            Vec::new()
        }
    };
    ips.sort();
    ips.dedup();
    if ips.is_empty() {
        tracing::warn!(
            host,
            "--realm-host names no address: the servers of the official network run without the authenticated transport"
        );
    } else {
        tracing::info!(
            host,
            ?ips,
            "the connect tokens of the official network name these addresses"
        );
    }
    ips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_start_has_its_own_key_and_a_literal_host_is_its_address() {
        assert_ne!(private_key(&[1; 32]), private_key(&[2; 32]));
        assert_eq!(private_key(&[1; 32]), private_key(&[1; 32]));
        assert_eq!(
            literal_ips("203.0.113.5"),
            ["203.0.113.5".parse::<IpAddr>().unwrap()]
        );
        assert_eq!(literal_ips("[::1]"), ["::1".parse::<IpAddr>().unwrap()]);
        assert!(literal_ips("play.example").is_empty());
    }
}
