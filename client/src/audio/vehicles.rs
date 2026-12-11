//! The sounds of the vehicles (`docs/rfcs/vehicles.md`, Client), in loops of their own on the
//! channel of the effects: the engine, the propellers and the thrusters (and, louder, the
//! rocket nozzles, on the thrusters' loop) of the vehicles at work
//! near the local player, the loudest of each heard, louder and higher with its throttle; an
//! engine idling under its driver; the wind past the vehicle the player is aboard, with its
//! speed. And the crash of the blocks an impact tears off (`VehicleNews::Torn`).

use bevy::audio::Volume;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::messages::vehicle::VehicleNews;
use shared::players::Player;
use shared::vehicles::parts::{parts_of, PartKind};
use shared::vehicles::{aboard::helm_of, Vehicle, VehicleId};

use super::mix::Bus;
use super::playback::PlaySound;
use super::settings::{AudioSettings, Channel};
use super::sounds::{Sound, SoundLibrary};
use super::voices::{Voice, VoiceSink};
use super::weather::{ease, sink_gain};
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::vehicles::VehicleNewsSeen;
use crate::world::ClientWorldMap;

/// How far a vehicle at work is heard, in blocks from its box.
const HEARD_FROM: f32 = 48.0;
/// The volume of an engine idling under its driver, and at full throttle.
const ENGINE_IDLE: f32 = 0.25;
const ENGINE_FULL: f32 = 0.8;
/// The volume of the propellers and of the thrusters at full throttle.
const PROPELLER_FULL: f32 = 0.6;
const THRUSTER_FULL: f32 = 0.8;
/// The volume of the rocket nozzles at full throttle: their roar is the thrusters', louder.
const NOZZLE_FULL: f32 = 1.0;
/// The speed of the vehicle the player is aboard, in blocks/s, at which its wind is loudest,
/// and that volume.
const WIND_SPEED: f32 = 40.0;
const WIND_FULL: f32 = 0.7;
/// How fast a loop plays idle and at full throttle: its pitch.
const SLOWEST: f32 = 0.75;
const FASTEST: f32 = 1.5;

/// What a loop plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Hum {
    Engine,
    Propeller,
    Thruster,
    Wind,
}

impl Hum {
    const ALL: [Self; 4] = [Self::Engine, Self::Propeller, Self::Thruster, Self::Wind];

    fn sound(self) -> Sound {
        match self {
            Self::Engine => Sound::VehicleEngine,
            Self::Propeller => Sound::VehiclePropeller,
            Self::Thruster => Sound::RocketRoar,
            Self::Wind => Sound::Wind,
        }
    }
}

/// A loop of the vehicles, and its volume and speed before the channel's.
#[derive(Component)]
struct VehicleHum {
    hum: Hum,
    volume: f32,
    speed: f32,
}

/// The parts of a vehicle that are heard, read again when its blocks change.
#[derive(Clone, Copy, Default)]
struct Heard {
    revision: u64,
    engines: bool,
    propellers: bool,
    thrusters: bool,
    nozzles: bool,
}

impl Heard {
    fn of(vehicle: &Vehicle) -> Self {
        let parts = parts_of(vehicle.blocks());
        let has = |kind| parts.iter().any(|part| part.kind == kind);
        Self {
            revision: vehicle.revision(),
            engines: has(PartKind::Engine),
            propellers: has(PartKind::Propeller),
            thrusters: has(PartKind::Thruster),
            nozzles: has(PartKind::Nozzle),
        }
    }
}

pub fn vehicle_sound_plugin(app: &mut App) {
    app.add_systems(OnEnter(GameState::Game), spawn_hums)
        .add_systems(OnExit(GameState::Game), silence_hums)
        .add_systems(
            Update,
            (play_hums, crash_sounds).run_if(in_state(GameState::Game)),
        );
}

/// The throttle of a vehicle: the most its driver asks of any control, none unless `fed` (with
/// fuel, or with ergol for its nozzles).
fn throttle(vehicle: &Vehicle, fed: bool) -> f32 {
    if !fed {
        return 0.0;
    }
    let controls = vehicle.controls;
    controls
        .forward
        .abs()
        .max(controls.turn.abs())
        .max(controls.rise.abs())
}

