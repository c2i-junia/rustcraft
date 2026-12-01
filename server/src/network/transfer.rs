//! Sending a player to another server (`ServerToClientMessage::Transfer`): any system pushes the
//! player and the address into `PendingTransfers`, `/transfer` included, and the transfers are
//! sent once the tick is simulated. The client leaves this server by itself and joins the other
//! one with its usual proof; this server does not disconnect it, so a client that does not
//! follow (outside of a session of the official network) stays.
//!
//! A server of the official network runs the authenticated transport (`init::NetcodeSecure`),
//! and so do the servers it sends players to: a transfer from it carries the connect token the
//! hub issued with the place it gave (`POST /v1/network/queue`, `/lobby`), without which the
//! other server would not let the player in. Such a server refuses a transfer without a token,
//! `/transfer` included: its operators cannot send a player anywhere the hub did not place it.

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;

use super::extensions::SendGameMessageExtension;
use crate::init::ServerLobby;

/// A player to send to another server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub client: ClientId,
    /// The address of the other server, `host:port`.
    pub address: String,
    /// The netcode connect token of the player for that server, from the hub.
    pub connect_token: Option<Vec<u8>>,
}

/// Why a transfer was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferRefused {
    /// This server runs the authenticated transport of the official network, and the transfer
    /// has no connect token: the hub did not place the player there.
    NoToken,
}

/// The players to send to another server, in the order they were asked. Sent and emptied in
/// `ServerSet::Broadcast`.
#[derive(Resource, Debug, Default)]
pub struct PendingTransfers {
    transfers: Vec<Transfer>,
    /// Whether a transfer needs a connect token: on a server of the official network.
    needs_token: bool,
}

impl PendingTransfers {
    /// The transfers of a server of the official network, which all need a connect token.
    pub fn with_tokens() -> Self {
        Self {
            transfers: Vec::new(),
            needs_token: true,
        }
    }

    /// Whether a transfer from this server needs a connect token.
    pub fn needs_token(&self) -> bool {
        self.needs_token
    }

    /// Sends the player of `client` to the server at `address` (`host:port`) at the end of the
    /// tick, with the connect token the hub issued for it there. Refused without a token on a
    /// server of the official network.
    pub fn push(
        &mut self,
        client: ClientId,
        address: impl Into<String>,
        connect_token: Option<Vec<u8>>,
    ) -> Result<(), TransferRefused> {
        if self.needs_token && connect_token.is_none() {
            return Err(TransferRefused::NoToken);
        }
        self.transfers.push(Transfer {
            client,
            address: address.into(),
            connect_token,
        });
        Ok(())
    }

    /// The transfers not sent yet.
    pub fn pending(&self) -> &[Transfer] {
        &self.transfers
    }
}

/// Tells each player of `PendingTransfers` still connected where to go.
pub fn send_transfers_system(
    mut transfers: ResMut<PendingTransfers>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
) {
    for transfer in transfers.transfers.drain(..) {
        let Transfer {
            client,
            address,
            connect_token,
        } = transfer;
        if !lobby.players.contains_key(&client) {
            debug!("Not transferring client {client} to {address}: it left");
            continue;
        }
        info!("Transferring client {client} to {address}");
        server.send_game_message(
            client,
            ServerToClientMessage::Transfer {
                address,
                connect_token,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_of_the_network_takes_only_transfers_with_a_token() {
        let mut plain = PendingTransfers::default();
        assert_eq!(plain.push(1, "play.example:25002", None), Ok(()));
        let mut secure = PendingTransfers::with_tokens();
        assert_eq!(
            secure.push(1, "play.example:25002", None),
            Err(TransferRefused::NoToken)
        );
        assert!(secure.pending().is_empty());
        assert_eq!(
            secure.push(1, "play.example:25002", Some(vec![1, 2])),
            Ok(())
        );
        assert_eq!(
            secure.pending()[0].connect_token.as_deref(),
            Some(&[1, 2][..])
        );
    }
}
