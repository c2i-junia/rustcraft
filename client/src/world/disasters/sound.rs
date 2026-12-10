//! The sounds of the disasters: loops, each heard from the disaster that makes it loudest (the
//! roar of a funnel and the clatter of what it carries, the rumble of an eruption and the hiss of
//! its lava, the roar of a wave and the rush of its water), louder the nearer and the stronger it
//! is, and heard far beyond the reach of the sounds of the blocks; the blasts of an eruption; the
//! blocks thrown crashing down.
//!
//! A loop is placed a step from the ears toward its disaster, so that it comes from its side,
//! and its volume is set here by the true distance, as the mix fades a sound out within 48 blocks
//! (`mix::MAX_DISTANCE`).

use bevy::audio::Volume;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rand::Rng;
use shared::world::disasters::{eruption, tornado, DisasterId, DisasterKind, DisasterSpec, Phase};

use super::debris::Flights;
use super::{smoothstep, ClientDisasters};
use crate::audio::mix::{Bus, REFERENCE_DISTANCE};
use crate::audio::settings::{AudioSettings, Channel};
use crate::audio::sounds::{DisasterSound, SoundLibrary};
use crate::audio::weather::{ease, sink_gain};
use crate::audio::{PlaySound, Sound, Voice, VoiceSink};
use crate::state::GameState;

/// The loops, one voice each.
const LOOPS: [DisasterSound; 6] = [
    DisasterSound::TornadoRoar,
    DisasterSound::TornadoDebris,
    DisasterSound::EruptionRumble,
    DisasterSound::LavaHiss,
    DisasterSound::TsunamiRoar,
    DisasterSound::RushingWater,
];

/// The volume of a loop at its loudest, before the channel's.
const LOUDEST: f32 = 1.0;

/// The most blocks heard crashing down in a frame, the nearest.
const MOST_CRASHES_PER_FRAME: usize = 3;

/// How long between two blasts of an erupting vent, in seconds.
const BLAST_INTERVAL: std::ops::Range<f32> = 5.0..14.0;

#[derive(Component)]
struct DisasterLoop {
    sound: DisasterSound,
    volume: f32,
}

pub fn disaster_sound_plugin(app: &mut App) {
    app.add_systems(OnEnter(GameState::Game), spawn_loops)
        .add_systems(OnExit(GameState::Game), silence_loops)
        .add_systems(
            Update,
            (play_loops, play_blasts, play_crashes)
                .after(super::debris::fly_debris)
                .run_if(in_state(GameState::Game)),
        );
}

/// How loud a sound heard `distance` blocks away is: whole within `close`, falling as the square
/// root of the distance beyond it, and faded out to nothing at `far`.
fn near(distance: f32, close: f32, far: f32) -> f32 {
    (close / distance.max(close)).sqrt() * (1.0 - smoothstep(far * 0.5, far, distance))
}

/// How loud the loop `sound` of the disaster `spec` is, `seconds` after it began and `distance`
/// blocks from it, from 0 to 1.
fn loudness(sound: DisasterSound, spec: &DisasterSpec, seconds: f32, distance: f32) -> f32 {
    let power = f32::from(spec.power);
    let phase = spec.phase_at(seconds);
    match (spec.kind, sound) {
        (DisasterKind::Tornado, DisasterSound::TornadoRoar) => {
            let (strength, _) = tornado::strength(spec, seconds);
            // the storm growls before the funnel comes down
            let storm = match phase {
                Some((Phase::Omen, progress)) => 0.25 * progress,
                Some((Phase::Scar, _)) | None => 0.0,
                Some(_) => 0.25,
            };
            let core = tornado::core_radius(spec);
            strength.max(storm) * near(distance, core * 2.0, 380.0 + 40.0 * power)
        }
        (DisasterKind::Tornado, DisasterSound::TornadoDebris) => {
            if !tornado::touching(spec, seconds) {
                return 0.0;
            }
            let (strength, _) = tornado::strength(spec, seconds);
            let reach = tornado::damage_radius(spec);
            strength * near(distance, reach, reach * 6.0)
        }
        (DisasterKind::Eruption, DisasterSound::EruptionRumble) => {
            let (_, strength) = eruption::column(spec, seconds);
            let quake = match phase {
                Some((Phase::Omen, progress)) => 0.4 * progress,
                _ => 0.0,
            };
            let cone = eruption::Cone::of(spec);
            strength.max(quake) * near(distance, cone.base_radius, 500.0 + 50.0 * power)
        }
        (DisasterKind::Eruption, DisasterSound::LavaHiss) => {
            let flowing = matches!(phase, Some((Phase::Peak | Phase::Wane, _)));
            if !flowing {
                return 0.0;
            }
            let (_, strength) = eruption::column(spec, seconds);
            let cone = eruption::Cone::of(spec);
            strength * near(distance, cone.crater_radius * 2.0, cone.base_radius * 1.6)
        }
        _ => 0.0,
    }
}

