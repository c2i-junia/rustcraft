//! The whoomp of a gravity turning (`shared::world::crystals`): the local player's, as it
//! predicts it, and the other players', heard where they are.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::gravity::Gravity;
use shared::messages::PlayerId;
use shared::players::Player;

use super::playback::PlaySound;
use super::sounds::Sound;
use crate::player::{CurrentPlayerMarker, LocalPlayerMoved};

/// A whoomp for each frame of the local player in which its gravity turned.
pub fn local_gravity_turns(
    mut moves: MessageReader<LocalPlayerMoved>,
    mut sounds: MessageWriter<PlaySound>,
) {
    for moved in moves.read() {
        if moved.from.gravity != moved.to.gravity {
            sounds.write(PlaySound::here(Sound::GravityTurn));
        }
    }
}

/// A whoomp where another player is when its gravity turned.
pub fn other_players_gravity_turns(
    players: Query<&Player, Without<CurrentPlayerMarker>>,
    mut last: Local<HashMap<PlayerId, Gravity>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    last.retain(|id, _| players.iter().any(|player| player.id == *id));
    for player in &players {
        let before = last.insert(player.id, player.gravity);
        if before.is_some_and(|before| before != player.gravity) {
            sounds.write(PlaySound::at(Sound::GravityTurn, player.position));
        }
    }
}
