//! The physics of the vehicles (`docs/rfcs/vehicles.md`, Physics): a Rapier world per server
//! world, a body per vehicle, the terrain near the awake vehicles as voxel colliders, and the
//! forces of each step (`forces`).

use std::collections::{HashMap, HashSet};

use bevy::math::{IVec3, Quat, Vec3};
use bevy::prelude::{Res, ResMut, Resource};
use rapier3d::prelude as r;
use shared::players::blocks::BrokenBlock;
use shared::vehicles::{parts::PartKind, Vehicle, VehicleId};
use shared::world::{
    dropped_items::void_y, global_block_to_chunk_pos, BlockData, BlockHitbox, ChunkMap,
};
use shared::CHUNK_SIZE;

use super::forces;
use crate::init::RealtimeTick;
use crate::world::data::ServerWorldMap;

/// The length of a step: a real-time tick.
pub const STEP: f32 = 1.0 / shared::REALTIME_TICKS_PER_SECOND as f32;
/// How long a terrain collider no vehicle needs is kept, in real-time ticks.
const TERRAIN_KEPT_TICKS: u64 = 600;
/// How far around a vehicle the terrain is made solid: this, plus how far it goes in this long.
const TERRAIN_MARGIN: f32 = 2.0;
const TERRAIN_LOOKAHEAD: f32 = 0.25;

pub(crate) fn to_r(v: Vec3) -> r::Vector {
    r::Vector::new(v.x, v.y, v.z)
}