/// How loud the loop `sound` of a tsunami is at `ears`, and where from: the roar of the wave
/// heard from far, the rush of the water running past near.
fn water_loudness(sound: DisasterSound, shown: &super::Shown, ears: Vec3) -> (f32, Vec3) {
    let Some(field) = shown.disaster.water.as_deref() else {
        return (0.0, ears);
    };
    match sound {
        DisasterSound::TsunamiRoar => super::tsunami::loudest_water(field, ears, 40.0, 420.0),
        DisasterSound::RushingWater => super::tsunami::loudest_water(field, ears, 6.0, 40.0),
        _ => (0.0, ears),
    }
}

/// Where the sounds of a disaster come from, `seconds` after it began.
fn source(shown: &super::Shown, seconds: f32) -> Vec3 {
    let spec = shown.spec();
    let centre = shown.disaster.centre(seconds);
    let height = match spec.kind {
        DisasterKind::Eruption => eruption::Cone::of(spec).height * eruption::growth(spec, seconds),
        DisasterKind::Tornado | DisasterKind::Tsunami => 8.0,
    };
    Vec3::new(centre.x, spec.origin.y as f32 + height, centre.y)
}

/// A step from the ears toward `at`, where a voice is heard from that side at its own volume.
fn beside(ears: Vec3, at: Vec3) -> Vec3 {
    ears + (at - ears).normalize_or_zero() * REFERENCE_DISTANCE
}

fn ears(listener: &Query<&GlobalTransform, With<SpatialListener>>) -> Option<Vec3> {
    listener.iter().next().map(GlobalTransform::translation)
}

/// Spawns the loops paused and silent, once: they are kept from a world to the next.
fn spawn_loops(
    mut commands: Commands,
    library: Res<SoundLibrary>,
    loops: Query<(), With<DisasterLoop>>,
) {
    if !loops.is_empty() {
        return;
    }
    for sound in LOOPS {
        let Some(source) = library
            .0
            .get(&Sound::Disaster(sound))
            .and_then(|variants| variants.first())
        else {
            continue;
        };
        commands.spawn((
            Name::new("Disaster loop"),
            Voice::new(source.clone(), Bus::Effects),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.))
                .with_spatial(true)
                .paused(),
            Transform::default(),
            DisasterLoop { sound, volume: 0. },
        ));
    }
}

fn silence_loops(mut loops: Query<(&mut DisasterLoop, Option<&VoiceSink>)>) {
    for (mut sound, sink) in &mut loops {
        sound.volume = 0.;
        if let Some(sink) = sink {
            sink.pause();
        }
    }
}

