//! The sounds of the vehicles (`docs/rfcs/vehicles.md`, Client), in loops of their own on the
//! channel of the effects: the engine, the propellers and the jets (the rocket nozzles louder
//! than the thrusters, and the maneuvering thrusters a thin hiss) of the vehicles at work near
//! the local player, the loudest of each heard, louder and higher with its throttle; an
//! engine idling under its driver; the whine of the electric motors driving, higher as the
//! vehicle goes faster, and the hiss of the ion thrusters pushing, both only while the power
//! aboard feeds them (`docs/rfcs/electricity-aboard.md`, A9, A10); the wind past the vehicle
//! the player is aboard, with its speed. And the crash of the blocks an impact tears off
//! (`VehicleNews::Torn`).

use bevy::audio::Volume;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::messages::vehicle::VehicleNews;
use shared::players::Player;
use shared::vehicles::flight::{Axes, Way};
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
/// The volume of the electric motors at full drive, softer than an engine, and how fast their
/// whine plays at rest and at `WHINE_SPEED` blocks/s or faster: it rises as the vehicle speeds
/// up.
const MOTOR_FULL: f32 = 0.6;
const WHINE_SPEED: f32 = 20.0;
const WHINE_SLOWEST: f32 = 0.7;
const WHINE_FASTEST: f32 = 1.6;
/// The volume of the ion thrusters at full push: a thin hiss, softer than a thruster's flame.
const ION_FULL: f32 = 0.5;
/// The volume of the maneuvering thrusters, and the pitch of their hiss.
const PUFF_FULL: f32 = 0.3;
const PUFF_PITCH: f32 = 2.0;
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
    Motor,
    Ion,
    Wind,
}

impl Hum {
    const ALL: [Self; 6] = [
        Self::Engine,
        Self::Propeller,
        Self::Thruster,
        Self::Motor,
        Self::Ion,
        Self::Wind,
    ];