pub(crate) fn from_r(v: r::Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn quat_to_r(q: Quat) -> r::Rotation {
    r::Rotation::from_xyzw(q.x, q.y, q.z, q.w)
}

fn quat_from_r(q: r::Rotation) -> Quat {
    Quat::from_xyzw(q.x, q.y, q.z, q.w)
}

/// A vehicle's body, and the revisions of its grid and of its mass it was built from.
struct Body {
    handle: r::RigidBodyHandle,
    collider: Option<r::ColliderHandle>,
    revision: u64,
    mass_revision: u64,
    anchored: bool,
    frozen: bool,
    /// How it went when it froze (`freeze_over_unloaded`), which it goes on with after.
    held: (r::Vector, r::Vector),
}

/// The solid blocks of a chunk of the world, for the vehicles near it.
struct Terrain {
    collider: Option<r::ColliderHandle>,
    last_needed: u64,
}

/// The physics of the vehicles of the server's world.
#[derive(Resource)]
pub struct VehiclePhysics {
    world: r::PhysicsWorld,
    bodies: HashMap<VehicleId, Body>,
    terrain: HashMap<IVec3, Terrain>,
    /// The derived data of each vehicle's grid (`forces::GridForces`), by revision.
    grids: HashMap<VehicleId, forces::GridForces>,
    /// The changed blocks of the world already seen: the log is only emptied at a world tick.
    seen_changes: HashSet<IVec3>,
    /// The hard contacts of the last step (`damage`).
    impacts: super::damage::ImpactCollector,
    /// The revision of each vehicle's grid last checked for parts cut off (`Vehicle::split_off`).
    checked: HashMap<VehicleId, u64>,
    /// The blocks torn off by impacts since the clients were last told (`take_torn`).
    torn: Vec<Torn>,
    /// How many steps in a row each vehicle has rested on its landing gear (`land_on_gear`).
    landing: HashMap<VehicleId, u32>,
}

/// A block an impact tore off a vehicle (`damage`): where its centre was in the world.
#[derive(Clone, Copy, Debug)]
pub struct Torn {
    pub vehicle: VehicleId,
    pub at: Vec3,
    pub block: BlockData,
}

impl Default for VehiclePhysics {
    fn default() -> Self {
        let mut world = r::PhysicsWorld {
            // gravity comes from `forces::gravity_at`, per vehicle
            gravity: r::Vector::ZERO,
            ..Default::default()
        };
        world.integration_parameters.dt = STEP;
        Self {
            world,
            bodies: HashMap::new(),
            terrain: HashMap::new(),
            grids: HashMap::new(),
            seen_changes: HashSet::new(),
            impacts: Default::default(),
            checked: HashMap::new(),
            torn: Vec::new(),
            landing: HashMap::new(),
        }
    }
}

impl VehiclePhysics {
    /// How many terrain chunks are solid for the vehicles now.
    pub fn terrain_chunks(&self) -> usize {
        self.terrain.len()
    }

    /// Whether the body of the vehicle sleeps (or is anchored or frozen): none moves it.
    pub fn is_resting(&self, id: VehicleId) -> bool {
        self.bodies.get(&id).is_none_or(|body| {
            body.anchored
                || body.frozen
                || self
                    .world
                    .bodies
                    .get(body.handle)
                    .is_none_or(|b| b.is_sleeping())
        })
    }

    /// The blocks torn off since the last call, for the clients to hear and see.
    pub fn take_torn(&mut self) -> Vec<Torn> {
        std::mem::take(&mut self.torn)
    }

    /// Wakes the vehicle's body: something changed that the physics must see.
    pub fn wake(&mut self, id: VehicleId) {
        if let Some(body) = self.bodies.get(&id) {
            self.world.wake_up(body.handle, true);
        }
    }
}

/// Steps the vehicles of the world by a real-time tick: their bodies follow their grids, the
/// terrain near them is made solid, the forces of their blocks and parts apply, and their
/// poses and velocities go back into `ChunkMap::vehicles`.
pub fn vehicle_physics_system(
    mut world_map: ResMut<ServerWorldMap>,
    mut physics: ResMut<VehiclePhysics>,
    tick: Option<Res<RealtimeTick>>,
) {
    let tick = tick.map_or(0, |tick| tick.0);
    if world_map.chunks.vehicles().is_empty() && physics.bodies.is_empty() {
        return;
    }
    shared::perf_scope!("server.vehicles.physics");
    let world_map = &mut *world_map;
    super::helm::idle_unmanned(&mut world_map.chunks, world_map.players.iter());
    let torn = step(&mut physics, &mut world_map.chunks, tick);
    // The players aboard go where their decks went, and those in the way are hit
    for player in world_map.players.values_mut() {
        shared::vehicles::aboard::carry(player, &world_map.chunks);
        let vehicle = player
            .deck
            .and_then(|deck| world_map.chunks.vehicles().get(deck.vehicle));
        if let Some(vehicle) = vehicle {
            player.sky_anchor = vehicle.sky_anchor;
        }
    }
    super::ram::run_over(&world_map.chunks, world_map.players.values_mut());
    // What is torn off drops as a broken block's items, but in a Creative world
    if !world_map.game_mode.is_creative() {
        let mut rng = rand::thread_rng();
        for torn in &torn {
            world_map.dropped_items.drop_block_items(
                &BrokenBlock {
                    position: torn.at.floor().as_ivec3(),
                    block: torn.block.id,
                    contents: None,
                    furnace: None,
                    harvested: true,
                },
                &mut rng,
            );
        }
    }
    physics.torn.extend(torn);
}

/// One step of the physics of `chunks`' vehicles at the real-time tick `tick`. Returns the
/// blocks impacts tore off.
pub fn step(physics: &mut VehiclePhysics, chunks: &mut ChunkMap, tick: u64) -> Vec<Torn> {
    split_vehicles(physics, chunks);
    land_on_gear(physics, chunks);
    sync_bodies(physics, chunks);
    let needed = needed_terrain(physics, chunks);
    sync_terrain(physics, chunks, &needed, tick);
    freeze_over_unloaded(physics, chunks, &needed);
    open_chutes(physics, chunks);
    let burnt = apply_forces(physics, chunks);
    burn_fuel(chunks, &burnt);
    ask_power(chunks, &burnt);
    let VehiclePhysics { world, impacts, .. } = physics;
    world.step_with_events(&(), impacts);
    cap_speed(physics, chunks);
    read_back(physics, chunks);
    cross_frames(physics, chunks, tick);
    lose_the_fallen(chunks);
    tear_off(physics, chunks)
}

/// Takes out the vehicles fallen out of the world, as the dropped items: wholly below
/// `void_y` under its floor. Their bodies go at the next step (`sync_bodies`).
fn lose_the_fallen(chunks: &mut ChunkMap) {
    let void = void_y(chunks.floor());
    let fallen: Vec<VehicleId> = chunks
        .vehicles()
        .iter()
        .filter(|(_, vehicle)| vehicle.world_box().is_some_and(|(_, hi)| hi.y < void))
        .map(|(id, _)| id)
        .collect();
    for id in fallen {
        chunks.vehicles_mut().remove(id);
    }
}

/// Takes from each vehicle's tank what its engines and thrusters burnt in a step, `burnt`
/// giving how many engines at full power that was (`forces::Push::burn`), and from its ergol
/// tanks what its nozzles burnt (`forces::Push::ergol`). A furnace burns one of its ticks a
/// world tick; a vehicle whose driver is in Creative burns nothing. Keeps how hard the jets of
/// each pushed, for its driver to see.
fn burn_fuel(chunks: &mut ChunkMap, burnt: &[(VehicleId, forces::Push)]) {
    let per_engine = STEP * shared::WORLD_TICKS_PER_SECOND as f32;
    for (_, vehicle) in chunks.vehicles_mut().iter_mut() {
        vehicle.throttles = [0.0; 6];
    }
    for (id, push) in burnt {
        let Some(vehicle) = chunks.vehicles_mut().get_mut(*id) else {
            continue;
        };
        vehicle.throttles = push.throttles;
        if vehicle.free_fuel {
            continue;
        }
        if push.burn > 0.0 {
            vehicle.fuel = (vehicle.fuel - push.burn * per_engine).max(0.0);
        }
        if push.ergol > 0.0 {
            vehicle.set_ergol(vehicle.ergol() - push.ergol * STEP);
        }
    }
}

/// Records on each vehicle what its electric motors and ion thrusters were asked in a step
/// (`forces::Push::drive`, `forces::Push::asked`), for its power networks at the next world
/// tick (`docs/rfcs/electricity-aboard.md`, Ticks, 1): the most asked since the last one.
fn ask_power(chunks: &mut ChunkMap, pushes: &[(VehicleId, forces::Push)]) {
    for (id, push) in pushes {
        let Some(vehicle) = chunks.vehicles_mut().get_mut(*id) else {
            continue;
        };
        vehicle.ask_drive(push.drive);
        for &(cell, share) in &push.asked {
            vehicle.ask_power(cell, share);
        }
    }
}

/// How long a vehicle rests on its landing gear before the gear holds it, in steps: half a
/// second (`docs/rfcs/space-living.md`, 5.2).
const GEAR_HOLD_STEPS: u32 = shared::REALTIME_TICKS_PER_SECOND as u32 / 2;
/// The most a landing gear may move as it touches for it to hold, in blocks a second.
const GEAR_TOUCH_SPEED: f32 = 4.0;
/// How far ahead of its centre a landing gear feels for a block, in blocks, and how far aside
/// the corners of its foot do: one of them on the steps of a slope holds.
const GEAR_REACH: f32 = 0.6;
const GEAR_FOOT: f32 = 0.45;
/// How far it feels under a vehicle that rests upright on it, slower than `GEAR_REST_SPEED`: on
/// the steps of a slope the hull may lie on one while the gear hangs over the next, less than a
/// block lower.
const GEAR_REST_REACH: f32 = 1.4;
const GEAR_REST_SPEED: f32 = 0.2;
/// How fast a vehicle falls before its parachutes open, in blocks a second, how thick the air
/// must be for them, and how slowly it falls once they fold again.
const CHUTE_OPEN_SPEED: f32 = 8.0;
const CHUTE_MIN_AIR: f32 = 0.2;
const CHUTE_FOLD_SPEED: f32 = 1.0;

/// The magnetic landing gear (`docs/rfcs/space-living.md`, 5.2): a vehicle whose gear touches
/// a block, moving slower than `GEAR_TOUCH_SPEED` there and left without throttle for
/// `GEAR_HOLD_STEPS`, is anchored where it is, on the ground or on any face of a body; any
/// throttle lifts it again. An anchor dropped by hand is left alone.
fn land_on_gear(physics: &mut VehiclePhysics, chunks: &mut ChunkMap) {
    let mut touching: Vec<VehicleId> = Vec::new();
    for (id, vehicle) in chunks.vehicles().iter() {
        if vehicle.anchored || !vehicle.controls.is_idle() {
            continue;
        }
        let Some(grid) = physics.grids.get(&id) else {
            continue;
        };
        let com = vehicle.centre_of_mass();
        let touches = grid
            .parts()
            .iter()
            .filter(|part| part.kind == PartKind::Gear)
            .any(|gear| {
                let at = vehicle.pose.to_world(gear.centre());
                let ahead = gear.facing.as_vec3();
                let (a, b) = ahead.any_orthonormal_pair();
                let touches = |reach: f32, aside: Vec3| {
                    let feel = at + vehicle.pose.dir_to_world(ahead * reach + aside);
                    chunks
                        .get_block(feel.floor().as_ivec3())
                        .is_some_and(|block| block.get_hitbox() != BlockHitbox::None)
                };
                let speed = (vehicle.velocity + vehicle.spin.cross(at - com)).length();
                let foot = [Vec3::ZERO, a + b, a - b, -a + b, -a - b].map(|way| way * GEAR_FOOT);
                let touches = |reach| foot.into_iter().any(|aside| touches(reach, aside));
                let down = shared::vehicles::gravity_at(chunks, at).normalize_or_zero();
                let upright = vehicle.pose.dir_to_world(ahead).dot(down) > 0.7;
                speed < GEAR_TOUCH_SPEED && touches(GEAR_REACH)
                    || speed < GEAR_REST_SPEED && upright && touches(GEAR_REST_REACH)
            });
        if touches {
            touching.push(id);
        }
    }
    physics.landing.retain(|id, _| touching.contains(id));
    for (id, vehicle) in chunks.vehicles_mut().iter_mut() {
        if vehicle.gear_held {
            // lifted by hand, or by a throttle
            if !vehicle.anchored || !vehicle.controls.is_idle() {
                vehicle.anchored = false;
                vehicle.gear_held = false;
            }
            continue;
        }
        if !touching.contains(&id) {
            continue;
        }
        let rested = physics.landing.entry(id).or_insert(0);
        *rested += 1;
        if *rested >= GEAR_HOLD_STEPS {
            physics.landing.remove(&id);
            vehicle.anchored = true;
            vehicle.gear_held = true;
            vehicle.chute_open = false;
            vehicle.velocity = Vec3::ZERO;
            vehicle.spin = Vec3::ZERO;
        }
    }
}

/// Opens the parachutes of a vehicle falling faster than `CHUTE_OPEN_SPEED` along its gravity
/// in air thicker than `CHUTE_MIN_AIR`, and folds them once it falls slower than
/// `CHUTE_FOLD_SPEED`, rests, or leaves the air.
fn open_chutes(physics: &VehiclePhysics, chunks: &mut ChunkMap) {
    let mut open: Vec<(VehicleId, bool)> = Vec::new();
    for (id, vehicle) in chunks.vehicles().iter() {
        let chutes: Vec<Vec3> = physics.grids.get(&id).map_or_else(Vec::new, |grid| {
            grid.parts()
                .iter()
                .filter(|part| part.kind == PartKind::Parachute)
                .map(|part| vehicle.pose.to_world(part.centre()))
                .collect()
        });
        let air = chutes
            .iter()
            .map(|&at| chunks.air_at(at))
            .fold(0.0_f32, f32::max);
        let down =
            shared::vehicles::gravity_at(chunks, vehicle.centre_of_mass()).normalize_or_zero();
        let falling = vehicle.velocity.dot(down);
        let wanted = !chutes.is_empty()
            && !vehicle.anchored
            && air > CHUTE_MIN_AIR
            && if vehicle.chute_open {
                falling >= CHUTE_FOLD_SPEED
            } else {
                falling > CHUTE_OPEN_SPEED
            };
        if wanted != vehicle.chute_open {
            open.push((id, wanted));
        }
    }
    for (id, wanted) in open {
        if let Some(vehicle) = chunks.vehicles_mut().get_mut(id) {
            vehicle.chute_open = wanted;
        }
    }
}

/// Splits the vehicles whose grid changed into the parts no face joins any more, and takes out
/// those left without a block.
fn split_vehicles(physics: &mut VehiclePhysics, chunks: &mut ChunkMap) {
    let changed: Vec<VehicleId> = chunks
        .vehicles()
        .iter()
        .filter(|(id, vehicle)| physics.checked.get(id) != Some(&vehicle.revision()))
        .map(|(id, _)| id)
        .collect();
    for id in changed {
        let Some(vehicle) = chunks.vehicles_mut().get_mut(id) else {
            continue;
        };
        if vehicle.is_empty() {
            chunks.vehicles_mut().remove(id);
            physics.checked.remove(&id);
            continue;
        }
        let cut = vehicle.split_off();
        physics.checked.insert(id, vehicle.revision());
        for part in cut {
            if chunks.vehicles().len() >= shared::vehicles::MAX_VEHICLES {
                break;
            }
            let new = super::command::new_id(chunks);
            chunks.vehicles_mut().insert(new, part);
        }
    }
    physics
        .checked
        .retain(|id, _| chunks.vehicles().contains(*id));
}

/// Breaks the blocks that the hard contacts of the last step hit (`damage`), and returns them.
fn tear_off(physics: &mut VehiclePhysics, chunks: &mut ChunkMap) -> Vec<Torn> {
    let mut torn = Vec::new();
    for contact in physics.impacts.take() {
        for side in 0..2 {
            let Some(id) = super::damage::vehicle_of(&physics.world, contact.colliders[side])
            else {
                continue;
            };
            let Some(vehicle) = chunks.vehicles_mut().get_mut(id) else {
                continue;
            };
            if vehicle.anchored {
                continue;
            }
            let cells = super::damage::touched_cells(&contact.points[side]);
            let broken = super::damage::break_cells(vehicle, &cells, contact.force);
            torn.extend(broken.into_iter().map(|(cell, block)| Torn {
                vehicle: id,
                at: vehicle.pose.to_world(cell.as_vec3() + Vec3::splat(0.5)),
                block,
            }));
        }
    }
    torn
}

/// Makes a body for each new vehicle, rebuilds those whose grid changed, and drops those of
/// the vehicles gone.
fn sync_bodies(physics: &mut VehiclePhysics, chunks: &ChunkMap) {
    let vehicles = chunks.vehicles();
    let gone: Vec<VehicleId> = physics
        .bodies
        .keys()
        .copied()
        .filter(|id| !vehicles.contains(*id))
        .collect();
    for id in gone {
        if let Some(body) = physics.bodies.remove(&id) {
            physics.world.remove_body(body.handle);
        }
        physics.grids.remove(&id);
    }
    for (id, vehicle) in vehicles.iter() {
        match physics.bodies.get(&id) {
            None => {
                let body = make_body(&mut physics.world, id, vehicle);
                physics.bodies.insert(id, body);
                physics.grids.insert(id, forces::GridForces::of(vehicle));
            }
            Some(body) if body.revision != vehicle.revision() => {
                rebuild_body(physics, id, vehicle);
                physics.grids.insert(id, forces::GridForces::of(vehicle));
            }
            Some(body) if body.anchored != vehicle.anchored => {
                let handle = body.handle;
                if let Some(rb) = physics.world.bodies.get_mut(handle) {
                    rb.set_body_type(body_type(vehicle.anchored), true);
                    if vehicle.anchored {
                        rb.set_linvel(r::Vector::ZERO, false);
                        rb.set_angvel(r::Vector::ZERO, false);
                    }
                }
                if let Some(body) = physics.bodies.get_mut(&id) {
                    body.anchored = vehicle.anchored;
                }
            }
            Some(_) => {}
        }
        // the ergol burnt or poured weighs: the body takes the mass of the grid as it is now
        if let Some(body) = physics.bodies.get_mut(&id) {
            if body.mass_revision != vehicle.mass_revision() {
                body.mass_revision = vehicle.mass_revision();
                if let Some(rb) = physics.world.bodies.get_mut(body.handle) {
                    rb.set_additional_mass_properties(mass_properties(vehicle), false);
                }
            }
        }
    }
}

fn body_type(anchored: bool) -> r::RigidBodyType {
    if anchored {
        r::RigidBodyType::Fixed
    } else {
        r::RigidBodyType::Dynamic
    }
}

/// The mass properties of a grid, in Rapier's terms: the colliders weigh nothing.
fn mass_properties(vehicle: &Vehicle) -> r::MassProperties {
    let report = vehicle.mass();
    if report.mass <= 0.0 {
        return r::MassProperties::new(r::Vector::ZERO, 0.01, r::Vector::splat(0.01));
    }
    let i = report.inertia;
    let inertia = r::Matrix::from_cols(to_r(i.x_axis), to_r(i.y_axis), to_r(i.z_axis));
    r::MassProperties::with_inertia_matrix(to_r(report.centre), report.mass, inertia)
}

/// The cells of the grid the vehicle collides by: those of the blocks that collide, but the
/// parts the physics leaves out (`PartKind::is_out_of_collider`).
fn collider_cells(vehicle: &Vehicle) -> Vec<r::IVector> {
    vehicle
        .blocks()
        .filter(|(_, block)| block.get_hitbox() != BlockHitbox::None)
        .filter(|(_, block)| PartKind::of(block.id).is_none_or(|kind| !kind.is_out_of_collider()))
        .map(|(cell, _)| r::IVector::new(cell.x, cell.y, cell.z))
        .collect()
}

fn make_collider(vehicle: &Vehicle) -> Option<r::Collider> {
    let cells = collider_cells(vehicle);
    (!cells.is_empty()).then(|| {
        r::ColliderBuilder::voxels(r::Vector::ONE, &cells)
            .density(0.0)
            .friction(0.7)
            .restitution(0.05)
            .active_events(r::ActiveEvents::CONTACT_FORCE_EVENTS)
            .contact_force_event_threshold(super::damage::threshold(vehicle))
            .build()
    })
}

fn make_body(world: &mut r::PhysicsWorld, id: VehicleId, vehicle: &Vehicle) -> Body {
    let rb = r::RigidBodyBuilder::new(body_type(vehicle.anchored))
        .pose(r::Pose::from_parts(
            to_r(vehicle.pose.translation),
            quat_to_r(vehicle.pose.rotation),
        ))
        .linvel(to_r(vehicle.velocity))
        .angvel(to_r(vehicle.spin))
        .ccd_enabled(true)
        .additional_mass_properties(mass_properties(vehicle))
        .user_data(u128::from(id.0) + 1)
        .build();
    let handle = world.insert_body(rb);
    let collider =
        make_collider(vehicle).map(|collider| world.insert_collider(collider, Some(handle)));
    Body {
        handle,
        collider,
        revision: vehicle.revision(),
        mass_revision: vehicle.mass_revision(),
        anchored: vehicle.anchored,
        frozen: false,
        held: (r::Vector::ZERO, r::Vector::ZERO),
    }
}

/// Gives the body of `id` the collider and the mass of its grid as it is now, keeping where it
/// is and how it moves.
fn rebuild_body(physics: &mut VehiclePhysics, id: VehicleId, vehicle: &Vehicle) {
    let Some(body) = physics.bodies.get_mut(&id) else {
        return;
    };
    if let Some(collider) = body.collider.take() {
        physics.world.remove_collider(collider);
    }
    body.collider = make_collider(vehicle)
        .map(|collider| physics.world.insert_collider(collider, Some(body.handle)));
    body.revision = vehicle.revision();
    body.mass_revision = vehicle.mass_revision();
    body.anchored = vehicle.anchored;
    if let Some(rb) = physics.world.bodies.get_mut(body.handle) {
        rb.set_additional_mass_properties(mass_properties(vehicle), true);
        rb.set_body_type(body_type(vehicle.anchored), true);
    }
}

/// The world chunks each awake vehicle needs solid: those its world box, inflated by its speed
/// over `TERRAIN_LOOKAHEAD` and by `TERRAIN_MARGIN`, overlaps.
fn needed_terrain(physics: &VehiclePhysics, chunks: &ChunkMap) -> HashMap<VehicleId, Vec<IVec3>> {
    let mut needed = HashMap::new();
    let floor_chunk = global_block_to_chunk_pos(&IVec3::new(0, chunks.floor(), 0)).y;
    for (id, vehicle) in chunks.vehicles().iter() {
        if vehicle.anchored {
            continue;
        }
        // a driver about to wake it needs the ground under it
        let asleep = vehicle.controls.is_at_rest()
            && physics
                .bodies
                .get(&id)
                .and_then(|body| physics.world.bodies.get(body.handle))
                .is_some_and(|rb| rb.is_sleeping());
        if asleep {
            continue;
        }
        let Some((lo, hi)) = vehicle.world_box() else {
            continue;
        };
        let reach = Vec3::splat(TERRAIN_MARGIN) + vehicle.velocity.abs() * TERRAIN_LOOKAHEAD;
        let (mut lo, hi) = (
            global_block_to_chunk_pos(&(lo - reach).floor().as_ivec3()),
            global_block_to_chunk_pos(&(hi + reach).floor().as_ivec3()),
        );
        // under the world's floor no chunk ever loads: nothing there to wait for
        lo.y = lo.y.max(floor_chunk);
        let mut list = Vec::new();
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    list.push(IVec3::new(x, y, z));
                }
            }
        }
        needed.insert(id, list);
    }
    needed
}