/// Sets each loop to the disaster that makes it loudest, from its side.
fn play_loops(
    time: Res<Time>,
    settings: Res<AudioSettings>,
    disasters: Res<ClientDisasters>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    mut loops: Query<(&mut DisasterLoop, &mut Transform, Option<&mut VoiceSink>)>,
) {
    let ears = ears(&listener);
    let channel = settings.volume_of(Channel::Effects);
    for (mut sound, mut transform, sink) in &mut loops {
        let loudest = ears.and_then(|ears| {
            disasters
                .shown
                .iter()
                .filter_map(|shown| {
                    let seconds = disasters.seconds(shown.spec())?;
                    if shown.spec().kind == DisasterKind::Tsunami {
                        let (loud, at) = water_loudness(sound.sound, shown, ears);
                        return Some((loud * shown.presence, at));
                    }
                    let at = source(shown, seconds);
                    let distance = at.distance(ears);
                    let loud = loudness(sound.sound, shown.spec(), seconds, distance);
                    Some((loud * shown.presence, at))
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
        });
        let (target, at) = loudest.unwrap_or((0., Vec3::ZERO));
        sound.volume = ease(sound.volume, target * LOUDEST, time.delta_secs());
        if let Some(ears) = ears.filter(|_| target > 0.) {
            transform.translation = beside(ears, at);
        }
        let Some(mut sink) = sink else {
            continue;
        };
        let volume = sink_gain(sound.volume, channel);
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

/// The blasts of an eruption: one as the vent opens, then now and then while it erupts.
fn play_blasts(
    disasters: Res<ClientDisasters>,
    library: Res<SoundLibrary>,
    settings: Res<AudioSettings>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    mut next_blast: Local<HashMap<DisasterId, f32>>,
    mut commands: Commands,
) {
    let Some(ears) = ears(&listener) else {
        return;
    };
    let channel = settings.volume_of(Channel::Effects);
    let mut rng = rand::thread_rng();
    next_blast.retain(|id, _| disasters.shown.iter().any(|s| s.spec().id == *id));
    for shown in disasters.shown.iter().filter(|shown| !shown.ended) {
        let spec = shown.spec();
        if spec.kind != DisasterKind::Eruption {
            continue;
        }
        let Some(seconds) = disasters.seconds(spec) else {
            continue;
        };
        let erupting = matches!(spec.phase_at(seconds), Some((Phase::Rise | Phase::Peak, _)));
        let due = next_blast
            .entry(spec.id)
            .or_insert(spec.phase_start(Phase::Rise));
        if !erupting || seconds < *due {
            continue;
        }
        // a blast long past, as when the player joins mid-eruption, is not heard late
        let late = seconds - *due > 1.0;
        *due = seconds + rng.gen_range(BLAST_INTERVAL);
        if late {
            continue;
        }
        let at = source(shown, seconds);
        let cone = eruption::Cone::of(spec);
        let volume = sink_gain(near(at.distance(ears), cone.base_radius, 900.0), channel);
        let variants = library
            .0
            .get(&Sound::Disaster(DisasterSound::EruptionBlast));
        let Some(variants) = variants.filter(|v| !v.is_empty() && volume > 0.) else {
            continue;
        };
        let file = variants[rng.gen_range(0..variants.len())].clone();
        commands.spawn((
            Name::new("Eruption blast"),
            Voice::new(file, Bus::Effects),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(volume))
                .with_spatial(true),
            Transform::from_translation(beside(ears, at)),
        ));
    }
}

/// The blocks thrown that came down, the nearest few of each frame.
fn play_crashes(
    mut flights: ResMut<Flights>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let mut crashes = std::mem::take(&mut flights.crashes);
    if let Some(ears) = ears(&listener) {
        crashes.sort_by(|a, b| {
            a.distance_squared(ears)
                .total_cmp(&b.distance_squared(ears))
        });
    }
    for at in crashes.into_iter().take(MOST_CRASHES_PER_FRAME) {
        sounds.write(PlaySound::at(
            Sound::Disaster(DisasterSound::DebrisCrash),
            at,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::test_spec as spec;

    fn peak(spec: &DisasterSpec) -> f32 {
        spec.phase_start(Phase::Peak) + 1.0
    }

    #[test]
    fn a_disaster_is_heard_louder_near_and_at_its_height_and_not_at_all_far_off() {
        for kind in [DisasterKind::Tornado, DisasterKind::Eruption] {
            let spec = spec(kind, 3);
            let main = match kind {
                DisasterKind::Tornado => DisasterSound::TornadoRoar,
                _ => DisasterSound::EruptionRumble,
            };
            let at_peak = peak(&spec);
            let near = loudness(main, &spec, at_peak, 30.0);
            assert!(near > loudness(main, &spec, at_peak, 300.0), "{kind:?}");
            assert!(near > loudness(main, &spec, 1.0, 30.0), "{kind:?}");
            assert_eq!(loudness(main, &spec, at_peak, 10_000.0), 0.0, "{kind:?}");
            assert_eq!(loudness(main, &spec, -1.0, 30.0), 0.0, "{kind:?}");
        }
    }

    #[test]
    fn a_funnel_clatters_with_debris_only_while_it_touches_the_ground() {
        let spec = spec(DisasterKind::Tornado, 3);
        let omen = spec.phase_start(Phase::Omen) + 1.0;
        assert!(!tornado::touching(&spec, omen));
        assert_eq!(
            loudness(DisasterSound::TornadoDebris, &spec, omen, 10.0),
            0.0
        );
        assert!(loudness(DisasterSound::TornadoDebris, &spec, peak(&spec), 10.0) > 0.0);
        // a tornado never sounds as an eruption
        assert_eq!(
            loudness(DisasterSound::EruptionRumble, &spec, peak(&spec), 10.0),
            0.0
        );
    }
}
