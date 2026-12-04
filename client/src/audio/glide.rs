//! The wind of a glide: while the local player glides on its elytra, a loop of the wind, the
//! louder as it goes faster. Its own loop, beside the weather's, on the channel of the effects.

use bevy::audio::{AudioSinkPlayback, GlobalVolume, Volume};
use bevy::prelude::*;
use shared::players::Player;

use super::settings::{AudioSettings, Channel};
use super::sounds::{Sound, SoundLibrary};
use super::weather::{ease, sink_gain};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;

/// The speed of a glide, in blocks/s, at which its wind is loudest: a dive.
const LOUDEST_SPEED: f32 = 50.0;
/// The volume of the wind of a glide at its loudest.
const LOUDEST: f32 = 0.9;

/// The loop of the wind of a glide, and its volume before the channel's.
#[derive(Component)]
struct GlideWind {
    volume: f32,
}

pub fn glide_sound_plugin(app: &mut App) {
    app.add_systems(OnEnter(GameState::Game), spawn_glide_wind)
        .add_systems(OnExit(GameState::Game), silence_glide_wind)
        .add_systems(Update, play_glide_wind.run_if(in_state(GameState::Game)));
}

/// The volume of the wind of a glide at `speed` blocks/s: none below a walk, growing with the
/// square of the speed to `LOUDEST`.
fn wind_volume(gliding: bool, speed: f32) -> f32 {
    if !gliding {
        return 0.;
    }
    let share = (speed / LOUDEST_SPEED).clamp(0., 1.);
    LOUDEST * share * share
}

/// Spawns the loop paused and silent, once: it is kept from a world to the next.
fn spawn_glide_wind(
    mut commands: Commands,
    library: Res<SoundLibrary>,
    loops: Query<(), With<GlideWind>>,
) {
    if !loops.is_empty() {
        return;
    }
    let Some(source) = library
        .0
        .get(&Sound::Wind)
        .and_then(|variants| variants.first())
    else {
        return;
    };
    commands.spawn((
        AudioPlayer::new(source.clone()),
        PlaybackSettings::LOOP
            .with_volume(Volume::Linear(0.))
            .paused(),
        GlideWind { volume: 0. },
    ));
}

fn silence_glide_wind(mut loops: Query<(&mut GlideWind, Option<&AudioSink>)>) {
    for (mut wind, sink) in &mut loops {
        wind.volume = 0.;
        if let Some(sink) = sink {
            sink.pause();
        }
    }
}

fn play_glide_wind(
    time: Res<Time>,
    settings: Res<AudioSettings>,
    global: Res<GlobalVolume>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut loops: Query<(&mut GlideWind, Option<&mut AudioSink>)>,
) {
    let target = player.single().map_or(0., |player| {
        wind_volume(player.is_gliding, player.velocity.length())
    });
    let channel = settings.volume_of(Channel::Effects);
    for (mut wind, sink) in &mut loops {
        wind.volume = ease(wind.volume, target, time.delta_secs());
        let Some(mut sink) = sink else {
            continue;
        };
        let volume = sink_gain(wind.volume, channel, *global);
        if volume <= 0. {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        sink.set_volume(Volume::Linear(volume));
        if sink.is_paused() {
            sink.play();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wind_of_a_glide_grows_with_its_speed() {
        assert_eq!(wind_volume(false, 40.), 0.);
        assert_eq!(wind_volume(true, 0.), 0.);
        assert!(wind_volume(true, 10.) < wind_volume(true, 30.));
        assert_eq!(wind_volume(true, 200.), LOUDEST);
    }
}
