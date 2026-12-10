//! The sound engine of the game: the sounds and their files (`sounds`), what asks for one
//! (`playback::PlaySound`), and the mix every sound plays through (`mix`, `voices`), on a bus and
//! under a limiter. It knows the content of `shared` (a block, a creature), not the client: the
//! triggers, which read the game and ask for the sounds, are `client/src/audio/`.

use bevy::audio::AddAudioSource;
use bevy::prelude::*;

pub mod decoded;
pub mod mix;
pub mod playback;
#[cfg(test)]
mod scenes;
pub mod settings;
pub mod sounds;
pub mod voices;

/// The mix, its voices, and what the messages that ask for a sound need. The client runs the
/// systems that answer them (`playback::play_sounds`, `playback::play_named_sounds`) after its
/// triggers, so that a sound plays on the frame it is asked for.
pub fn engine_plugin(app: &mut App) {
    app.add_audio_source::<mix::MixBus>()
        .add_plugins(voices::voices_plugin)
        .add_message::<playback::PlaySound>()
        .add_message::<playback::PlayNamedSound>()
        .init_asset::<decoded::DecodedSound>()
        .init_resource::<decoded::DecodedSounds>()
        .init_resource::<sounds::NamedSounds>();
}
