//! The authenticated transport of the servers of the official network: netcode's secure connect
//! tokens. Such a server (a lobby or a game, `RealmConfig::netcode`) runs with
//! `ServerAuthentication::Secure` and a private key the hub gives it in its config; it lets in
//! only a client that shows a connect token the hub made with that key, for the account it plays
//! with and the address of that server, and the packets after the handshake are encrypted and
//! authenticated with the keys of the token. The hub hands a token out with the address of a
//! lobby (`GET /v1/network`) and with a place in a game or a lobby asked for by a server
//! (`POST /v1/network/queue`, `/lobby`), which then sends it to its player with the transfer.
//!
//! In JSON a token is the URL-safe base64 of its 2048 bytes (`encode_token`), and a private key
//! the hex of its 32 bytes (`identity::key_to_hex`).

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

/// The bytes of the private key of a server of the network.
pub const KEY_BYTES: usize = 32;
/// How long a connect token opens a connection after it was issued: the client joins at once,
/// after the status port of its server answers (`TRANSFER_TIMEOUT` of the game: 20 s).
pub const TOKEN_EXPIRE_SECS: u64 = 60;
/// How long a connection made with a token outlives a silent peer, as the 15 s of netcode's
/// unsecure tokens that the other servers take.
pub const TOKEN_TIMEOUT_SECS: i32 = 15;

/// The text form of the bytes of a connect token, as the JSON of the hub carries it.
pub fn encode_token(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// The bytes of a connect token from its text form; `None` when it is not base64.
pub fn decode_token(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim()).ok()
}

/// A connect token, in bytes, for the player of `account` (`identity::player_id`) to join the
/// server reached at `addresses` whose private key is `key`, issued at `now` (since the Unix
/// epoch): valid `TOKEN_EXPIRE_SECS`.
#[cfg(feature = "netcode")]
pub fn connect_token(
    key: &[u8; KEY_BYTES],
    account: &uuid::Uuid,
    addresses: Vec<std::net::SocketAddr>,
    now: std::time::Duration,
) -> Result<Vec<u8>, String> {
    let token = renetcode::ConnectToken::generate(
        now,
        crate::PROTOCOL_HASH,
        TOKEN_EXPIRE_SECS,
        crate::identity::player_id(account),
        TOKEN_TIMEOUT_SECS,
        addresses,
        None,
        key,
    )
    .map_err(|err| err.to_string())?;
    let mut bytes = Vec::with_capacity(2048);
    token.write(&mut bytes).map_err(|err| err.to_string())?;
    Ok(bytes)
}

#[cfg(all(test, feature = "netcode"))]
mod tests {
    use super::*;

    #[test]
    fn a_token_names_the_player_of_the_account_and_the_server() {
        let account = uuid::Uuid::from_u128(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10);
        let address: std::net::SocketAddr = "203.0.113.5:25000".parse().unwrap();
        let now = std::time::Duration::from_secs(1_000_000);
        let bytes = connect_token(&[7; KEY_BYTES], &account, vec![address], now).unwrap();
        assert_eq!(
            decode_token(&encode_token(&bytes)).as_deref(),
            Some(&bytes[..])
        );
        let token = renetcode::ConnectToken::read(&mut &bytes[..]).unwrap();
        assert_eq!(token.client_id, crate::identity::player_id(&account));
        assert_eq!(token.protocol_id, crate::PROTOCOL_HASH);
        assert_eq!(token.expire_timestamp, 1_000_000 + TOKEN_EXPIRE_SECS);
        assert_eq!(token.server_addresses[0], Some(address));
        assert_eq!(token.server_addresses[1], None);
    }
}
