//! The whirr of a zipline: while the local player hangs from a cable (`Footwork::zip`), a loop of
//! its pulley, louder and higher as it slides faster. Its own loop, as the wind of a glide, on
//! the channel of the effects.

use bevy::audio::{AudioSinkPlayback, GlobalVolume, Volume};
use bevy::prelude::*;
use shared::players::constants::ZIP_TOP_SPEED;
use shared::players::Player;

use super::settings::{AudioSettings, Channel};
use super::sounds::{Sound, SoundLibrary};
use super::weather::{ease, sink_gain};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;

/// The volume of the whirr at the top speed of a zipline.
const LOUDEST: f32 = 0.8;
/// How fast the loop plays at rest and at the top speed: its pitch.
const SLOWEST: f32 = 0.6;
const FASTEST: f32 = 1.6;

/// The loop of the whirr, and its volume and speed before the channel's.
#[derive(Component)]
struct Whirr {
    volume: f32,
    speed: f32,
}

pub fn zipline_sound_plugin(app: &mut App) {
    app.add_systems(OnEnter(GameState::Game), spawn_whirr)
        .add_systems(OnExit(GameState::Game), silence_whirr)
        .add_systems(Update, play_whirr.run_if(in_state(GameState::Game)));
}

/// The volume and the playback speed of the whirr of a rider at `speed` blocks/s along its
/// cable, `None` when it rides none: silent at rest, growing with the speed to `LOUDEST`.
fn whirr_of(speed: Option<f32>) -> (f32, f32) {
    let Some(speed) = speed else {
        return (0., SLOWEST);
    };
    let share = (speed.abs() / ZIP_TOP_SPEED).clamp(0., 1.);
    (
        LOUDEST * share.sqrt(),
        SLOWEST + (FASTEST - SLOWEST) * share,
    )
}

/// Spawns the loop paused and silent, once: it is kept from a world to the next.
fn spawn_whirr(mut commands: Commands, library: Res<SoundLibrary>, loops: Query<(), With<Whirr>>) {
    if !loops.is_empty() {
        return;
    }
    let Some(source) = library
        .0
        .get(&Sound::ZiplineWhirr)
        .and_then(|variants| variants.first())
    else {
        return;
    };
    commands.spawn((
        AudioPlayer::new(source.clone()),
        PlaybackSettings::LOOP
            .with_volume(Volume::Linear(0.))
            .paused(),
        Whirr {
            volume: 0.,
            speed: SLOWEST,
        },
    ));
}

fn silence_whirr(mut loops: Query<(&mut Whirr, Option<&AudioSink>)>) {
    for (mut whirr, sink) in &mut loops {
        whirr.volume = 0.;
        if let Some(sink) = sink {
            sink.pause();
        }
    }
}

fn play_whirr(
    time: Res<Time>,
    settings: Res<AudioSettings>,
    global: Res<GlobalVolume>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut loops: Query<(&mut Whirr, Option<&mut AudioSink>)>,
) {
    let riding = player
        .single()
        .ok()
        .and_then(|player| player.footwork.zip.filter(|_| !player.is_dead()))
        .map(|zip| zip.speed);
    let (target, speed) = whirr_of(riding);
    let channel = settings.volume_of(Channel::Effects);
    for (mut whirr, sink) in &mut loops {
        whirr.volume = ease(whirr.volume, target, time.delta_secs());
        whirr.speed = ease(whirr.speed, speed, time.delta_secs());
        let Some(mut sink) = sink else {
            continue;
        };
        let volume = sink_gain(whirr.volume, channel, *global);
        if volume <= 0. {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        sink.set_volume(Volume::Linear(volume));
        sink.set_speed(whirr.speed);
        if sink.is_paused() {
            sink.play();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whirr_of_a_zipline_grows_louder_and_higher_with_its_speed() {
        assert_eq!(whirr_of(None).0, 0.);
        assert_eq!(whirr_of(Some(0.)).0, 0.);
        let (slow, fast) = (whirr_of(Some(5.)), whirr_of(Some(-20.)));
        assert!(slow.0 < fast.0 && slow.1 < fast.1);
        assert_eq!(whirr_of(Some(200.)), (LOUDEST, FASTEST));
    }
}
