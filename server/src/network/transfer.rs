//! Sending a player to another server (`ServerToClientMessage::Transfer`): any system pushes the
//! player and the address into `PendingTransfers`, `/transfer` included, and the transfers are
//! sent once the tick is simulated. The client leaves this server by itself and joins the other
//! one with its usual proof; this server does not disconnect it, so a client that does not
//! follow (outside of a session of the official network) stays.

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use shared::messages::ServerToClientMessage;

use super::extensions::SendGameMessageExtension;
use crate::init::ServerLobby;

/// The players to send to another server, and the address of that server (`host:port`), in the
/// order they were asked. Sent and emptied in `ServerSet::Broadcast`.
#[derive(Resource, Debug, Default)]
pub struct PendingTransfers(Vec<(ClientId, String)>);

impl PendingTransfers {
    /// Sends the player of `client` to the server at `address` (`host:port`) at the end of the
    /// tick.
    pub fn push(&mut self, client: ClientId, address: impl Into<String>) {
        self.0.push((client, address.into()));
    }

    /// The transfers not sent yet.
    pub fn pending(&self) -> &[(ClientId, String)] {
        &self.0
    }
}

/// Tells each player of `PendingTransfers` still connected where to go.
pub fn send_transfers_system(
    mut transfers: ResMut<PendingTransfers>,
    mut server: ResMut<RenetServer>,
    lobby: Res<ServerLobby>,
) {
    for (client, address) in transfers.0.drain(..) {
        if !lobby.players.contains_key(&client) {
            debug!("Not transferring client {client} to {address}: it left");
            continue;
        }
        info!("Transferring client {client} to {address}");
        server.send_game_message(client, ServerToClientMessage::Transfer { address });
    }
}
