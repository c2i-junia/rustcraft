//! What the client does when the system sends it to the background, as Android does when the
//! player goes to another app: a phone may then kill the game without a word. The world is saved
//! (that of a solo game: a server saves only for its owner), and the sound stops until the game
//! comes back. Bevy runs one last update as the app is suspended (`AppLifecycle::Suspended`), in
//! which the request leaves.

use bevy::audio::AudioSinkPlayback;
use bevy::prelude::*;
use bevy::window::AppLifecycle;
use bevy_renet::RenetClient;
use rc_audio::voices::MixMaster;

use crate::network::save::send_save_request_to_server;
use crate::state::GameState;

pub fn lifecycle_plugin(app: &mut App) {
    app.add_systems(Update, follow_the_lifecycle);
}

/// Whether the game is in the background, and what it did as it went there.
#[derive(Default)]
struct Background {
    /// The world was asked to save since the app was last running.
    saved: bool,
    /// The mix was playing, and was paused.
    muted: bool,
}

fn follow_the_lifecycle(
    mut lifecycle: MessageReader<AppLifecycle>,
    mut client: Option<ResMut<RenetClient>>,
    state: Res<State<GameState>>,
    mut mix: Query<&mut AudioSink, With<MixMaster>>,
    mut background: Local<Background>,
) {
    for event in lifecycle.read() {
        match event {
            AppLifecycle::WillSuspend | AppLifecycle::Suspended => {
                if !background.saved && *state.get() == GameState::Game {
                    if let Some(client) = client.as_mut().filter(|c| c.is_connected()) {
                        send_save_request_to_server(client);
                        background.saved = true;
                    }
                }
                for sink in &mut mix {
                    if !sink.is_paused() {
                        sink.pause();
                        background.muted = true;
                    }
                }
            }
            AppLifecycle::WillResume | AppLifecycle::Running => {
                background.saved = false;
                if std::mem::take(&mut background.muted) {
                    for sink in &mut mix {
                        sink.play();
                    }
                }
            }
            AppLifecycle::Idle => {}
        }
    }
}