/// The volume and the speed of `hum` for a vehicle of `heard` parts at `throttle`, `driven` by
/// the local player, heard at `nearness` (1 beside it, 0 at `HEARD_FROM`).
fn hum_of(hum: Hum, heard: &Heard, throttle: f32, driven: bool, nearness: f32) -> (f32, f32) {
    let pitch = SLOWEST + (FASTEST - SLOWEST) * throttle;
    let volume = match hum {
        Hum::Engine if heard.engines && throttle > 0.0 => {
            ENGINE_IDLE + (ENGINE_FULL - ENGINE_IDLE) * throttle
        }
        Hum::Engine if heard.engines && driven => ENGINE_IDLE,
        Hum::Propeller if heard.propellers && heard.engines => PROPELLER_FULL * throttle,
        Hum::Thruster if heard.thrusters => THRUSTER_FULL * throttle,
        _ => 0.0,
    };
    (volume * nearness * nearness, pitch)
}

/// The volume and the speed of the roar of rocket nozzles at `throttle`, heard at `nearness`.
fn roar_of(throttle: f32, nearness: f32) -> (f32, f32) {
    (
        NOZZLE_FULL * throttle * nearness * nearness,
        SLOWEST + (FASTEST - SLOWEST) * throttle,
    )
}

/// The volume of the wind past a vehicle going at `speed` blocks/s, for a player aboard.
fn wind_of(speed: f32) -> f32 {
    let share = (speed / WIND_SPEED).clamp(0., 1.);
    WIND_FULL * share * share
}

/// Spawns the loops paused and silent, once: they are kept from a world to the next.
fn spawn_hums(
    mut commands: Commands,
    library: Res<SoundLibrary>,
    loops: Query<(), With<VehicleHum>>,
) {
    if !loops.is_empty() {
        return;
    }
    for hum in Hum::ALL {
        let Some(source) = library
            .0
            .get(&hum.sound())
            .and_then(|variants| variants.first())
        else {
            continue;
        };
        commands.spawn((
            Voice::new(source.clone(), Bus::Effects),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.))
                .paused(),
            VehicleHum {
                hum,
                volume: 0.,
                speed: SLOWEST,
            },
        ));
    }
}

fn silence_hums(mut loops: Query<(&mut VehicleHum, Option<&VoiceSink>)>) {
    for (mut hum, sink) in &mut loops {
        hum.volume = 0.;
        if let Some(sink) = sink {
            sink.pause();
        }
    }
}

fn play_hums(
    time: Res<Time>,
    settings: Res<AudioSettings>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world: Res<ClientWorldMap>,
    mut heard: Local<HashMap<VehicleId, Heard>>,
    mut loops: Query<(&mut VehicleHum, Option<&mut VoiceSink>)>,
) {
    let player = player.single().ok().filter(|player| !player.is_dead());
    let vehicles = world.blocks.vehicles();
    heard.retain(|id, _| vehicles.contains(*id));
    // the loudest of each loop, and its speed
    let mut targets: HashMap<Hum, (f32, f32)> = HashMap::default();
    if let Some(player) = player {
        let driven = helm_of(player, &world.blocks);
        for (id, vehicle) in vehicles.near(player.position, HEARD_FROM) {
            let Some((lo, hi)) = vehicle.world_box() else {
                continue;
            };
            let distance = player.position.clamp(lo, hi).distance(player.position);
            let nearness = (1.0 - distance / HEARD_FROM).clamp(0.0, 1.0);
            let parts = heard
                .entry(id)
                .and_modify(|parts| {
                    if parts.revision != vehicle.revision() {
                        *parts = Heard::of(vehicle);
                    }
                })
                .or_insert_with(|| Heard::of(vehicle));
            let burning = throttle(vehicle, vehicle.has_fuel());
            let roaring =
                (parts.nozzles).then(|| roar_of(throttle(vehicle, vehicle.has_ergol()), nearness));
            for hum in [Hum::Engine, Hum::Propeller, Hum::Thruster] {
                let (mut volume, mut speed) =
                    hum_of(hum, parts, burning, driven == Some(id), nearness);
                if let Some(roar) = roaring.filter(|roar| hum == Hum::Thruster && roar.0 > volume) {
                    (volume, speed) = roar;
                }
                let target = targets.entry(hum).or_insert((0.0, SLOWEST));
                if volume > target.0 {
                    *target = (volume, speed);
                }
            }
        }
        if let Some(vehicle) = player.deck.and_then(|deck| vehicles.get(deck.vehicle)) {
            targets.insert(Hum::Wind, (wind_of(vehicle.velocity.length()), 1.0));
        }
    }
    let channel = settings.volume_of(Channel::Effects);
    for (mut hum, sink) in &mut loops {
        let (volume, speed) = targets.get(&hum.hum).copied().unwrap_or((0.0, SLOWEST));
        hum.volume = ease(hum.volume, volume, time.delta_secs());
        hum.speed = ease(hum.speed, speed, time.delta_secs());
        let Some(mut sink) = sink else {
            continue;
        };
        let volume = sink_gain(hum.volume, channel);
        if volume <= 0. {
            if !sink.is_paused() {
                sink.pause();
            }
            continue;
        }
        sink.set_volume(Volume::Linear(volume));
        sink.set_speed(hum.speed);
        if sink.is_paused() {
            sink.play();
        }
    }
}

