//! What the vehicles throw into the air (`docs/rfcs/vehicles.md`, Client): the smoke of their
//! engines at work (never of their electric motors), the flame of their thrusters and the bigger
//! one of their rocket nozzles, the cyan glow of their ion thrusters fed with power
//! (`docs/rfcs/electricity-aboard.md`, A10), the spray of a hull going through water, the
//! dust of their wheels on the ground, and the pieces of the blocks an impact tears off
//! (`VehicleNews::Torn`). Drawn for every vehicle near the camera, from the controls and the
//! motion the server tells.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rand::Rng;
use shared::messages::vehicle::VehicleNews;
use shared::vehicles::parts::{parts_of, Part, PartKind};
use shared::vehicles::{Vehicle, VehicleId};
use shared::world::liquid::liquid_height;
use shared::world::ChunkMap;

use super::VehicleNewsSeen;
use crate::portal::particles::spawn_particle;
use crate::ui::hud::minimap::colors::MinimapColors;
use crate::world::ClientWorldMap;

/// How far from the camera a vehicle throws anything, in blocks.
const SEEN_FROM: f32 = 64.0;
/// Puffs a second of an engine at full throttle, and idle under its driver.
const SMOKE_RATE: f32 = 10.0;
/// Specks a second of a thruster's flame at full throttle.
const FLAME_RATE: f32 = 40.0;
/// How much bigger, longer and thicker the plume of a rocket nozzle is than a thruster's flame.
const PLUME_SCALE: f32 = 2.0;
/// How much smaller the glow of an ion thruster is than a thruster's flame.
const ION_SCALE: f32 = 0.6;
/// Specks a second of spray, and of dust, at `FULL_SPEED` and over.
const SPRAY_RATE: f32 = 40.0;
const DUST_RATE: f32 = 20.0;
const FULL_SPEED: f32 = 12.0;
/// Below this speed, in blocks/s, a hull throws no spray and a wheel no dust.
const QUIET_SPEED: f32 = 2.0;
/// Pieces thrown by each block torn off, and the most blocks shown so.
const PIECES: usize = 6;
const MOST_TORN: usize = 12;
/// The most engines, thrusters, wheels and hull cells of one vehicle that throw anything.
const MOST_SOURCES: usize = 6;

const SMOKE: [u8; 3] = [92, 90, 88];
const FLAME: [u8; 3] = [255, 150, 50];
/// Electricity's cyan (`tools/assetgen/generate_power_blocks.py`).
const ION_GLOW: [u8; 3] = [127, 232, 255];
const SPRAY: [u8; 3] = [230, 240, 245];

/// The meshes and materials of the particles, made once.
#[derive(Default)]
pub struct Looks {
    cube: Option<Handle<Mesh>>,
    colours: HashMap<[u8; 3], Handle<StandardMaterial>>,
}

impl Looks {
    fn cube(&mut self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        self.cube
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone()
    }

    fn material(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        colour: [u8; 3],
        glows: bool,
    ) -> Handle<StandardMaterial> {
        self.colours
            .entry(colour)
            .or_insert_with(|| {
                let base_color = Color::srgb_u8(colour[0], colour[1], colour[2]);
                materials.add(StandardMaterial {
                    base_color,
                    emissive: if glows {
                        base_color.to_linear() * 4.0
                    } else {
                        LinearRgba::BLACK
                    },
                    perceptual_roughness: 1.0,
                    unlit: glows,
                    ..default()
                })
            })
            .clone()
    }
}

/// The parts of a vehicle that throw anything, read again when its blocks change: its engines,
/// its thrusters, its wheels, and the cells of its hull with nothing under them.
#[derive(Default)]
pub struct Sources {
    revision: u64,
    /// The vehicle's forward, in grid axes: its helm's facing, else `-Z`.
    forward: Vec3,
    engines: Vec<Part>,
    thrusters: Vec<Part>,
    nozzles: Vec<Part>,
    ions: Vec<Part>,
    wheels: Vec<Part>,
    keel: Vec<IVec3>,
}

