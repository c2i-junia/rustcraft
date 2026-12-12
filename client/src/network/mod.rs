use bevy::prelude::*;
use bevy_renet::{RenetClient, RenetReceive};

use crate::state::{GameSet, GameState};
use buffered_client::{CurrentFrameInputs, PlayerTickInputsBuffer, SyncTime};

pub mod address;
pub mod buffered_client;
mod chat;
pub mod chunk_cache;
mod cleanup;
pub mod extensions;
pub mod friends;
pub mod gateway;
pub mod hosted;
mod inputs;
pub mod leave;
pub mod official;
pub mod prefetch;
pub mod prepare;
pub mod pump;
pub mod save;
pub mod session;
pub(crate) mod setup;
pub mod solo_player;
pub mod status;
pub mod transfer;
pub mod transport;
#[cfg(target_arch = "wasm32")]
pub mod web;
mod world;

pub use chat::*;
pub use cleanup::*;
pub use extensions::SendGameMessageExtension;
pub use inputs::*;
pub use setup::*;
pub use world::{DecodingChunkMessages, IncomingFeatureMessage};

/// Whether the server accepted the player: `ConnectionEstablished` or `FullyReady`.
pub fn authenticated(target: Res<TargetServer>) -> bool {
    matches!(
        target.state,
        TargetServerState::ConnectionEstablished | TargetServerState::FullyReady
    )
}

/// The connection to the server: the watch of the session being opened, the client buffers, the
/// polling of its messages, the upload of the player inputs and the stop of the embedded server.
/// The transport itself is set up by `add_base_netcode`.
pub fn network_plugin(app: &mut App) {
    session::session_plugin(app);
    leave::leave_plugin(app);
    transfer::transfer_plugin(app);
    friends::friends_plugin(app);
    prepare::prepare_plugin(app);
    #[cfg(target_arch = "wasm32")]
    web::plugin(app);
    app.init_resource::<CurrentPlayerProfile>()
        .init_resource::<DecodingChunkMessages>()
        .init_resource::<PlayerTickInputsBuffer>()
        .init_resource::<CurrentFrameInputs>()
        .init_resource::<SyncTime>()
        .init_resource::<UnacknowledgedInputs>()
        .add_message::<IncomingFeatureMessage>()
        .add_observer(network_failure_handler)
        // a session that ended before it connected (a name no server accepts, a world still
        // closing) has no connection: the last session's was removed when it ended
        .add_systems(
            Update,
            establish_authenticated_connection_to_server.run_if(
                in_state(GameState::PreGameLoading).and_then(resource_exists::<RenetClient>),
            ),
        )
        // the chunks around the spawn come in before the game; read every frame, as soon as
        // they arrive, rather than at the tick rate
        .add_systems(
            PreUpdate,
            poll_network_messages.after(RenetReceive).run_if(
                in_state(GameState::Game)
                    .or_else(in_state(GameState::PreGameLoading).and_then(authenticated)),
            ),
        )
        // right after the inputs of the frame are simulated, before the server's states are
        // taken (`GameSet::Reconciliation`)
        .add_systems(
            Update,
            upload_player_inputs_system
                .after(GameSet::Simulation)
                .before(GameSet::Reconciliation)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            finish_stopping_local_server.run_if(in_state(GameState::Menu)),
        )
        .add_systems(
            First,
            forget_the_saves_of_a_joined_server.run_if(resource_exists::<LocalSaves>),
        );
}