/// The crash of the blocks an impact tore off a vehicle, where they were.
fn crash_sounds(mut news: MessageReader<VehicleNewsSeen>, mut sounds: MessageWriter<PlaySound>) {
    for VehicleNewsSeen(news) in news.read() {
        if let VehicleNews::Torn { blocks, .. } = news {
            if blocks.is_empty() {
                continue;
            }
            let centre = blocks.iter().map(|(at, _)| *at).sum::<Vec3>() / blocks.len() as f32;
            sounds.write(PlaySound::at(Sound::VehicleCrash, centre));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard() -> Heard {
        Heard {
            revision: 0,
            engines: true,
            propellers: true,
            thrusters: false,
            nozzles: false,
        }
    }

    #[test]
    fn a_rocket_nozzle_roars_louder_than_a_thruster_and_not_idle() {
        let thruster = Heard {
            thrusters: true,
            ..heard()
        };
        let (jet, _) = hum_of(Hum::Thruster, &thruster, 1.0, false, 1.0);
        let (roar, _) = roar_of(1.0, 1.0);
        assert!(roar > jet, "{roar} against {jet}");
        assert_eq!(roar_of(0.0, 1.0).0, 0.0);
    }

    #[test]
    fn an_engine_is_louder_and_higher_with_its_throttle_and_idles_under_its_driver() {
        let parts = heard();
        let (idle, idle_pitch) = hum_of(Hum::Engine, &parts, 0.0, true, 1.0);
        let (full, full_pitch) = hum_of(Hum::Engine, &parts, 1.0, true, 1.0);
        assert!(0.0 < idle && idle < full && idle_pitch < full_pitch);
        assert_eq!(
            hum_of(Hum::Engine, &parts, 0.0, false, 1.0).0,
            0.0,
            "nobody drives"
        );
    }

    #[test]
    fn a_vehicle_is_heard_less_far_away_and_not_for_the_parts_it_lacks() {
        let parts = heard();
        let near = hum_of(Hum::Propeller, &parts, 1.0, false, 1.0).0;
        let far = hum_of(Hum::Propeller, &parts, 1.0, false, 0.3).0;
        assert!(far < near);
        assert_eq!(hum_of(Hum::Thruster, &parts, 1.0, false, 1.0).0, 0.0);
        assert_eq!(hum_of(Hum::Engine, &parts, 1.0, false, 0.0).0, 0.0);
    }

    #[test]
    fn the_wind_aboard_grows_with_the_speed() {
        assert_eq!(wind_of(0.0), 0.0);
        assert!(wind_of(10.0) < wind_of(30.0));
        assert_eq!(wind_of(400.0), WIND_FULL);
    }
}