impl Sources {
    fn of(vehicle: &Vehicle) -> Self {
        let parts = parts_of(vehicle.blocks());
        let kind = |kind: PartKind| -> Vec<Part> {
            parts
                .iter()
                .filter(|part| part.kind == kind)
                .take(MOST_SOURCES)
                .copied()
                .collect()
        };
        let mut keel: Vec<IVec3> = vehicle
            .blocks()
            .map(|(cell, _)| cell)
            .filter(|cell| vehicle.block(*cell - IVec3::Y).is_none())
            .collect();
        keel.sort_by_key(|cell| cell.to_array());
        Self {
            revision: vehicle.revision(),
            forward: forward_of(&parts),
            engines: kind(PartKind::Engine),
            thrusters: kind(PartKind::Thruster),
            nozzles: kind(PartKind::Nozzle),
            ions: kind(PartKind::IonThruster),
            wheels: kind(PartKind::Wheel),
            keel,
        }
    }
}

/// A vehicle's forward, in grid axes, from its `parts`: its helm's facing, else `-Z`.
pub(crate) fn forward_of(parts: &[Part]) -> Vec3 {
    parts
        .iter()
        .find(|part| part.kind == PartKind::Helm)
        .filter(|helm| helm.side.y == 0 && helm.side != IVec3::ZERO)
        .map_or(Vec3::NEG_Z, |helm| helm.side.as_vec3())
}

/// How many particles to throw this frame at `rate` a second: the whole ones, and one more by
/// chance for what is left.
fn count(rate: f32, secs: f32, rng: &mut impl Rng) -> usize {
    let expected = (rate * secs).max(0.0);
    let whole = expected.floor();
    whole as usize + usize::from(rng.gen_range(0.0..1.0) < expected - whole)
}

/// How much the motion of a hull or a wheel going at `speed` blocks/s throws: none below
/// `QUIET_SPEED`, all at `FULL_SPEED`.
fn motion_share(speed: f32) -> f32 {
    ((speed - QUIET_SPEED) / (FULL_SPEED - QUIET_SPEED)).clamp(0.0, 1.0)
}

/// Whether the world block at `at` is a liquid's.
fn is_liquid(world: &ChunkMap, at: Vec3) -> bool {
    liquid_height(world, at.floor().as_ivec3()).is_some()
}