    fn sound(self) -> Sound {
        match self {
            Self::Engine => Sound::VehicleEngine,
            Self::Propeller => Sound::VehiclePropeller,
            Self::Thruster => Sound::RocketRoar,
            Self::Motor => Sound::VehicleMotor,
            Self::Ion => Sound::IonThruster,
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
#[derive(Clone, Default)]
struct Heard {
    revision: u64,
    engines: bool,
    propellers: bool,
    motors: bool,
    /// The volume at full throttle of the loudest jet that pushes each way (`flight::Way`), but
    /// the ion thrusters, and the ways these push.
    jets: [f32; 6],
    ions: [bool; 6],
}

impl Heard {
    fn of(vehicle: &Vehicle) -> Self {
        let parts = parts_of(vehicle.blocks());
        let has = |kind| parts.iter().any(|part| part.kind == kind);
        let axes = Axes::of(&parts);
        let mut jets = [0.0_f32; 6];
        let mut ions = [false; 6];
        for part in &parts {
            if let Some(way) = axes.way_of(part) {
                if part.kind == PartKind::IonThruster {
                    ions[way.index()] = true;
                    continue;
                }
                let loud = &mut jets[way.index()];
                *loud = loud.max(match part.kind {
                    PartKind::Nozzle => NOZZLE_FULL,
                    PartKind::Maneuvering => PUFF_FULL,
                    _ => THRUSTER_FULL,
                });
            }
        }
        Self {
            revision: vehicle.revision(),
            engines: has(PartKind::Engine),
            propellers: has(PartKind::Propeller),
            motors: has(PartKind::Motor),
            jets,
            ions,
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

/// The throttle of a vehicle's engines: the most its driver asks of any control, none unless
/// `fed` (with fuel, or powered for its electric motors).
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
        Hum::Propeller if heard.propellers && (heard.engines || heard.motors) => {
            PROPELLER_FULL * throttle
        }
        _ => 0.0,
    };
    (volume * nearness * nearness, pitch)
}

/// The volume and the speed of the jets of `heard` pushing at `throttles` (`Vehicle::throttles`),
/// heard at `nearness`: those of the loudest.
fn roar_of(heard: &Heard, throttles: &[f32; 6], nearness: f32) -> (f32, f32) {
    Way::ALL
        .map(|way| {
            let (full, throttle) = (heard.jets[way.index()], throttles[way.index()]);
            let pitch = if full <= PUFF_FULL {
                PUFF_PITCH
            } else {
                SLOWEST + (FASTEST - SLOWEST) * throttle
            };
            (full * throttle * nearness * nearness, pitch)
        })
        .into_iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((0.0, SLOWEST))
}

/// The volume and the speed of the whine of electric motors driven at `drive`, on a vehicle
/// going at `speed` blocks/s, heard at `nearness`: silent while they do not drive, higher as the
/// vehicle goes faster.
fn whine_of(drive: f32, speed: f32, nearness: f32) -> (f32, f32) {
    let share = (speed / WHINE_SPEED).clamp(0.0, 1.0);
    (
        MOTOR_FULL * drive * nearness * nearness,
        WHINE_SLOWEST + (WHINE_FASTEST - WHINE_SLOWEST) * share,
    )
}

/// How hard the ion thrusters of a vehicle of `heard` parts push: the most of the ways they push
/// (`Vehicle::throttles`), none unless the power aboard feeds them (`Vehicle::powered`).
fn ion_push(vehicle: &Vehicle, heard: &Heard) -> f32 {
    if !vehicle.powered {
        return 0.0;
    }
    let ways = heard.ions.iter().zip(vehicle.throttles);
    ways.filter(|(ion, _)| **ion)
        .map(|(_, throttle)| throttle)
        .fold(0.0, f32::max)
}

/// The volume and the speed of the hiss of ion thrusters pushing at `push`, heard at `nearness`.
fn hiss_of(push: f32, nearness: f32) -> (f32, f32) {
    (
        ION_FULL * push * nearness * nearness,
        SLOWEST + (FASTEST - SLOWEST) * push,
    )
}

/// The volume of the wind past a vehicle going at `speed` blocks/s, for a player aboard.
fn wind_of(speed: f32) -> f32 {
    let share = (speed / WIND_SPEED).clamp(0., 1.);
    WIND_FULL * share * share
}

/// The volume and the speed of each loop of the parts of `vehicle` (`heard`), `driven` by the
/// local player, heard at `nearness`.
fn loops_of(
    vehicle: &Vehicle,
    heard: &Heard,
    driven: bool,
    nearness: f32,
) -> [(Hum, (f32, f32)); 5] {
    let burning = throttle(vehicle, vehicle.has_fuel());
    // the electric motors drive only while the power aboard feeds them
    let electric = if heard.motors {
        throttle(vehicle, vehicle.powered)
    } else {
        0.0
    };
    [
        Hum::Engine,
        Hum::Propeller,
        Hum::Thruster,
        Hum::Motor,
        Hum::Ion,
    ]
    .map(|hum| {
        let heard = match hum {
            Hum::Thruster => roar_of(heard, &vehicle.throttles, nearness),
            Hum::Motor => whine_of(electric, vehicle.velocity.length(), nearness),
            Hum::Ion => hiss_of(ion_push(vehicle, heard), nearness),
            // turned by the engines burning or the motors fed
            Hum::Propeller => hum_of(hum, heard, burning.max(electric), driven, nearness),
            _ => hum_of(hum, heard, burning, driven, nearness),
        };
        (hum, heard)
    })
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
            for (hum, (volume, speed)) in loops_of(vehicle, parts, driven == Some(id), nearness) {
                let target = targets.entry(hum).or_insert((0.0, SLOWEST));
                if volume > target.0 {
                    *target = (volume, speed);
                }
            }
        }
        if let Some(vehicle) = player.deck.and_then(|deck| vehicles.get(deck.vehicle)) {
            // there is none in the Void
            let air = world.blocks.air_at(player.position);
            targets.insert(Hum::Wind, (wind_of(vehicle.velocity.length()) * air, 1.0));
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
    use shared::vehicles::parts::facing_block;
    use shared::vehicles::{Controls, VehiclePose};
    use shared::world::BlockId;

    use super::*;

    fn heard() -> Heard {
        Heard {
            engines: true,
            propellers: true,
            ..Heard::default()
        }
    }

    /// A vehicle of `parts`, each facing +Z (an ion thruster so pushes forward), its driver
    /// asking it forward, and what is heard of it.
    fn driven_forward(parts: &[BlockId]) -> (Vehicle, Heard) {
        let blocks = parts
            .iter()
            .enumerate()
            .map(|(k, &id)| (IVec3::X * k as i32, facing_block(id, IVec3::Z)));
        let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(Vec3::ZERO));
        vehicle.controls = Controls {
            forward: 1.0,
            ..Controls::IDLE
        };
        // as the server tells, an ion thruster pushing
        vehicle.throttles[Way::Ahead.index()] = 1.0;
        let heard = Heard::of(&vehicle);
        (vehicle, heard)
    }

    /// The volume and the speed of the loop `hum` of `vehicle`, heard beside it.
    fn loop_of(vehicle: &Vehicle, heard: &Heard, driven: bool, hum: Hum) -> (f32, f32) {
        loops_of(vehicle, heard, driven, 1.0)
            .into_iter()
            .find(|&(of, _)| of == hum)
            .map(|(_, heard)| heard)
            .unwrap()
    }

    /// The bugs caught: a motor heard out of power or at rest, or rumbling as a fuel engine.
    #[test]
    fn an_electric_motor_whines_only_driving_on_power_and_higher_as_it_goes_faster() {
        let (mut vehicle, heard) = driven_forward(&[BlockId::ElectricMotor]);
        vehicle.powered = true;
        let (slow, slow_pitch) = loop_of(&vehicle, &heard, true, Hum::Motor);
        assert!(slow > 0.0, "driving on power");
        assert_eq!(loop_of(&vehicle, &heard, true, Hum::Engine).0, 0.0);
        vehicle.velocity = Vec3::NEG_Z * WHINE_SPEED / 2.0;
        let (fast, fast_pitch) = loop_of(&vehicle, &heard, true, Hum::Motor);
        assert!(fast > 0.0 && fast_pitch > slow_pitch);

        vehicle.powered = false;
        assert_eq!(
            loop_of(&vehicle, &heard, true, Hum::Motor).0,
            0.0,
            "unpowered"
        );
        vehicle.powered = true;
        vehicle.controls = Controls::IDLE;
        assert_eq!(loop_of(&vehicle, &heard, true, Hum::Motor).0, 0.0, "idle");
    }

    #[test]
    fn a_propeller_turned_by_a_motor_is_heard_only_on_power() {
        let (mut vehicle, heard) =
            driven_forward(&[BlockId::ElectricMotor, BlockId::VehiclePropeller]);
        vehicle.powered = true;
        assert!(loop_of(&vehicle, &heard, false, Hum::Propeller).0 > 0.0);
        vehicle.powered = false;
        assert_eq!(loop_of(&vehicle, &heard, false, Hum::Propeller).0, 0.0);
    }

    /// The bug caught: an ion thruster heard while its jet is not drawn.
    #[test]
    fn an_ion_thruster_hisses_only_while_it_fires_on_power() {
        let (mut vehicle, heard) = driven_forward(&[BlockId::IonThruster]);
        vehicle.powered = true;
        assert!(loop_of(&vehicle, &heard, false, Hum::Ion).0 > 0.0, "firing");
        vehicle.powered = false;
        assert_eq!(
            loop_of(&vehicle, &heard, false, Hum::Ion).0,
            0.0,
            "unpowered"
        );
        vehicle.powered = true;
        vehicle.throttles = [0.0; 6];
        assert_eq!(
            loop_of(&vehicle, &heard, false, Hum::Ion).0,
            0.0,
            "not firing"
        );
        // the electric loops are not a fuel thruster's
        vehicle.throttles[Way::Ahead.index()] = 1.0;
        assert_eq!(loop_of(&vehicle, &heard, false, Hum::Thruster).0, 0.0);
    }

    #[test]
    fn the_jets_are_heard_as_they_push_the_nozzles_the_loudest() {
        let mut ship = heard();
        ship.jets[Way::Ahead.index()] = NOZZLE_FULL;
        ship.jets[Way::Left.index()] = PUFF_FULL;
        let pushing = |way: Way| {
            let mut throttles = [0.0; 6];
            throttles[way.index()] = 1.0;
            roar_of(&ship, &throttles, 1.0).0
        };
        assert!(pushing(Way::Ahead) > pushing(Way::Left));
        assert!(pushing(Way::Left) > 0.0);
        assert_eq!(pushing(Way::Back), 0.0, "no jet there");
        assert_eq!(roar_of(&ship, &[0.0; 6], 1.0).0, 0.0);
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
        assert_eq!(hum_of(Hum::Engine, &parts, 1.0, false, 0.0).0, 0.0);
    }

    #[test]
    fn the_wind_aboard_grows_with_the_speed() {
        assert_eq!(wind_of(0.0), 0.0);
        assert!(wind_of(10.0) < wind_of(30.0));
        assert_eq!(wind_of(400.0), WIND_FULL);
    }
}