/// Makes the needed chunks solid, rebuilds those whose blocks changed, and drops those no
/// vehicle needed for `TERRAIN_KEPT_TICKS`.
fn sync_terrain(
    physics: &mut VehiclePhysics,
    chunks: &ChunkMap,
    needed: &HashMap<VehicleId, Vec<IVec3>>,
    tick: u64,
) {
    let mut changed = HashSet::new();
    let mut seen = HashSet::new();
    for pos in chunks.changed_blocks() {
        if !physics.seen_changes.contains(&pos) {
            changed.insert(global_block_to_chunk_pos(&pos));
        }
        seen.insert(pos);
    }
    physics.seen_changes = seen;
    for chunk_pos in needed.values().flatten() {
        if !chunks.is_chunk_loaded(*chunk_pos) {
            continue;
        }
        let stale = changed.contains(chunk_pos);
        match physics.terrain.get_mut(chunk_pos) {
            Some(terrain) if !stale => terrain.last_needed = tick,
            _ => {
                if let Some(old) = physics.terrain.remove(chunk_pos) {
                    if let Some(collider) = old.collider {
                        physics.world.remove_collider(collider);
                    }
                }
                let collider = terrain_collider(chunks, *chunk_pos)
                    .map(|collider| physics.world.insert_collider(collider, None));
                physics.terrain.insert(
                    *chunk_pos,
                    Terrain {
                        collider,
                        last_needed: tick,
                    },
                );
            }
        }
    }
    // a chunk that changed while kept but not needed is rebuilt when needed again
    let old: Vec<IVec3> = physics
        .terrain
        .iter()
        .filter(|(pos, terrain)| {
            tick.saturating_sub(terrain.last_needed) > TERRAIN_KEPT_TICKS
                || (changed.contains(*pos) && terrain.last_needed != tick)
                || !chunks.is_chunk_loaded(**pos)
        })
        .map(|(pos, _)| *pos)
        .collect();
    for pos in old {
        if let Some(terrain) = physics.terrain.remove(&pos) {
            if let Some(collider) = terrain.collider {
                physics.world.remove_collider(collider);
            }
        }
    }
}