/// Throws the smoke, the flames, the spray and the dust of the vehicles near the camera.
#[allow(clippy::too_many_arguments)]
pub fn throw_particles(
    mut commands: Commands,
    time: Res<Time>,
    world: Res<ClientWorldMap>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    colours: Option<Res<MinimapColors>>,
    mut looks: Local<Looks>,
    mut sources: Local<HashMap<VehicleId, Sources>>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Some(eye) = cameras.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    let vehicles = world.blocks.vehicles();
    sources.retain(|id, _| vehicles.contains(*id));
    let secs = time.delta_secs();
    let mut rng = rand::thread_rng();
    let cube = looks.cube(&mut meshes);
    for (id, vehicle) in vehicles.near(eye, SEEN_FROM) {
        let parts = sources
            .entry(id)
            .and_modify(|parts| {
                if parts.revision != vehicle.revision() {
                    *parts = Sources::of(vehicle);
                }
            })
            .or_insert_with(|| Sources::of(vehicle));
        let pose = vehicle.pose;
        let up = pose.dir_to_world(Vec3::Y);
        let controls = vehicle.controls;
        let throttle = if vehicle.has_fuel() {
            controls
                .forward
                .abs()
                .max(controls.turn.abs())
                .max(controls.rise.abs())
        } else {
            0.0
        };
        // the smoke of the engines at work, out of their tops, left behind
        let smoke = looks.material(&mut materials, SMOKE, false);
        for engine in &parts.engines {
            let top = pose.to_world(engine.centre() + Vec3::Y * 0.6);
            for _ in 0..count(SMOKE_RATE * throttle, secs, &mut rng) {
                let drift = Vec3::new(rng.gen_range(-0.3..0.3), 0.0, rng.gen_range(-0.3..0.3));
                commands.queue(spawn_particle(
                    cube.clone(),
                    smoke.clone(),
                    top + drift * 0.3,
                    rng.gen_range(0.8..1.4),
                    rng.gen_range(0.15..0.3),
                    up * rng.gen_range(1.2..2.0) + drift + vehicle.velocity * 0.4,
                ));
            }
        }
        // the flame of the thrusters, out of their nozzles, the plume of the rocket nozzles,
        // bigger, on their ergol, and the cyan glow of the ion thrusters, smaller, while the
        // power aboard feeds them
        let flame = looks.material(&mut materials, FLAME, true);
        let glow = looks.material(&mut materials, ION_GLOW, true);
        let jets = parts
            .thrusters
            .iter()
            .map(|part| (part, 1.0, vehicle.has_fuel(), &flame))
            .chain(
                parts
                    .nozzles
                    .iter()
                    .map(|part| (part, PLUME_SCALE, vehicle.has_ergol(), &flame)),
            )
            .chain(
                parts
                    .ions
                    .iter()
                    .map(|part| (part, ION_SCALE, vehicle.powered, &glow)),
            );
        for (thruster, scale, fed, material) in jets {
            let out = pose.dir_to_world(thruster.facing.as_vec3());
            let nozzle = pose.to_world(thruster.centre()) + out * 0.6;
            let push = thruster_throttle(vehicle, parts.forward, thruster, fed);
            for _ in 0..count(FLAME_RATE * scale * push, secs, &mut rng) {
                let spread = Vec3::new(
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(-1.0..1.0),
                );
                commands.queue(spawn_particle(
                    cube.clone(),
                    material.clone(),
                    nozzle + spread * 0.15 * scale,
                    rng.gen_range(0.15..0.3) * scale,
                    rng.gen_range(0.12..0.25) * scale,
                    out * rng.gen_range(6.0..10.0) * scale + spread + vehicle.velocity,
                ));
            }
        }
        let speed = vehicle.velocity.length();
        let share = motion_share(speed);
        if share <= 0.0 {
            continue;
        }
        let back = -vehicle.velocity.normalize_or_zero();
        // the spray of a hull in the water, off the cells of its keel at the surface
        if !parts.keel.is_empty() {
            let spray = looks.material(&mut materials, SPRAY, false);
            for _ in 0..count(SPRAY_RATE * share, secs, &mut rng) {
                let cell = parts.keel[rng.gen_range(0..parts.keel.len())];
                let at = pose.to_world(cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5));
                if !is_liquid(&world.blocks, at - Vec3::Y * 0.3) {
                    continue;
                }
                let aside = Vec3::new(rng.gen_range(-1.0..1.0), 0.0, rng.gen_range(-1.0..1.0));
                commands.queue(spawn_particle(
                    cube.clone(),
                    spray.clone(),
                    at,
                    rng.gen_range(0.4..0.8),
                    rng.gen_range(0.08..0.16),
                    Vec3::Y * rng.gen_range(1.5..3.5) + aside * 1.5 + back * speed * 0.2,
                ));
            }
        }
        // the dust of the wheels rolling on the ground, of the colour of the ground
        for wheel in &parts.wheels {
            let at = pose.to_world(wheel.centre()) - up * 0.5;
            let Some(ground) = world
                .blocks
                .get_block((at - up * 0.6).floor().as_ivec3())
                .filter(|_| !is_liquid(&world.blocks, at - up * 0.6))
            else {
                continue;
            };
            let colour = colours
                .as_deref()
                .map_or([150, 130, 110], |colours| colours.get(ground.id));
            let dust = looks.material(&mut materials, colour, false);
            for _ in 0..count(
                DUST_RATE * share / parts.wheels.len() as f32 * 2.0,
                secs,
                &mut rng,
            ) {
                let spread = Vec3::new(
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(0.2..1.0),
                    rng.gen_range(-1.0..1.0),
                );
                commands.queue(spawn_particle(
                    cube.clone(),
                    dust.clone(),
                    at + spread * 0.2,
                    rng.gen_range(0.4..0.9),
                    rng.gen_range(0.06..0.12),
                    back * speed * 0.15 + spread * 0.8,
                ));
            }
        }
    }
}

