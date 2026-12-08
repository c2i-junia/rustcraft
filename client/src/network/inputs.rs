use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::messages::{ClientToServerMessage, PlayerFrameInput};
use shared::INPUT_REDUNDANCY;

use super::buffered_client::PlayerTickInputsBuffer;
use super::SendGameMessageExtension;
use crate::player::OwnSync;

/// The inputs sent to the server that it has not acknowledged yet, oldest first, each with
/// the state the client predicted after it.
#[derive(Debug, Default, Resource)]
pub struct UnacknowledgedInputs(pub Vec<PlayerFrameInput>);

/// Sends the server the inputs of the frame as soon as they are simulated (after
/// `GameSet::Simulation`), on the unreliable channel of the inputs, each packet carrying with
/// them the `INPUT_REDUNDANCY` last inputs sent before that the server has not acknowledged: a
/// lost packet is made up by the next ones, a frame later, and never sent again. The server
/// skips the inputs it already has. A frame without a new input sends nothing.
pub fn upload_player_inputs_system(
    mut client: ResMut<RenetClient>,
    mut inputs: ResMut<PlayerTickInputsBuffer>,
    mut unacknowledged_inputs: ResMut<UnacknowledgedInputs>,
    sync: Option<Res<OwnSync>>,
) {
    if client.is_disconnected() {
        inputs.buffer.clear();
        unacknowledged_inputs.0.clear();
        return;
    }
    let Some(first_new) = inputs.buffer.first().map(|input| input.seq) else {
        return;
    };
    let frames = std::mem::take(&mut inputs.buffer);
    let acknowledged = sync.map_or(0, |sync| sync.acknowledged());
    // the last ones sent, oldest first
    let mut packet: Vec<PlayerFrameInput> = unacknowledged_inputs
        .0
        .iter()
        .rev()
        .filter(|input| input.seq > acknowledged && input.seq < first_new)
        .take(INPUT_REDUNDANCY)
        .cloned()
        .collect();
    packet.reverse();
    packet.extend(frames.iter().cloned());
    unacknowledged_inputs.0.extend(frames);
    client.send_game_message(ClientToServerMessage::PlayerInputs(packet));
}