/// The voxel collider of the blocks of the world chunk at `chunk_pos` that collide.
fn terrain_collider(chunks: &ChunkMap, chunk_pos: IVec3) -> Option<r::Collider> {
    let chunk = chunks.chunk(chunk_pos)?;
    let cells: Vec<r::IVector> = chunk
        .iter()
        .filter(|(_, block)| block.get_hitbox() != BlockHitbox::None)
        .map(|(local, _)| r::IVector::new(local.x, local.y, local.z))
        .collect();
    (!cells.is_empty()).then(|| {
        r::ColliderBuilder::voxels(r::Vector::ONE, &cells)
            .translation(to_r((chunk_pos * CHUNK_SIZE).as_vec3()))
            .friction(0.8)
            .build()
    })
}

/// Freezes the vehicles whose terrain is not all known (`ChunkMap::is_chunk_known`), as the mobs
/// over unloaded chunks, and frees them once it is, going on as they went.
fn freeze_over_unloaded(
    physics: &mut VehiclePhysics,
    chunks: &ChunkMap,
    needed: &HashMap<VehicleId, Vec<IVec3>>,
) {
    for (id, list) in needed {
        let frozen = list.iter().any(|pos| !chunks.is_chunk_known(*pos));
        let Some(body) = physics.bodies.get_mut(id) else {
            continue;
        };
        if body.frozen == frozen || body.anchored {
            continue;
        }
        body.frozen = frozen;
        if let Some(rb) = physics.world.bodies.get_mut(body.handle) {
            if frozen {
                body.held = (rb.linvel(), rb.angvel());
            }
            rb.set_body_type(
                if frozen {
                    r::RigidBodyType::KinematicPositionBased
                } else {
                    r::RigidBodyType::Dynamic
                },
                true,
            );
            if !frozen {
                rb.set_linvel(body.held.0, true);
                rb.set_angvel(body.held.1, true);
            }
        }
    }
}

/// Puts the forces of this step on each moving body. Returns what each vehicle burnt for them
/// (`forces::Push::burn`, `forces::Push::ergol`) and asked of its electric motors and ion
/// thrusters (`forces::Push::asked`).
fn apply_forces(physics: &mut VehiclePhysics, chunks: &ChunkMap) -> Vec<(VehicleId, forces::Push)> {
    let mut pushes = Vec::new();
    let mut burnt = Vec::new();
    for (id, vehicle) in chunks.vehicles().iter() {
        let Some(body) = physics.bodies.get(&id) else {
            continue;
        };
        if body.anchored || body.frozen {
            continue;
        }
        let Some(rb) = physics.world.bodies.get(body.handle) else {
            continue;
        };
        if rb.is_sleeping() && vehicle.controls.is_at_rest() {
            pushes.push((body.handle, None));
            continue;
        }
        let Some(grid) = physics.grids.get(&id) else {
            continue;
        };
        let state = forces::BodyState {
            pose: shared::vehicles::VehiclePose {
                translation: from_r(rb.translation()),
                rotation: quat_from_r(*rb.rotation()),
            },
            centre: from_r(rb.center_of_mass()),
            velocity: from_r(rb.linvel()),
            spin: from_r(rb.angvel()),
            mass: rb.mass(),
            inertia: vehicle.mass().inertia,
        };
        let world = &physics.world;
        let own = body.handle;
        let cast = |from: Vec3, dir: Vec3, length: f32| {
            let ray = r::Ray::new(to_r(from), to_r(dir));
            world
                .cast_ray_and_get_normal(
                    &ray,
                    length,
                    true,
                    r::QueryFilter::default().exclude_rigid_body(own),
                )
                .map(|(_, hit)| (hit.time_of_impact, from_r(hit.normal)))
        };
        let push = forces::apply(
            grid,
            &vehicle.controls,
            forces::Running::of(vehicle),
            &state,
            chunks,
            &cast,
        );
        pushes.push((
            body.handle,
            Some((push.force, push.torque, !vehicle.controls.is_at_rest())),
        ));
        burnt.push((id, push));
    }
    for (handle, push) in pushes {
        let Some(rb) = physics.world.bodies.get_mut(handle) else {
            continue;
        };
        rb.reset_forces(false);
        // `reset_forces` leaves the torques of `add_force_at_point`: they would pile up
        rb.reset_torques(false);
        if let Some((force, torque, wake)) = push {
            rb.add_force(to_r(force), wake);
            rb.add_torque(to_r(torque), wake);
        }
    }
    burnt
}

/// Clamps the velocity of every body to `MAX_VEHICLE_SPEED` (`docs/rfcs/space-living.md`, 5.1),
/// so that the terrain loads in time ahead of a vehicle and f32 holds its position; in a solar
/// system, brings it down toward the limit of where it is (`Solar::eased`), and pushes it back
/// from the edge of the open space.
fn cap_speed(physics: &mut VehiclePhysics, chunks: &ChunkMap) {
    let max = shared::vehicles::MAX_VEHICLE_SPEED;
    for body in physics.bodies.values() {
        let Some(rb) = physics.world.bodies.get_mut(body.handle) else {
            continue;
        };
        let velocity = from_r(rb.linvel());
        if let Some(solar) = chunks.solar() {
            let at = from_r(rb.center_of_mass());
            let pushed = velocity + solar.push_back(at, velocity) * STEP;
            let eased = solar.eased(at, pushed, max, STEP);
            if eased != velocity {
                rb.set_linvel(to_r(eased), false);
            }
        } else if velocity.length() > max {
            rb.set_linvel(to_r(velocity.clamp_length_max(max)), false);
        }
    }
}

/// Copies the poses and velocities of the bodies back into the vehicles.
fn read_back(physics: &VehiclePhysics, chunks: &mut ChunkMap) {
    for (id, vehicle) in chunks.vehicles_mut().iter_mut() {
        let Some(body) = physics.bodies.get(&id) else {
            continue;
        };
        let Some(rb) = physics.world.bodies.get(body.handle) else {
            continue;
        };
        vehicle.pose.translation = from_r(rb.translation());
        vehicle.pose.rotation = quat_from_r(*rb.rotation()).normalize();
        if body.frozen || body.anchored {
            vehicle.velocity = Vec3::ZERO;
            vehicle.spin = Vec3::ZERO;
        } else {
            vehicle.velocity = from_r(rb.linvel());
            vehicle.spin = from_r(rb.angvel());
        }
    }
}