/// The throttle a thruster, a rocket nozzle or an ion thruster reads, `forward` being the
/// vehicle's forward in grid axes: its push away from its nozzle, as the server reads it
/// (`server::vehicles::forces`), from the control of the way it pushes; none unless `fed`. Its
/// sound reads it too (`audio::vehicles`).
pub(crate) fn thruster_throttle(
    vehicle: &Vehicle,
    forward: Vec3,
    thruster: &Part,
    fed: bool,
) -> f32 {
    if !fed {
        return 0.0;
    }
    let controls = vehicle.controls;
    let right = forward.cross(Vec3::Y);
    let toward = -thruster.facing.as_vec3();
    let read = if toward.dot(forward).abs() > 0.5 {
        controls.forward * toward.dot(forward).signum()
    } else if toward.y.abs() > 0.5 {
        controls.rise * toward.y.signum()
    } else {
        let offset = thruster.centre() - vehicle.mass().centre;
        let ahead = if offset.dot(forward) >= 0.0 {
            1.0
        } else {
            -1.0
        };
        controls.turn * toward.dot(right).signum() * ahead
    };
    read.clamp(0.0, 1.0)
}

/// Throws the pieces of the blocks an impact tore off, of their colours, out of where they were.
pub fn throw_torn_pieces(
    mut commands: Commands,
    mut news: MessageReader<VehicleNewsSeen>,
    colours: Option<Res<MinimapColors>>,
    mut looks: Local<Looks>,
    (meshes, materials): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        news.clear();
        return;
    };
    let mut rng = rand::thread_rng();
    for VehicleNewsSeen(news) in news.read() {
        let VehicleNews::Torn { blocks, .. } = news else {
            continue;
        };
        let cube = looks.cube(&mut meshes);
        for &(at, block) in blocks.iter().take(MOST_TORN) {
            let colour = colours
                .as_deref()
                .map_or([140, 110, 80], |colours| colours.get(block));
            let material = looks.material(&mut materials, colour, false);
            for _ in 0..PIECES {
                let out = Vec3::new(
                    rng.gen_range(-1.0..1.0),
                    rng.gen_range(0.2..1.0),
                    rng.gen_range(-1.0..1.0),
                );
                commands.queue(spawn_particle(
                    cube.clone(),
                    material.clone(),
                    at + out * 0.3,
                    rng.gen_range(0.8..1.4),
                    rng.gen_range(0.15..0.3),
                    out * rng.gen_range(3.0..7.0),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;

    use super::*;

    #[test]
    fn a_rate_throws_as_many_particles_as_it_says_over_time() {
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let thrown: usize = (0..600).map(|_| count(30.0, 1.0 / 60.0, &mut rng)).sum();
        // 10 s at 30 a second
        assert!((250..350).contains(&thrown), "{thrown}");
        assert_eq!(count(0.0, 1.0 / 60.0, &mut rng), 0);
    }

    #[test]
    fn a_slow_vehicle_throws_nothing_and_a_fast_one_all() {
        assert_eq!(motion_share(0.0), 0.0);
        assert_eq!(motion_share(QUIET_SPEED), 0.0);
        assert!(motion_share(6.0) > 0.0);
        assert_eq!(motion_share(100.0), 1.0);
    }
}
