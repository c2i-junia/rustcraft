//! The movers on the server (`shared::world::movers`): the mods set them, the clients are told
//! every one on joining and then what changed, at each world tick, and the movers ended long
//! enough ago are forgotten. The players they squeeze are kept a while for the mods to read
//! (`ServerWorldMap::squeezes`).

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::FeatureCodec;
use shared::messages::PlayerId;
use shared::messages::ServerToClientMessage;
use shared::world::{ChunkMap, MoverId, MoversMessage};

use crate::init::RealtimeTick;
use crate::network::extensions::SendGameMessageExtension;
use crate::world::data::ServerWorldMap;

/// How long a squeeze is kept for the mods, in real-time ticks: two seconds, more than the
/// timer of a mod ticked the least often waits.
pub const SQUEEZE_KEPT_TICKS: u64 = 120;

/// A player a mover pushed into a block or into another mover (`pushing::Push::squeezed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Squeeze {
    /// The real-time tick of the input it happened in.
    pub tick: u64,
    pub player: PlayerId,
    pub mover: MoverId,
}

/// `message` in the envelope of the features.
fn wrapped(message: &MoversMessage) -> Option<ServerToClientMessage> {
    match message.encode() {
        Ok(message) => Some(ServerToClientMessage::Feature(message)),
        Err(err) => {
            error!("{err}");
            None
        }
    }
}

/// The message that tells a client that joins every mover; none in a world without any.
pub fn all_movers(chunks: &ChunkMap) -> Option<ServerToClientMessage> {
    if chunks.movers().is_empty() {
        return None;
    }
    wrapped(&chunks.movers().all())
}

/// Forgets the movers and the squeezes of long ago, and sends what changed of the movers to
/// every player in the world.
pub fn broadcast_movers_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
    realtime: Option<Res<RealtimeTick>>,
) {
    if let Some(now) = realtime.map(|tick| tick.0) {
        world_map.chunks.movers_mut().prune(now);
        world_map
            .squeezes
            .retain(|squeeze| squeeze.tick + SQUEEZE_KEPT_TICKS > now);
    }
    let Some(message) = world_map
        .chunks
        .movers_mut()
        .take_changes()
        .and_then(|changes| wrapped(&changes))
    else {
        return;
    };
    for client in server.clients_id() {
        if world_map.players.contains_key(&client) {
            server.send_game_message(client, message.clone());
        }
    }
}