/// Takes each vehicle that left its frame of the solar system to the one it went into, its
/// motion kept, seen from there; an anchored one only where a planet comes upon it. The players
/// aboard follow (`aboard::carry`).
fn cross_frames(physics: &mut VehiclePhysics, chunks: &mut ChunkMap, tick: u64) {
    let Some(solar) = chunks.solar().cloned() else {
        return;
    };
    let clock = chunks.planet_clock();
    let time = clock.at(tick as f64);
    for (id, vehicle) in chunks.vehicles_mut().iter_mut() {
        let at = vehicle.centre_of_mass();
        let crossing = solar.crossing(at, time, clock.is_running(), &mut vehicle.sky_anchor);
        let Some(crossing) = crossing else {
            continue;
        };
        vehicle.cross(&crossing);
        let Some(body) = physics.bodies.get_mut(&id) else {
            continue;
        };
        body.held = (
            to_r(crossing.velocity(from_r(body.held.0))),
            to_r(crossing.turn * from_r(body.held.1)),
        );
        if let Some(rb) = physics.world.bodies.get_mut(body.handle) {
            let pose = r::Pose::from_parts(
                to_r(vehicle.pose.translation),
                quat_to_r(vehicle.pose.rotation),
            );
            rb.set_position(pose, true);
            if !body.anchored && !body.frozen {
                rb.set_linvel(to_r(vehicle.velocity), true);
                rb.set_angvel(to_r(vehicle.spin), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::parts::facing_block;
    use shared::vehicles::{Controls, VehiclePose};
    use shared::world::{liquid::surface_height, BlockData, BlockDirection, BlockId};

    const WATER_TOP: i32 = 9;

    /// A sea from `y = 0` to `WATER_TOP` over a stone bottom, in a box of 64 by 64.
    fn sea() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 47, 31));
        chunks.fill_box(
            IVec3::new(-32, -4, -32),
            IVec3::new(31, -1, 31),
            BlockId::Stone,
        );
        chunks.fill_box(
            IVec3::new(-32, 0, -32),
            IVec3::new(31, WATER_TOP, 31),
            BlockId::Water,
        );
        chunks.take_changed_blocks();
        chunks
    }

    fn ground() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 47, 31));
        chunks.fill_box(
            IVec3::new(-32, -4, -32),
            IVec3::new(31, -1, 31),
            BlockId::Stone,
        );
        chunks.take_changed_blocks();
        chunks
    }

    fn surface() -> f32 {
        WATER_TOP as f32 + surface_height(0)
    }

    fn slab(id: BlockId, size: IVec3) -> Vec<(IVec3, BlockData)> {
        let mut blocks = Vec::new();
        for x in 0..size.x {
            for y in 0..size.y {
                for z in 0..size.z {
                    blocks.push((
                        IVec3::new(x, y, z),
                        BlockData::new(id, BlockDirection::Front),
                    ));
                }
            }
        }
        blocks
    }

    fn run(chunks: &mut ChunkMap, physics: &mut VehiclePhysics, ticks: u64) {
        for tick in 0..ticks {
            step(physics, chunks, tick);
        }
    }

    /// Launches a vehicle of `blocks` at `at`, its tank full, as `/vehicle spawn` does.
    fn launch(chunks: &mut ChunkMap, blocks: Vec<(IVec3, BlockData)>, at: Vec3) -> VehicleId {
        let id = VehicleId(1 + chunks.vehicles().len() as u64);
        let mut vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(at));
        vehicle.fuel = shared::vehicles::fuel::MAX_FUEL;
        chunks.vehicles_mut().insert(id, vehicle);
        id
    }

    /// The lowest and the highest world height of the vehicle's blocks.
    fn heights(chunks: &ChunkMap, id: VehicleId) -> (f32, f32) {
        let (lo, hi) = chunks.vehicles().get(id).unwrap().world_box().unwrap();
        (lo.y, hi.y)
    }

    #[test]
    fn a_wooden_raft_floats_at_the_surface_and_a_stone_one_sinks() {
        let mut chunks = sea();
        let mut physics = VehiclePhysics::default();
        let wood = launch(
            &mut chunks,
            slab(BlockId::OakPlanks, IVec3::new(5, 1, 5)),
            Vec3::new(-15.0, 12.0, 0.0),
        );
        let stone = launch(
            &mut chunks,
            slab(BlockId::Stone, IVec3::new(5, 1, 5)),
            Vec3::new(10.0, 12.0, 0.0),
        );
        run(&mut chunks, &mut physics, 600);

        let (bottom, top) = heights(&chunks, wood);
        assert!(
            bottom < surface() && top > surface(),
            "the raft floats: {bottom}..{top}"
        );
        let raft = chunks.vehicles().get(wood).unwrap();
        assert!(
            raft.velocity.length() < 0.2,
            "the raft settled: {}",
            raft.velocity
        );
        assert!(raft.pose.tilt() < 0.05, "the raft stays flat");

        let (bottom, _) = heights(&chunks, stone);
        assert!(bottom < 1.0, "the stone raft lies on the bottom: {bottom}");
    }

    #[test]
    fn a_dense_hull_floats_on_the_air_of_its_hold() {
        // a bowl of dirt: a floor and three layers of walls, open on top
        let size = IVec3::new(9, 4, 9);
        let hull: Vec<(IVec3, BlockData)> = slab(BlockId::Dirt, size)
            .into_iter()
            .filter(|(cell, _)| {
                cell.y == 0
                    || cell.x == 0
                    || cell.z == 0
                    || cell.x == size.x - 1
                    || cell.z == size.z - 1
            })
            .collect();
        assert!(BlockId::Dirt.density() > 1.0, "dirt sinks on its own");
        let mut chunks = sea();
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, hull, Vec3::new(0.0, 11.0, 0.0));
        run(&mut chunks, &mut physics, 600);
        let (bottom, top) = heights(&chunks, id);
        assert!(
            bottom < surface() && top > surface(),
            "the hull floats: {bottom}..{top}"
        );
    }

    #[test]
    fn a_vehicle_dropped_on_the_ground_comes_to_rest_on_it() {
        let mut chunks = ground();
        let mut physics = VehiclePhysics::default();
        let id = launch(
            &mut chunks,
            slab(BlockId::OakPlanks, IVec3::new(3, 2, 3)),
            Vec3::new(0.0, 6.0, 0.0),
        );
        run(&mut chunks, &mut physics, 300);
        let (bottom, _) = heights(&chunks, id);
        assert!(
            (-0.05..0.1).contains(&bottom),
            "it rests on the ground: {bottom}"
        );
        assert!(physics.is_resting(id), "and sleeps there");
    }

    #[test]
    fn a_vehicle_falls_when_the_ground_under_it_is_broken() {
        let mut chunks = ground();
        let mut physics = VehiclePhysics::default();
        let id = launch(
            &mut chunks,
            slab(BlockId::OakPlanks, IVec3::new(2, 1, 2)),
            Vec3::new(0.0, 1.0, 0.0),
        );
        run(&mut chunks, &mut physics, 120);
        let (rested, _) = heights(&chunks, id);
        // a pit under it, the world's change log not yet emptied by a broadcast
        for x in -2..4 {
            for z in -2..4 {
                for y in -4..0 {
                    chunks.remove_block(IVec3::new(x, y, z));
                }
            }
        }
        physics.wake(id);
        for tick in 120..240 {
            step(&mut physics, &mut chunks, tick);
        }
        let (bottom, _) = heights(&chunks, id);
        assert!(
            bottom < rested - 2.0,
            "it fell into the pit: {rested} -> {bottom}"
        );
    }

    #[test]
    fn a_vehicle_over_unloaded_chunks_waits_for_them() {
        let mut chunks = ground();
        let mut physics = VehiclePhysics::default();
        // over a column of chunks of which those below are not loaded
        let id = launch(
            &mut chunks,
            slab(BlockId::OakPlanks, IVec3::new(2, 1, 2)),
            Vec3::new(0.0, 4.0, 0.0),
        );
        for y in -1..=0 {
            chunks.remove_chunk(IVec3::new(0, y, 0));
        }
        run(&mut chunks, &mut physics, 120);
        let (bottom, _) = heights(&chunks, id);
        assert!((bottom - 4.0).abs() < 0.01, "it did not move: {bottom}");
    }

    /// A raft with a helm facing `-Z`, a propeller at its stern and an engine, or none.
    fn boat(engine: bool) -> Vec<(IVec3, BlockData)> {
        let mut blocks = slab(BlockId::OakPlanks, IVec3::new(3, 1, 6));
        blocks.push((
            IVec3::new(1, 1, 1),
            BlockData::new(BlockId::VehicleHelm, BlockDirection::Front),
        ));
        if engine {
            blocks.push((
                IVec3::new(1, 1, 4),
                BlockData::new(BlockId::VehicleEngine, BlockDirection::Front),
            ));
        }
        blocks.push((
            IVec3::new(1, 0, 6),
            facing_block(BlockId::VehiclePropeller, IVec3::Z),
        ));
        blocks
    }

    #[test]
    fn a_powered_propeller_drives_a_boat_forward_and_none_without_an_engine() {
        let mut chunks = sea();
        let mut physics = VehiclePhysics::default();
        let powered = launch(&mut chunks, boat(true), Vec3::new(-15.0, 9.5, 10.0));
        let unpowered = launch(&mut chunks, boat(false), Vec3::new(15.0, 9.5, 10.0));
        run(&mut chunks, &mut physics, 120);
        let start = |id| chunks.vehicles().get(id).unwrap().centre_of_mass();
        let (from_powered, from_unpowered) = (start(powered), start(unpowered));
        for id in [powered, unpowered] {
            chunks.vehicles_mut().get_mut(id).unwrap().controls = Controls {
                forward: 1.0,
                ..Controls::IDLE
            };
        }
        for tick in 120..300 {
            step(&mut physics, &mut chunks, tick);
        }
        let moved = |id, from: Vec3| chunks.vehicles().get(id).unwrap().centre_of_mass() - from;
        let ahead = moved(powered, from_powered);
        assert!(
            ahead.z < -5.0,
            "the boat went forward, toward its helm's -Z: {ahead}"
        );
        assert!(
            moved(unpowered, from_unpowered).length() < 0.5,
            "no engine, no thrust"
        );
    }

    #[test]
    fn an_engine_burns_its_fuel_and_drives_nothing_dry_but_for_a_creative_driver() {
        let mut chunks = sea();
        let mut physics = VehiclePhysics::default();
        let fuelled = launch(&mut chunks, boat(true), Vec3::new(-15.0, 9.5, 10.0));
        let dry = launch(&mut chunks, boat(true), Vec3::new(15.0, 9.5, 10.0));
        let free = launch(&mut chunks, boat(true), Vec3::new(0.0, 9.5, 10.0));
        for id in [dry, free] {
            chunks.vehicles_mut().get_mut(id).unwrap().fuel = 0.0;
        }
        chunks.vehicles_mut().get_mut(free).unwrap().free_fuel = true;
        run(&mut chunks, &mut physics, 120);
        let vehicle = |chunks: &ChunkMap, id| chunks.vehicles().get(id).unwrap().clone();
        let from = [fuelled, dry, free].map(|id| vehicle(&chunks, id).centre_of_mass());
        let full = vehicle(&chunks, fuelled).fuel;
        assert_eq!(
            full,
            shared::vehicles::fuel::MAX_FUEL,
            "idle, it burns nothing"
        );
        for id in [fuelled, dry, free] {
            chunks.vehicles_mut().get_mut(id).unwrap().controls = Controls {
                forward: 1.0,
                ..Controls::IDLE
            };
        }
        for tick in 120..300 {
            step(&mut physics, &mut chunks, tick);
        }
        let [fuelled_moved, dry_moved, free_moved] = [fuelled, dry, free]
            .into_iter()
            .zip(from)
            .map(|(id, from)| vehicle(&chunks, id).centre_of_mass() - from)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert!(fuelled_moved.z < -5.0, "it went: {fuelled_moved}");
        assert!(vehicle(&chunks, fuelled).fuel < full, "and burnt fuel");
        assert!(dry_moved.length() < 0.5, "dry, it stays: {dry_moved}");
        assert!(
            free_moved.z < -5.0,
            "a Creative driver's goes: {free_moved}"
        );
        assert_eq!(vehicle(&chunks, free).fuel, 0.0, "burning none");
    }

    /// The blocks of the prefab `name` (`assets/vehicles`).
    fn prefab(name: &str) -> Vec<(IVec3, BlockData)> {
        let (_, text) = crate::vehicles::command::PREFABS
            .iter()
            .find(|(prefab, _)| *prefab == name)
            .expect("a prefab");
        shared::vehicles::blueprint::Blueprint::parse(text)
            .and_then(|blueprint| blueprint.blocks())
            .expect("a prefab reads")
    }

    /// A flat stone ground under a strip of loaded chunks long toward `-Z`, for a run-up.
    fn runway() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-48, -16, -400), IVec3::new(47, 79, 47));
        chunks.fill_box(
            IVec3::new(-48, -4, -400),
            IVec3::new(47, -1, 47),
            BlockId::Stone,
        );
        chunks.take_changed_blocks();
        chunks
    }

    /// A sea of 128 by 128.
    fn wide_sea() -> ChunkMap {
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-64, -16, -64), IVec3::new(63, 47, 63));
        chunks.fill_box(
            IVec3::new(-64, -4, -64),
            IVec3::new(63, -1, 63),
            BlockId::Stone,
        );
        chunks.fill_box(
            IVec3::new(-64, 0, -64),
            IVec3::new(63, WATER_TOP, 63),
            BlockId::Water,
        );
        chunks.take_changed_blocks();
        chunks
    }

    fn drive(chunks: &mut ChunkMap, id: VehicleId, controls: Controls) {
        chunks.vehicles_mut().get_mut(id).unwrap().controls = controls;
    }

    fn ticks(chunks: &mut ChunkMap, physics: &mut VehiclePhysics, from: u64, count: u64) {
        for tick in from..from + count {
            step(physics, chunks, tick);
        }
    }

    fn yaw(chunks: &ChunkMap, id: VehicleId) -> f32 {
        shared::vehicles::aboard::yaw_of(chunks.vehicles().get(id).unwrap().pose.rotation)
    }

    /// The turn from `from` to `to`, in `-PI..PI`.
    fn turned(from: f32, to: f32) -> f32 {
        use std::f32::consts::{PI, TAU};
        (to - from + PI).rem_euclid(TAU) - PI
    }

    #[test]
    fn a_driver_at_the_helm_steers_its_vehicle_and_lets_go_once_it_stands_up() {
        use shared::messages::{NetworkAction, PlayerFrameInput};
        use shared::players::Player;
        use shared::vehicles::aboard::Deck;
        let mut chunks = sea();
        let id = launch(&mut chunks, boat(true), Vec3::new(0.0, 9.5, 10.0));
        let mut driver = Player::default();
        let helm = IVec3::new(1, 1, 1);
        assert!(shared::players::sitting::sit(
            &mut driver,
            helm,
            BlockDirection::Front
        ));
        driver.deck = Some(Deck {
            vehicle: id,
            position: driver.position,
            velocity: Vec3::ZERO,
        });
        let input = PlayerFrameInput {
            inputs: [NetworkAction::MoveForward, NetworkAction::MoveLeft]
                .into_iter()
                .collect(),
            ..Default::default()
        };
        crate::vehicles::helm::steer(&driver, &input, &mut chunks, (0.0, false));
        let controls = chunks.vehicles().get(id).unwrap().controls;
        assert!(
            controls.forward > 0.0 && controls.turn < 0.0,
            "{controls:?}"
        );
        let mut players = std::collections::HashMap::from([(1, driver)]);
        crate::vehicles::helm::idle_unmanned(&mut chunks, players.iter());
        assert!(
            !chunks.vehicles().get(id).unwrap().controls.is_idle(),
            "still driven"
        );
        players.get_mut(&1).unwrap().sitting = None;
        crate::vehicles::helm::idle_unmanned(&mut chunks, players.iter());
        assert!(
            chunks.vehicles().get(id).unwrap().controls.is_idle(),
            "let go"
        );
    }

    #[test]
    fn the_motorboat_goes_ahead_and_turns_to_the_side_its_driver_steers_to() {
        for side in [1.0, -1.0] {
            let mut chunks = wide_sea();
            let mut physics = VehiclePhysics::default();
            let id = launch(&mut chunks, prefab("motorboat"), Vec3::new(0.0, 10.0, 30.0));
            ticks(&mut chunks, &mut physics, 0, 180);
            let (from, from_yaw) = (
                chunks.vehicles().get(id).unwrap().centre_of_mass(),
                yaw(&chunks, id),
            );
            drive(
                &mut chunks,
                id,
                Controls {
                    forward: 1.0,
                    ..Controls::IDLE
                },
            );
            ticks(&mut chunks, &mut physics, 180, 120);
            let ahead = chunks.vehicles().get(id).unwrap().centre_of_mass() - from;
            assert!(ahead.z < -4.0, "the boat went ahead: {ahead}");
            let straight = yaw(&chunks, id);
            drive(
                &mut chunks,
                id,
                Controls {
                    forward: 1.0,
                    turn: side,
                    rise: 0.0,
                    ..Controls::IDLE
                },
            );
            ticks(&mut chunks, &mut physics, 300, 120);
            // A turn to the right lowers the yaw, which grows to the left
            let turn = turned(straight, yaw(&chunks, id));
            assert!(
                turn * -side > 0.3,
                "turned {turn} for {side} (from {from_yaw})"
            );
            assert!(
                chunks.vehicles().get(id).unwrap().pose.tilt() < 0.5,
                "and stays up"
            );
        }
    }

    /// The bug caught: a vehicle whose wheels do not carry it drags its hull and barely moves,
    /// and its driver is never told why (`Vehicle::hull_on_ground`, the driver's line); or one
    /// on its wheels told it drags.
    #[test]
    fn a_vehicle_on_its_wheels_holds_its_hull_off_the_ground_and_one_wheeled_on_a_side_drags() {
        for name in crate::vehicles::command::PREFABS
            .iter()
            .map(|(name, _)| *name)
        {
            let blocks = prefab(name);
            if !blocks.iter().any(|(_, b)| b.id == BlockId::VehicleWheel) {
                continue;
            }
            let mut chunks = runway();
            let mut physics = VehiclePhysics::default();
            let id = launch(&mut chunks, blocks, Vec3::new(0.0, 1.5, 0.0));
            ticks(&mut chunks, &mut physics, 0, 180);
            let vehicle = chunks.vehicles().get(id).unwrap();
            assert!(
                !vehicle.hull_on_ground(&chunks),
                "{name} rests on its wheels"
            );
        }

        // a deck of planks, its two wheels on its left side
        let mut blocks = slab(BlockId::OakPlanks, IVec3::new(3, 1, 5));
        for z in [0, 4] {
            blocks.push((
                IVec3::new(-1, 0, z),
                facing_block(BlockId::VehicleWheel, IVec3::NEG_X),
            ));
        }
        let mut chunks = runway();
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, blocks, Vec3::new(0.0, 1.5, 0.0));
        ticks(&mut chunks, &mut physics, 0, 180);
        let vehicle = chunks.vehicles().get(id).unwrap();
        assert!(vehicle.hull_on_ground(&chunks), "dragging");
    }

    #[test]
    fn the_buggy_drives_ahead_on_the_ground_and_turns_where_steered() {
        let mut chunks = runway();
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, prefab("buggy"), Vec3::new(0.0, 1.5, 0.0));
        ticks(&mut chunks, &mut physics, 0, 120);
        let from = chunks.vehicles().get(id).unwrap().centre_of_mass();
        drive(
            &mut chunks,
            id,
            Controls {
                forward: 1.0,
                ..Controls::IDLE
            },
        );
        ticks(&mut chunks, &mut physics, 120, 180);
        let vehicle = chunks.vehicles().get(id).unwrap();
        let ahead = vehicle.centre_of_mass() - from;
        assert!(
            ahead.z < -10.0 && ahead.x.abs() < ahead.z.abs() * 0.3,
            "drove ahead: {ahead}"
        );
        assert!(vehicle.pose.tilt() < 0.3, "on its wheels");
        let straight = yaw(&chunks, id);
        drive(
            &mut chunks,
            id,
            Controls {
                forward: 1.0,
                turn: -1.0,
                rise: 0.0,
                ..Controls::IDLE
            },
        );
        ticks(&mut chunks, &mut physics, 300, 60);
        assert!(turned(straight, yaw(&chunks, id)) > 0.3, "turned left");
        drive(&mut chunks, id, Controls::IDLE);
        ticks(&mut chunks, &mut physics, 360, 600);
        let speed = chunks.vehicles().get(id).unwrap().velocity.length();
        assert!(speed < 1.0, "rolls to a stop: {speed}");
    }

    #[test]
    fn the_biplane_takes_off_from_a_run_up() {
        let mut chunks = runway();
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, prefab("biplane"), Vec3::new(0.0, 2.0, 20.0));
        ticks(&mut chunks, &mut physics, 0, 120);
        let ground = chunks.vehicles().get(id).unwrap().centre_of_mass().y;
        drive(
            &mut chunks,
            id,
            Controls {
                forward: 1.0,
                ..Controls::IDLE
            },
        );
        let mut pulled = None;
        for tick in 120..900 {
            step(&mut physics, &mut chunks, tick);
            let vehicle = chunks.vehicles().get(id).unwrap();
            // Pulled up for a second once fast, then let go
            if pulled.is_none() && vehicle.velocity.length() > 18.0 {
                pulled = Some(tick);
            }
            let rise = if pulled.is_some_and(|at| tick < at + 60) {
                1.0
            } else {
                0.0
            };
            drive(
                &mut chunks,
                id,
                Controls {
                    forward: 1.0,
                    turn: 0.0,
                    rise,
                    ..Controls::IDLE
                },
            );
        }
        let vehicle = chunks.vehicles().get(id).unwrap();
        let height = vehicle.centre_of_mass().y;
        assert!(height > ground + 6.0, "it flies: {ground} -> {height}");
        assert!(
            vehicle.pose.tilt() < 0.8,
            "level enough: {}",
            vehicle.pose.tilt()
        );
    }

    #[test]
    fn the_airship_holds_its_height_and_climbs_when_asked() {
        let mut chunks = runway();
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, prefab("airship"), Vec3::new(0.0, 30.0, 0.0));
        ticks(&mut chunks, &mut physics, 0, 300);
        let held = chunks.vehicles().get(id).unwrap().centre_of_mass().y;
        ticks(&mut chunks, &mut physics, 300, 300);
        let later = chunks.vehicles().get(id).unwrap().centre_of_mass().y;
        assert!(
            (later - held).abs() < 1.5,
            "held its height: {held} -> {later}"
        );
        assert!(later > 10.0, "in the air: {later}");
        drive(
            &mut chunks,
            id,
            Controls {
                rise: 1.0,
                ..Controls::IDLE
            },
        );
        ticks(&mut chunks, &mut physics, 600, 240);
        let climbed = chunks.vehicles().get(id).unwrap().centre_of_mass().y;
        assert!(climbed > later + 4.0, "climbed: {later} -> {climbed}");
    }

    #[test]
    fn the_airship_goes_ahead_on_its_propellers() {
        let mut chunks = runway();
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, prefab("airship"), Vec3::new(0.0, 30.0, 0.0));
        ticks(&mut chunks, &mut physics, 0, 120);
        let from = chunks.vehicles().get(id).unwrap().centre_of_mass();
        drive(
            &mut chunks,
            id,
            Controls {
                forward: 1.0,
                ..Controls::IDLE
            },
        );
        ticks(&mut chunks, &mut physics, 120, 300);
        let ahead = chunks.vehicles().get(id).unwrap().centre_of_mass() - from;
        assert!(ahead.z < -5.0, "it went ahead: {ahead}");
        assert_eq!(chunks.vehicles().len(), 1, "in one piece");
    }

    /// From rest, how far the motorboat goes in four seconds with `forward` held.
    fn motorboat_run(forward: f32) -> f32 {
        let mut chunks = wide_sea();
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, prefab("motorboat"), Vec3::new(0.0, 10.0, 0.0));
        ticks(&mut chunks, &mut physics, 0, 180);
        let from = chunks.vehicles().get(id).unwrap().centre_of_mass();
        drive(
            &mut chunks,
            id,
            Controls {
                forward,
                ..Controls::IDLE
            },
        );
        ticks(&mut chunks, &mut physics, 180, 240);
        (chunks.vehicles().get(id).unwrap().centre_of_mass() - from).length()
    }

    #[test]
    fn a_boat_backs_off_slower_than_it_goes_ahead() {
        let (ahead, back) = (motorboat_run(1.0), motorboat_run(-1.0));
        assert!(back > 1.0, "it backs off: {back}");
        assert!(back < ahead * 0.7, "slower: {back} back, {ahead} ahead");
    }

    #[test]
    fn a_vehicle_falling_out_of_the_world_is_lost() {
        // nothing under the loaded chunks: the world's floor is their bottom
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(15, 31, 15));
        chunks.set_floor(-16);
        let mut physics = VehiclePhysics::default();
        let id = launch(
            &mut chunks,
            slab(BlockId::OakPlanks, IVec3::ONE),
            Vec3::ZERO,
        );
        let mut lost_at = None;
        for tick in 0..1200 {
            step(&mut physics, &mut chunks, tick);
            if !chunks.vehicles().contains(id) {
                lost_at = Some(tick);
                break;
            }
        }
        assert!(lost_at.is_some(), "still in the world, falling or frozen");
        step(&mut physics, &mut chunks, 1200);
        assert!(physics.bodies.is_empty(), "nor in the physics");
    }

    /// The bug caught: a vehicle falling or thrown faster than the terrain loads ahead of it
    /// (`docs/rfcs/space-living.md`, 5.1).
    #[test]
    fn a_vehicle_never_goes_faster_than_the_cap() {
        let cap = shared::vehicles::MAX_VEHICLE_SPEED;
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 639, 31));
        let mut physics = VehiclePhysics::default();
        // dense, so that the air does not hold it back under the cap
        let falling = launch(
            &mut chunks,
            slab(BlockId::Stone, IVec3::new(2, 2, 2)),
            Vec3::new(-8.0, 600.0, 0.0),
        );
        let thrown = launch(
            &mut chunks,
            slab(BlockId::OakPlanks, IVec3::new(2, 1, 2)),
            Vec3::new(8.0, 600.0, 0.0),
        );
        chunks.vehicles_mut().get_mut(thrown).unwrap().velocity = Vec3::new(0.0, 0.0, cap * 4.0);
        let mut fastest: f32 = 0.0;
        for tick in 0..300 {
            step(&mut physics, &mut chunks, tick);
            for id in [falling, thrown] {
                let speed = chunks.vehicles().get(id).unwrap().velocity.length();
                assert!(speed <= cap + 1e-3, "{speed} at {tick}");
            }
            fastest = fastest.max(chunks.vehicles().get(falling).unwrap().velocity.length());
        }
        assert!(fastest > cap * 0.95, "the fall reached the cap: {fastest}");
    }

    #[test]
    fn a_crash_into_a_wall_tears_blocks_off_and_a_landing_breaks_none() {
        let mut chunks = ground();
        chunks.fill_box(
            IVec3::new(-14, 0, -8),
            IVec3::new(-12, 6, 8),
            BlockId::Stone,
        );
        chunks.take_changed_blocks();
        let mut physics = VehiclePhysics::default();
        let blocks = slab(BlockId::OakPlanks, IVec3::new(3, 2, 3));
        let count = blocks.len();
        let landed = launch(&mut chunks, blocks.clone(), Vec3::new(8.0, 1.5, 0.0));
        let crashed = launch(&mut chunks, blocks, Vec3::new(0.0, 0.05, -1.5));
        chunks.vehicles_mut().get_mut(crashed).unwrap().velocity = Vec3::new(-40.0, 0.0, 0.0);
        let torn: Vec<Torn> = (0..90)
            .flat_map(|tick| step(&mut physics, &mut chunks, tick))
            .collect();
        assert_eq!(
            chunks.vehicles().get(landed).map(Vehicle::len),
            Some(count),
            "a landing"
        );
        let left: usize = chunks
            .vehicles()
            .iter()
            .filter(|(id, _)| *id != landed)
            .map(|(_, vehicle)| vehicle.len())
            .sum();
        assert!(
            left < count,
            "the crash tore blocks off: {left} of {count} left"
        );
        assert_eq!(torn.len(), count - left, "each block torn is told");
        assert!(
            torn.iter()
                .all(|piece| piece.vehicle != landed && piece.at.x < 0.0),
            "off the crashed vehicle, where it hit the wall"
        );
    }

    /// The Sparrow at `at`, its ergol full, and `ballast` layers of stone on its cockpit.
    fn sparrow(chunks: &mut ChunkMap, at: Vec3, ballast: i32) -> VehicleId {
        let mut blocks = prefab("sparrow");
        let top = blocks.iter().map(|(cell, _)| cell.y).max().unwrap();
        let (lo, hi) = blocks
            .iter()
            .fold((IVec3::MAX, IVec3::MIN), |(lo, hi), (cell, _)| {
                (lo.min(*cell), hi.max(*cell))
            });
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        for y in top + 1..=top + ballast {
            for x in lo.x..=hi.x {
                for z in lo.z..=hi.z {
                    blocks.push((IVec3::new(x, y, z), stone));
                }
            }
        }
        let id = launch(chunks, blocks, at);
        let vehicle = chunks.vehicles_mut().get_mut(id).unwrap();
        vehicle.set_ergol(shared::vehicles::ergol::capacity(vehicle));
        id
    }

    /// A stone pad under the vault of Space, loaded up into the Void.
    fn launch_pad() -> (ChunkMap, shared::world::Vault) {
        let vault = shared::world::Vault::new(400, 1500).unwrap();
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-48, -16, -48), IVec3::new(47, 1615, 47));
        chunks.fill_box(
            IVec3::new(-16, -4, -16),
            IVec3::new(15, -1, 15),
            BlockId::Stone,
        );
        chunks.set_vault(Some(vault));
        chunks.take_changed_blocks();
        (chunks, vault)
    }

    const CLIMB: Controls = Controls {
        forward: 0.0,
        turn: 0.0,
        rise: 1.0,
        ..Controls::IDLE
    };

    /// The bug caught: a rocket that cannot reach Space on its own ergol, whose nozzles choke
    /// in the thin air, or that burns none (`docs/rfcs/space-living.md`, 5.2).
    #[test]
    fn the_sparrow_full_of_ergol_flies_from_the_ground_into_the_void() {
        let (mut chunks, vault) = launch_pad();
        let mut physics = VehiclePhysics::default();
        let id = sparrow(&mut chunks, Vec3::new(0.0, 2.0, 0.0), 0);
        let full = chunks.vehicles().get(id).unwrap().ergol();
        ticks(&mut chunks, &mut physics, 0, 120);
        drive(&mut chunks, id, CLIMB);
        let seconds = 120;
        let mut reached = None;
        for tick in 120..120 + seconds * shared::REALTIME_TICKS_PER_SECOND {
            step(&mut physics, &mut chunks, tick);
            let vehicle = chunks.vehicles().get(id).unwrap();
            if vehicle.centre_of_mass().y > vault.void_bottom as f32 {
                reached = Some(tick);
                break;
            }
        }
        let vehicle = chunks.vehicles().get(id).unwrap();
        assert!(
            reached.is_some(),
            "it reached the Void: stuck at {} with {} ergol",
            vehicle.centre_of_mass().y,
            vehicle.ergol()
        );
        assert!(
            vehicle.ergol() > 0.0 && vehicle.ergol() < full,
            "it burnt some of its ergol, not all: {} of {full}",
            vehicle.ergol()
        );
        assert!(
            vehicle.pose.tilt() < 0.5,
            "upright: {}",
            vehicle.pose.tilt()
        );
    }

    /// The bug caught: a rocket lifting whatever it carries.
    #[test]
    fn an_overloaded_sparrow_does_not_leave_its_pad() {
        let (mut chunks, _) = launch_pad();
        let mut physics = VehiclePhysics::default();
        // stone weighing twice its tanks, full
        let mass = |id: BlockId| {
            Vehicle::from_blocks(
                [(IVec3::ZERO, BlockData::new(id, BlockDirection::Front))],
                VehiclePose::default(),
            )
            .mass()
            .mass
        };
        let probe = Vehicle::from_blocks(prefab("sparrow"), VehiclePose::default());
        let tanks = shared::vehicles::ergol::tanks(&probe) as f32;
        let full_tank = mass(BlockId::ErgolTank)
            + shared::vehicles::ergol::mass_of(shared::vehicles::ergol::TANK_ERGOL);
        let (lo, hi) = probe.bounds().unwrap();
        let layer = ((hi.x - lo.x + 1) * (hi.z - lo.z + 1)) as f32;
        let layers = (2.0 * tanks * full_tank / (mass(BlockId::Stone) * layer)).ceil() as i32;
        let id = sparrow(&mut chunks, Vec3::new(0.0, 2.0, 0.0), layers);
        ticks(&mut chunks, &mut physics, 0, 120);
        let rest = chunks.vehicles().get(id).unwrap().centre_of_mass().y;
        drive(&mut chunks, id, CLIMB);
        ticks(&mut chunks, &mut physics, 120, 300);
        let vehicle = chunks.vehicles().get(id).unwrap();
        let after = vehicle.centre_of_mass().y;
        assert!(after < rest + 1.0, "it stays on its pad: {rest} -> {after}");
        assert!(vehicle.ergol() > 0.0, "with ergol to burn");
    }

    /// The bug caught: a landing gear that does not hold a ship on the side of a body, so that
    /// it slides off, or that a throttle does not free.
    #[test]
    fn a_landing_gear_holds_a_ship_on_the_side_of_a_body_and_a_throttle_lifts_it() {
        let body = shared::world::Body {
            centre: IVec3::new(0, 40, 0),
            half: 8.0,
            strength: 1.0,
            round: false,
        };
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-16, 16, -16), IVec3::new(31, 63, 15));
        let (lo, hi) = body.cell_bounds();
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let cell = IVec3::new(x, y, z);
                    if body.holds_cell(cell) {
                        chunks
                            .set_block(cell, BlockData::new(BlockId::Stone, BlockDirection::Front));
                    }
                }
            }
        }
        chunks.set_bodies(shared::world::Bodies::new(vec![body]));
        chunks.take_changed_blocks();
        // a plate of planks standing on four gears toward the body's +X face
        let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
        let mut blocks = Vec::new();
        for y in -1..=1 {
            for z in -1..=1 {
                blocks.push((IVec3::new(1, y, z), planks));
                if y != 0 && z != 0 {
                    blocks.push((
                        IVec3::new(0, y, z),
                        facing_block(BlockId::LandingGear, IVec3::NEG_X),
                    ));
                }
            }
        }
        let face = (0..)
            .take_while(|x| body.holds_cell(body.centre + IVec3::X * *x))
            .last()
            .unwrap();
        let at = Vec3::new(
            (body.centre.x + face + 3) as f32,
            body.centre.y as f32 + 0.5,
            0.5,
        );
        let mut physics = VehiclePhysics::default();
        let id = launch(&mut chunks, blocks, at);
        ticks(&mut chunks, &mut physics, 0, 240);
        let vehicle = chunks.vehicles().get(id).unwrap();
        assert!(
            vehicle.anchored && vehicle.gear_held,
            "held by its gear at {}",
            vehicle.pose.translation
        );
        let held = vehicle.pose.translation;
        assert!(
            held.x < at.x,
            "it fell toward the face: {} -> {}",
            at.x,
            held.x
        );
        ticks(&mut chunks, &mut physics, 240, 120);
        let still = chunks.vehicles().get(id).unwrap().pose.translation;
        assert!(still.distance(held) < 1e-3, "and stays: {held} -> {still}");
        drive(
            &mut chunks,
            id,
            Controls {
                forward: 1.0,
                ..Controls::IDLE
            },
        );
        ticks(&mut chunks, &mut physics, 360, 1);
        let vehicle = chunks.vehicles().get(id).unwrap();
        assert!(
            !vehicle.anchored && !vehicle.gear_held,
            "a throttle lifts it"
        );
    }

    /// The bug caught: a parachute that does not open in a fall through the air, or that brakes
    /// in the Void.
    #[test]
    fn a_parachute_slows_a_fall_in_the_air_and_not_in_the_void() {
        let planks = BlockData::new(BlockId::OakPlanks, BlockDirection::Front);
        let capsule = |chute: bool| {
            let mut blocks = slab(BlockId::OakPlanks, IVec3::new(2, 1, 2));
            if chute {
                blocks.push((
                    IVec3::new(0, 1, 0),
                    facing_block(BlockId::VehicleParachute, IVec3::Y),
                ));
            } else {
                blocks.push((IVec3::new(0, 1, 0), planks));
            }
            blocks
        };
        let mut chunks =
            ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(31, 335, 31));
        let mut physics = VehiclePhysics::default();
        let with = launch(&mut chunks, capsule(true), Vec3::new(-8.0, 300.0, 0.0));
        let without = launch(&mut chunks, capsule(false), Vec3::new(8.0, 300.0, 0.0));
        let mut opened = false;
        for tick in 0..180 {
            step(&mut physics, &mut chunks, tick);
            opened |= chunks.vehicles().get(with).unwrap().chute_open;
        }
        let speed = |chunks: &ChunkMap, id| chunks.vehicles().get(id).unwrap().velocity.length();
        assert!(opened, "it opened");
        assert!(
            speed(&chunks, with) < speed(&chunks, without),
            "it falls slower: {} against {}",
            speed(&chunks, with),
            speed(&chunks, without)
        );

        // in the Void, nothing to open in
        let (mut chunks, vault) = launch_pad();
        let mut physics = VehiclePhysics::default();
        let y = vault.void_bottom as f32 + 50.0;
        let drifting = launch(&mut chunks, capsule(true), Vec3::new(0.0, y, 0.0));
        let falling = Vec3::new(0.0, -20.0, 0.0);
        chunks.vehicles_mut().get_mut(drifting).unwrap().velocity = falling;
        for tick in 0..60 {
            step(&mut physics, &mut chunks, tick);
            assert!(!chunks.vehicles().get(drifting).unwrap().chute_open, "shut");
        }
        assert!(
            speed(&chunks, drifting) >= falling.length() * 0.99,
            "unbraked: {}",
            speed(&chunks, drifting)
        );
    }
}
