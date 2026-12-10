//! The air around the local player, in loops of their own beside the weather's, on the channel
//! of the effects: the wind of a glide on its wings, the louder as it goes faster; the hum of the
//! Veil Wings while they hover; the roar of a wind river while the player is in one; the roar of
//! the Rocket Boots while they thrust; the hiss of the jetpack while it pushes or brakes, the
//! louder as it pushes harder.

use bevy::audio::Volume;
use bevy::prelude::*;
use shared::players::Player;

use super::mix::Bus;
use super::settings::{AudioSettings, Channel};
use super::sounds::{Sound, SoundLibrary};
use super::voices::{Voice, VoiceSink};
use super::weather::{ease, sink_gain};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::world::ClientWorldMap;

/// The speed of a glide, in blocks/s, at which its wind is loudest: a dive.
const LOUDEST_SPEED: f32 = 50.0;
/// The volume of the wind of a glide at its loudest.
const LOUDEST: f32 = 0.9;

/// The volume of the hum of the Veil Wings' hover, and of a wind river at its strongest.
const HOVER_LOUDNESS: f32 = 0.6;
const RIVER_LOUDNESS: f32 = 0.8;
/// The volume of the roar of the Rocket Boots.
const ROCKET_LOUDNESS: f32 = 0.8;
/// The volume of the hiss of the jetpack at its full thrust.
pub const JET_LOUDNESS: f32 = 0.7;

/// What a loop plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Air {
    Glide,
    Hover,
    River,
    Rocket,
    Jet,
}

impl Air {
    const ALL: [Self; 5] = [
        Self::Glide,
        Self::Hover,
        Self::River,
        Self::Rocket,
        Self::Jet,
    ];

    fn sound(self) -> Sound {
        match self {
            Self::Glide => Sound::Wind,
            Self::Hover => Sound::VeilHover,
            Self::River => Sound::WindRiver,
            Self::Rocket => Sound::RocketRoar,
            Self::Jet => Sound::JetpackHiss,
        }
    }
}

/// A loop of the air, and its volume before the channel's.
#[derive(Component)]
struct GlideWind {
    air: Air,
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
    for air in Air::ALL {
        let Some(source) = library
            .0
            .get(&air.sound())
            .and_then(|variants| variants.first())
        else {
            continue;
        };
        commands.spawn((
            Voice::new(source.clone(), Bus::Effects),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.))
                .paused(),
            GlideWind { air, volume: 0. },
        ));
    }
}

fn silence_glide_wind(mut loops: Query<(&mut GlideWind, Option<&VoiceSink>)>) {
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
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world_map: Res<ClientWorldMap>,
    mut loops: Query<(&mut GlideWind, Option<&mut VoiceSink>)>,
) {
    let player = player.single().ok();
    let river = player
        .and_then(|player| {
            let rivers = world_map.blocks.wind_rivers()?;
            rivers.draught_at(player.position)
        })
        .map_or(0., |draught| draught.strength);
    let channel = settings.volume_of(Channel::Effects);
    for (mut wind, sink) in &mut loops {
        let target = player.map_or(0., |player| match wind.air {
            Air::Glide => wind_volume(player.is_gliding, player.velocity.length()),
            Air::Hover => HOVER_LOUDNESS * f32::from(u8::from(player.footwork.hovering)),
            Air::River => RIVER_LOUDNESS * river,
            Air::Rocket => ROCKET_LOUDNESS * f32::from(u8::from(player.footwork.rocketing)),
            Air::Jet => JET_LOUDNESS * player.footwork.jet_thrust.length().min(1.),
        });
        wind.volume = ease(wind.volume, target, time.delta_secs());
        let Some(mut sink) = sink else {
            continue;
        };
        let volume = sink_gain(wind.volume, channel);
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
