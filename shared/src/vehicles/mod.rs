//! Player-built vehicles (`docs/rfcs/vehicles.md`): grids of ordinary blocks that leave the
//! world's grid, moved by the server's physics (`server::vehicles`).
//!
//! A vehicle's blocks are a `ChunkMap` of their own, in grid coordinates: the cell `(0, 0, 0)`
//! is the vehicle's first block, and the cell `c` fills the box `c..c + 1` of the grid's frame.
//! The pose maps the grid's frame into the world: `world = translation + rotation * local`.
//! Being a `ChunkMap`, a grid is walked on, collided with, aimed at and meshed by the code that
//! does it for the world.

pub mod aboard;
pub mod blueprint;
pub mod building;
pub mod ergol;
pub mod flight;
pub mod fuel;
pub mod mass;
pub mod parts;

use std::collections::BTreeMap;

use bevy::math::{IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::world::solar::Crossing;
use crate::world::{global_block_to_chunk_pos, BlockData, BlockHitbox, Chunk, ChunkMap};
use crate::CHUNK_SIZE;

pub use mass::MassReport;

/// How near the ground a block of a hull rests on it (`Vehicle::hull_on_ground`): less than
/// the height its wheels hold it at.
const HULL_CLEARANCE: f32 = 0.1;

/// A grid's cells stay within `-GRID_HALF..GRID_HALF` on each axis.
pub const GRID_HALF: i32 = 64;
/// The most blocks a vehicle holds.
pub const MAX_VEHICLE_BLOCKS: usize = 4096;
/// The most vehicles a world holds.
pub const MAX_VEHICLES: usize = 256;

/// The fastest a vehicle goes, in blocks per second (`docs/rfcs/space-living.md`, 5.1): the
/// physics clamps its velocity, so that the terrain loads in time and f32 holds.
pub const MAX_VEHICLE_SPEED: f32 = 60.0;

/// The gravity of the world at full weight, in blocks per second squared: the players' (down,
/// `players::constants::GRAVITY`). What a vehicle weighs where it is comes from `gravity_at`;
/// this is the unit of its impacts, which do not soften with the weight.
pub fn standard_gravity() -> f32 {
    crate::players::constants::GRAVITY.abs()
}

/// The gravity at the world point `at` of `world`, in blocks per second squared
/// (`docs/rfcs/space-living.md`, 5.1): the pull of a body whose field holds it, toward its
/// rounded cube in a free direction (`Bodies::free_pull`), else the world's own, down, as light
/// as the vault makes it at that height (`ChunkMap::world_pull`). Crystals and zones do not pull
/// vehicles. The physics of the vehicles has none of its own (`docs/rfcs/vehicles.md`, D4).
pub fn gravity_at(world: &ChunkMap, at: Vec3) -> Vec3 {
    let g = standard_gravity();
    if let Some(pull) = world.bodies().free_pull(at) {
        return pull * g;
    }
    Vec3::NEG_Y * (g * world.world_pull(at.y).weight)
}

/// The fastest a vehicle goes at `at` in `world`: `MAX_VEHICLE_SPEED`, and more in the open
/// space of a solar system (`Solar::speed_limit`).
pub fn speed_limit(world: &ChunkMap, at: Vec3) -> f32 {
    world.solar().map_or(MAX_VEHICLE_SPEED, |solar| {
        solar.speed_limit(at, MAX_VEHICLE_SPEED)
    })
}

/// A vehicle's number, given by the server and saved with it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VehicleId(pub u64);

/// Where a vehicle's grid is: the world position of its frame's origin (the corner of the cell
/// `(0, 0, 0)`), and its rotation.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct VehiclePose {
    pub translation: Vec3,
    pub rotation: Quat,
}

impl Default for VehiclePose {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

impl VehiclePose {
    pub fn at(translation: Vec3) -> Self {
        Self {
            translation,
            rotation: Quat::IDENTITY,
        }
    }

    /// The world position of the grid point `local`.
    pub fn to_world(&self, local: Vec3) -> Vec3 {
        self.translation + self.rotation * local
    }

    /// The grid point at the world position `world`.
    pub fn to_local(&self, world: Vec3) -> Vec3 {
        self.rotation.inverse() * (world - self.translation)
    }

    /// A direction of the grid's frame, in the world.
    pub fn dir_to_world(&self, local: Vec3) -> Vec3 {
        self.rotation * local
    }

    /// A direction of the world, in the grid's frame.
    pub fn dir_to_local(&self, world: Vec3) -> Vec3 {
        self.rotation.inverse() * world
    }

    /// The pose on the other side of `crossing`.
    pub fn crossed(&self, crossing: &Crossing) -> Self {
        Self {
            translation: crossing.point(self.translation),
            rotation: (crossing.turn * self.rotation).normalize(),
        }
    }

    /// How far the grid's up leans from the world's up, in radians.
    pub fn tilt(&self) -> f32 {
        (self.rotation * Vec3::Y).y.clamp(-1.0, 1.0).acos()
    }
}

/// What the driver asks of a vehicle, each from -1 to 1 (`docs/rfcs/vehicles.md`, Parts and
/// channels): `forward` (forward and back keys), `turn` (right is positive) and `rise` (jump
/// up, sprint down); in space, `strafe` too (left and right keys) and what `flight` says.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub forward: f32,
    pub turn: f32,
    pub rise: f32,
    /// Aside, right is positive: in space only, where the mouse turns the ship.
    pub strafe: f32,
    /// What the pilot of a ship in space asks beside; none in the air. Not sent back.
    pub flight: Option<flight::Flight>,
}

impl Controls {
    pub const IDLE: Self = Self {
        forward: 0.0,
        turn: 0.0,
        rise: 0.0,
        strafe: 0.0,
        flight: None,
    };

    /// The controls as sent: each channel in 1/127.
    pub fn to_wire(self) -> [i8; 4] {
        [self.forward, self.turn, self.rise, self.strafe]
            .map(|c| (c.clamp(-1.0, 1.0) * 127.0).round() as i8)
    }

    pub fn from_wire(wire: [i8; 4]) -> Self {
        let [forward, turn, rise, strafe] = wire.map(|c| f32::from(c) / 127.0);
        Self {
            forward,
            turn,
            rise,
            strafe,
            flight: None,
        }
    }

    /// Whether no throttle is open.
    pub fn is_idle(&self) -> bool {
        [self.forward, self.turn, self.rise, self.strafe] == [0.0; 4]
    }

    /// Whether the vehicle may sleep: no throttle is open, and no pilot holds its attitude.
    pub fn is_at_rest(&self) -> bool {
        self.is_idle() && self.flight.is_none()
    }
}

/// Why a block cannot go into a grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridRefusal {
    /// The cell is outside `-GRID_HALF..GRID_HALF`.
    OutOfGrid,
    /// The grid holds `MAX_VEHICLE_BLOCKS` already.
    Full,
}

/// A vehicle: its blocks, where it is and how it moves.
#[derive(Clone, Debug)]
pub struct Vehicle {
    /// The blocks, in grid coordinates. Empty chunks are kept loaded around the blocks
    /// (`MARGIN_CHUNKS`), so that a player aboard is never held by unloaded terrain.
    pub grid: ChunkMap,
    pub pose: VehiclePose,
    /// The velocity of the centre of mass, in blocks per second, world frame.
    pub velocity: Vec3,
    /// The angular velocity, in radians per second, world frame.
    pub spin: Vec3,
    /// An anchored vehicle does not move (`docs/rfcs/vehicles.md`, D7).
    pub anchored: bool,
    pub controls: Controls,
    /// The velocity its dampeners keep it at (`flight::reference_velocity`). Only the server
    /// knows it.
    pub reference: Vec3,
    /// How hard its jets push each way now, from 0 to 1 (`flight::Way`).
    pub throttles: [f32; 6],
    /// The fuel in its tank, in ticks of a furnace's burning (`fuel`), `fuel::MAX_FUEL` at most.
    pub fuel: f32,
    /// Whether its driver plays in Creative: it burns no fuel (`fuel`) nor ergol (`ergol`). Set
    /// by the server from the helm, and sent; not saved.
    pub free_fuel: bool,
    /// Whether its landing gear anchored it (`anchored` then too): any throttle lifts it
    /// (`docs/rfcs/space-living.md`, 5.2).
    pub gear_held: bool,
    /// Whether its parachutes are open.
    pub chute_open: bool,
    /// How full its batteries are, together, in hundredths: none without a battery. Set by the
    /// server's power networks aboard at each world tick (`world::power::step_vehicle`), and
    /// sent; not saved (its batteries' cells are).
    pub charge: Option<u8>,
    /// Whether its electric motors and ion thrusters got at least half of what they asked at the
    /// last world tick (`docs/rfcs/electricity-aboard.md`, A8): false while it has none. Set by
    /// the server, and sent; not saved.
    pub powered: bool,
    /// What its drive asked of its electric motors together since the last world tick, in
    /// motors at full power: the most its physics asked over its steps (`ask_drive`,
    /// `docs/rfcs/electricity-aboard.md`, A9 and Ticks, 1). Taken by the server's networks
    /// aboard at each world tick, which serve it with the motors that can; not saved, not sent.
    pub drive_asked: f32,
    /// What each of its ion thrusters asked of its networks since the last world tick, by grid
    /// cell, as a share of its rated power (0 to 1): the most its physics asked over its steps
    /// (`ask_power`, Ticks, 1), sorted by cell (`power_share`). Taken as `drive_asked` is; not
    /// saved, not sent.
    pub power_asked: Vec<(IVec3, f32)>,
    /// What each of them got at the last world tick, by grid cell, as a share of its rated power
    /// (Ticks, 3): what its physics drives and pushes with until the next. Sorted by cell
    /// (`power_share`); not saved, not sent.
    pub power_fed: Vec<(IVec3, f32)>,
    /// The square of the land its Earth is wrapped from (`Player::sky_anchor`). Only the server
    /// knows it; saved.
    pub sky_anchor: bevy::math::IVec2,
    /// The last crossing it made from a frame of the solar system to another: the inputs its
    /// clients sent before they saw it are brought across (`aboard::cross_input`). Only the
    /// server knows it.
    pub crossed: Option<Crossing>,
    /// The ergol in its tanks (`ergol`), which weighs: `set_ergol`.
    ergol: f32,
    mass: MassReport,
    /// Counts the changes of the mass, of the blocks or of the ergol.
    mass_revision: u64,
    count: usize,
    bounds: Option<(IVec3, IVec3)>,
    /// Counts the changes of the blocks, for what is derived from them (the physics' body).
    revision: u64,
    /// The cells changed since the last `take_changed_cells`: to send (the server) or to mesh
    /// again (the client).
    changed: std::collections::BTreeSet<[i32; 3]>,
}

/// The empty chunks kept loaded around a grid's blocks.
const MARGIN_CHUNKS: i32 = 1;

impl Vehicle {
    /// A vehicle without blocks at `pose`.
    pub fn new(pose: VehiclePose) -> Self {
        Self {
            grid: ChunkMap::default(),
            pose,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            anchored: false,
            controls: Controls::IDLE,
            reference: Vec3::ZERO,
            throttles: [0.0; 6],
            fuel: 0.0,
            free_fuel: false,
            gear_held: false,
            chute_open: false,
            charge: None,
            powered: false,
            drive_asked: 0.0,
            power_asked: Vec::new(),
            power_fed: Vec::new(),
            sky_anchor: Default::default(),
            crossed: None,
            ergol: 0.0,
            mass: MassReport::default(),
            mass_revision: 0,
            count: 0,
            bounds: None,
            revision: 0,
            changed: Default::default(),
        }
    }

    /// A vehicle of these chunks of grid cells (as `chunks` gives them), at `pose`. Blocks
    /// outside the grid's limits are dropped.
    pub fn from_chunks(
        chunks: impl IntoIterator<Item = (IVec3, Chunk)>,
        pose: VehiclePose,
    ) -> Self {
        let mut vehicle = Self::new(pose);
        for (chunk_pos, chunk) in chunks {
            vehicle.grid.insert_chunk(chunk_pos, chunk);
        }
        let outside: Vec<IVec3> = vehicle
            .blocks()
            .map(|(cell, _)| cell)
            .filter(|cell| !in_grid(*cell))
            .collect();
        for cell in outside {
            vehicle.grid.remove_block(cell);
        }
        vehicle.grid.take_changed_blocks();
        vehicle.grid.take_unsent_blocks();
        vehicle.rebuild();
        vehicle
    }

    /// A vehicle of these blocks, by cell, at `pose`.
    pub fn from_blocks(
        blocks: impl IntoIterator<Item = (IVec3, BlockData)>,
        pose: VehiclePose,
    ) -> Self {
        let mut vehicle = Self::new(pose);
        for (cell, block) in blocks {
            if in_grid(cell) {
                load_chunk(&mut vehicle.grid, global_block_to_chunk_pos(&cell));
                vehicle.grid.set_block(cell, block);
            }
        }
        vehicle.grid.take_changed_blocks();
        vehicle.grid.take_unsent_blocks();
        vehicle.rebuild();
        vehicle
    }

    /// The block at `cell`, none for air.
    pub fn block(&self, cell: IVec3) -> Option<&BlockData> {
        self.grid.get_block(cell)
    }

    /// Puts `block` at `cell`, or air for `None`. Returns whether the grid changed.
    pub fn set_block(
        &mut self,
        cell: IVec3,
        block: Option<BlockData>,
    ) -> Result<bool, GridRefusal> {
        if !in_grid(cell) {
            return Err(GridRefusal::OutOfGrid);
        }
        let before = self.grid.get_block(cell).copied();
        if before == block {
            return Ok(false);
        }
        if before.is_none() && self.count >= MAX_VEHICLE_BLOCKS {
            return Err(GridRefusal::Full);
        }
        load_chunk(&mut self.grid, global_block_to_chunk_pos(&cell));
        match block {
            Some(block) => self.grid.set_block(cell, block),
            None => {
                self.grid.remove_block(cell);
            }
        }
        self.grid.take_changed_blocks();
        self.grid.take_unsent_blocks();
        self.changed.insert(cell.to_array());
        self.rebuild();
        Ok(true)
    }

    /// Tells `cell` again to those who copy the grid (`take_changed_cells`), as if it changed.
    pub fn touch(&mut self, cell: IVec3) {
        if in_grid(cell) {
            self.changed.insert(cell.to_array());
        }
    }

    /// Takes in the edits made straight on `grid` by the world's code of the blocks
    /// (`building`): a block put out of the grid's limits is taken out again, and the vehicle
    /// is counted and weighed again.
    pub fn take_in_edits(&mut self) {
        let mut edited = self.grid.take_changed_blocks();
        edited.extend(self.grid.take_unsent_blocks());
        if edited.is_empty() {
            return;
        }
        for cell in edited {
            if !in_grid(cell) {
                self.grid.remove_block(cell);
            }
            self.changed.insert(cell.to_array());
        }
        self.grid.take_changed_blocks();
        self.grid.take_unsent_blocks();
        self.rebuild();
    }

    /// Takes the parts of the grid that no face joins to its largest part out of it, each a
    /// vehicle of its own at the same pose, moving as the grid moved there, the electrical
    /// devices with their cells (a battery its charge): what a break cut off. None when the
    /// grid holds together.
    pub fn split_off(&mut self) -> Vec<Vehicle> {
        let blocks: BTreeMap<[i32; 3], BlockData> = self
            .blocks()
            .map(|(cell, block)| (cell.to_array(), block))
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut parts: Vec<Vec<IVec3>> = Vec::new();
        for &start in blocks.keys() {
            if !seen.insert(start) {
                continue;
            }
            let mut part = vec![IVec3::from_array(start)];
            let mut next = 0;
            while next < part.len() {
                let cell = part[next];
                next += 1;
                for side in FACES {
                    let neighbour = (cell + side).to_array();
                    if blocks.contains_key(&neighbour) && seen.insert(neighbour) {
                        part.push(IVec3::from_array(neighbour));
                    }
                }
            }
            parts.push(part);
        }
        if parts.len() < 2 {
            return Vec::new();
        }
        // The largest part stays, the first of the equal ones
        let kept = (0..parts.len())
            .max_by_key(|&i| (parts[i].len(), std::cmp::Reverse(i)))
            .expect("two parts");
        let mut cut = Vec::new();
        for (i, part) in parts.into_iter().enumerate() {
            if i == kept {
                continue;
            }
            let mut off = Vehicle::from_blocks(
                part.iter().map(|cell| (*cell, blocks[&cell.to_array()])),
                self.pose,
            );
            off.velocity = self.velocity_at(off.centre_of_mass());
            off.spin = self.spin;
            for &cell in &part {
                if let Some(state) = self.grid.power_cell(cell) {
                    off.grid.insert_power_cell(cell, *state);
                }
            }
            off.sky_anchor = self.sky_anchor;
            off.crossed = self.crossed;
            for cell in part {
                self.grid.remove_block(cell);
                self.changed.insert(cell.to_array());
            }
            cut.push(off);
        }
        self.grid.take_changed_blocks();
        self.grid.take_unsent_blocks();
        self.rebuild();
        cut
    }

    /// The cells changed by `set_block` since the previous call, in order.
    pub fn take_changed_cells(&mut self) -> Vec<IVec3> {
        std::mem::take(&mut self.changed)
            .into_iter()
            .map(IVec3::from_array)
            .collect()
    }

    /// Every block, by cell, in the order of the chunks then of their cells.
    pub fn blocks(&self) -> impl Iterator<Item = (IVec3, BlockData)> + '_ {
        let mut chunks: Vec<IVec3> = self.grid.chunk_positions().collect();
        chunks.sort_by_key(|c| c.to_array());
        chunks.into_iter().flat_map(move |chunk_pos| {
            let chunk = self.grid.chunk(chunk_pos).expect("listed chunk");
            chunk
                .iter()
                .map(move |(local, block)| (chunk_pos * CHUNK_SIZE + local, *block))
        })
    }

    /// The chunks that hold blocks, to send or save.
    pub fn chunks(&self) -> std::collections::HashMap<IVec3, Chunk> {
        self.grid
            .chunk_positions()
            .filter_map(|chunk_pos| {
                let chunk = self.grid.chunk(chunk_pos)?;
                chunk
                    .iter()
                    .next()
                    .is_some()
                    .then(|| (chunk_pos, chunk.clone()))
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The smallest and the largest cell holding a block, none for an empty grid.
    pub fn bounds(&self) -> Option<(IVec3, IVec3)> {
        self.bounds
    }

    /// A number that changes with every change of the blocks.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The mass, centre of mass and inertia of the blocks and of the ergol in its tanks
    /// (`mass::mass_report`).
    pub fn mass(&self) -> &MassReport {
        &self.mass
    }

    /// A number that changes with every change of the mass: of the blocks, or of the ergol.
    pub fn mass_revision(&self) -> u64 {
        self.mass_revision
    }

    /// The ergol in its tanks (`ergol`).
    pub fn ergol(&self) -> f32 {
        self.ergol
    }

    /// Puts `ergol` in its tanks, as much as they hold (`ergol::capacity`), and weighs it again.
    pub fn set_ergol(&mut self, ergol: f32) {
        let ergol = ergol.clamp(0.0, ergol::capacity(self));
        if ergol != self.ergol {
            self.ergol = ergol;
            self.weigh();
        }
    }

    /// Whether its rocket nozzles have ergol to burn.
    pub fn has_ergol(&self) -> bool {
        self.free_fuel || self.ergol > 0.0
    }

    /// The world position of the centre of mass.
    pub fn centre_of_mass(&self) -> Vec3 {
        self.pose.to_world(self.mass.centre)
    }

    /// The velocity of the world point `at` carried by the vehicle.
    pub fn velocity_at(&self, at: Vec3) -> Vec3 {
        self.velocity_about(self.centre_of_mass(), at)
    }

    /// Whether its engines and thrusters have fuel to burn (`fuel`).
    pub fn has_fuel(&self) -> bool {
        self.free_fuel || self.fuel > 0.0
    }

    /// Records that its drive asks `motors` of its electric motors together, in motors at full
    /// power (`drive_asked`): the most asked since the last world tick is kept.
    pub fn ask_drive(&mut self, motors: f32) {
        self.drive_asked = self.drive_asked.max(motors);
    }

    /// Records that its ion thruster at `cell` asks `share` of its rated power (`power_asked`):
    /// the most asked since the last world tick is kept.
    pub fn ask_power(&mut self, cell: IVec3, share: f32) {
        let asked = &mut self.power_asked;
        match asked.binary_search_by_key(&cell.to_array(), |(at, _)| at.to_array()) {
            Ok(i) => asked[i].1 = asked[i].1.max(share),
            Err(i) => asked.insert(i, (cell, share)),
        }
    }

    /// Goes over to the other frame of `crossing`, its motion with it. An anchored one stays at
    /// rest there.
    pub fn cross(&mut self, crossing: &Crossing) {
        self.pose = self.pose.crossed(crossing);
        if !self.anchored {
            self.velocity = crossing.velocity(self.velocity);
            self.spin = crossing.turn * self.spin;
        }
        // what its pilot asks of it is asked in the map too
        self.reference = crossing.velocity(self.reference);
        if let Some(flight) = &mut self.controls.flight {
            flight.attitude = crossing.turn * flight.attitude;
        }
        self.crossed = Some(*crossing);
    }

    /// Whether its hull rests on the ground of `world`: a corner of a block of its collider (a
    /// wheel or a propeller is none, `PartKind::is_out_of_collider`) within `HULL_CLEARANCE` of a
    /// block under it. Its wheels do not carry a vehicle so: its hull drags.
    pub fn hull_on_ground(&self, world: &ChunkMap) -> bool {
        let down = gravity_at(world, self.centre_of_mass()).normalize_or(Vec3::NEG_Y);
        self.blocks()
            .filter(|(_, block)| {
                !parts::PartKind::of(block.id).is_some_and(parts::PartKind::is_out_of_collider)
            })
            .any(|(cell, _)| {
                (0..8).any(|corner| {
                    // a little inside the block: not the wall it stands against
                    let inset = |bit: i32| if corner & bit == 0 { 0.05 } else { 0.95 };
                    let at = self
                        .pose
                        .to_world(cell.as_vec3() + Vec3::new(inset(1), inset(2), inset(4)));
                    world
                        .get_block((at + down * HULL_CLEARANCE).floor().as_ivec3())
                        .is_some_and(|block| block.get_hitbox() != BlockHitbox::None)
                })
            })
    }

    /// The velocity of the world point `at`, `centre` being the world centre of mass.
    fn velocity_about(&self, centre: Vec3, at: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(at - centre)
    }

    /// The world box around the blocks, whatever the rotation (the box of the turned box), none
    /// for an empty grid.
    pub fn world_box(&self) -> Option<(Vec3, Vec3)> {
        let (min, max) = self.bounds?;
        let (min, max) = (min.as_vec3(), (max + IVec3::ONE).as_vec3());
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for i in 0..8 {
            let corner = Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            );
            let world = self.pose.to_world(corner);
            lo = lo.min(world);
            hi = hi.max(world);
        }
        Some((lo, hi))
    }

    /// Counts the blocks, finds the bounds, keeps the margin chunks loaded and weighs the grid
    /// again: after every change of the blocks.
    fn rebuild(&mut self) {
        let mut count = 0;
        let mut bounds: Option<(IVec3, IVec3)> = None;
        for (cell, _) in self.blocks() {
            count += 1;
            bounds = Some(match bounds {
                None => (cell, cell),
                Some((lo, hi)) => (lo.min(cell), hi.max(cell)),
            });
        }
        self.count = count;
        self.bounds = bounds;
        if let Some((lo, hi)) = bounds {
            let (lo, hi) = (
                global_block_to_chunk_pos(&lo) - IVec3::splat(MARGIN_CHUNKS),
                global_block_to_chunk_pos(&hi) + IVec3::splat(MARGIN_CHUNKS),
            );
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        load_chunk(&mut self.grid, IVec3::new(x, y, z));
                    }
                }
            }
        }
        // a tank taken off takes its ergol with it
        self.ergol = self.ergol.min(ergol::capacity(self));
        self.weigh();
        self.revision += 1;
    }

    /// Weighs the blocks and the ergol again.
    fn weigh(&mut self) {
        self.mass = mass::mass_report(self.blocks(), self.ergol);
        self.mass_revision += 1;
    }
}

/// The six neighbours of a cell across its faces.
const FACES: [IVec3; 6] = [
    IVec3::X,
    IVec3::NEG_X,
    IVec3::Y,
    IVec3::NEG_Y,
    IVec3::Z,
    IVec3::NEG_Z,
];

/// The share of its rated power that `shares`, sorted by cell (`sort_shares`), gives the motor
/// or ion thruster at `cell` (`Vehicle::power_asked`, `Vehicle::power_fed`): 0 when it is not
/// there.
pub fn power_share(shares: &[(IVec3, f32)], cell: IVec3) -> f32 {
    shares
        .binary_search_by_key(&cell.to_array(), |(at, _)| at.to_array())
        .map_or(0.0, |i| shares[i].1)
}

/// Sorts `shares` by cell, for `power_share`.
pub fn sort_shares(shares: &mut [(IVec3, f32)]) {
    shares.sort_by_key(|(at, _)| at.to_array());
}

/// Whether `cell` is within the grid's limits.
pub fn in_grid(cell: IVec3) -> bool {
    cell.cmpge(IVec3::splat(-GRID_HALF)).all() && cell.cmplt(IVec3::splat(GRID_HALF)).all()
}

fn load_chunk(grid: &mut ChunkMap, chunk_pos: IVec3) {
    if !grid.is_chunk_loaded(chunk_pos) {
        grid.insert_chunk(chunk_pos, Chunk::new());
    }
}

/// The vehicles of a world, by id: in `ChunkMap::vehicles` on the server and on the client.
#[derive(Clone, Debug, Default)]
pub struct Vehicles {
    vehicles: BTreeMap<VehicleId, Vehicle>,
}

impl Vehicles {
    pub fn get(&self, id: VehicleId) -> Option<&Vehicle> {
        self.vehicles.get(&id)
    }

    pub fn get_mut(&mut self, id: VehicleId) -> Option<&mut Vehicle> {
        self.vehicles.get_mut(&id)
    }

    pub fn insert(&mut self, id: VehicleId, vehicle: Vehicle) {
        self.vehicles.insert(id, vehicle);
    }

    pub fn remove(&mut self, id: VehicleId) -> Option<Vehicle> {
        self.vehicles.remove(&id)
    }

    pub fn contains(&self, id: VehicleId) -> bool {
        self.vehicles.contains_key(&id)
    }

    /// Every vehicle, by id.
    pub fn iter(&self) -> impl Iterator<Item = (VehicleId, &Vehicle)> {
        self.vehicles.iter().map(|(id, v)| (*id, v))
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (VehicleId, &mut Vehicle)> {
        self.vehicles.iter_mut().map(|(id, v)| (*id, v))
    }

    pub fn ids(&self) -> impl Iterator<Item = VehicleId> + '_ {
        self.vehicles.keys().copied()
    }

    pub fn len(&self) -> usize {
        self.vehicles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vehicles.is_empty()
    }

    /// The vehicles whose world box, inflated by `margin`, holds the world point `at`.
    pub fn near(&self, at: Vec3, margin: f32) -> impl Iterator<Item = (VehicleId, &Vehicle)> {
        self.iter().filter(move |(_, vehicle)| {
            vehicle.world_box().is_some_and(|(lo, hi)| {
                at.cmpge(lo - Vec3::splat(margin)).all() && at.cmple(hi + Vec3::splat(margin)).all()
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockDirection, BlockId};

    fn planks() -> BlockData {
        BlockData::new(BlockId::OakPlanks, BlockDirection::Front)
    }

    /// The bug caught: an ion thruster's ask lost, or another's found for it, among many asked
    /// in any order over the steps of a world tick.
    #[test]
    fn each_ion_thruster_keeps_the_most_it_asked_among_many() {
        let mut vehicle = Vehicle::new(VehiclePose::default());
        let cells: Vec<IVec3> = (-3..3)
            .flat_map(|x| (-3..3).map(move |z: i32| IVec3::new(x, z.abs(), z)))
            .collect();
        let share = |cell: IVec3| (cell.x + 4) as f32 / 10.0;
        for step in 0..3 {
            for &cell in cells.iter().rev() {
                vehicle.ask_power(cell, share(cell) * step as f32 / 2.0);
            }
        }
        for &cell in &cells {
            assert_eq!(
                power_share(&vehicle.power_asked, cell),
                share(cell),
                "{cell}"
            );
        }
        assert_eq!(power_share(&vehicle.power_asked, IVec3::splat(9)), 0.0);
    }

    #[test]
    fn a_block_outside_the_grid_is_refused() {
        let mut vehicle = Vehicle::new(VehiclePose::default());
        assert_eq!(
            vehicle.set_block(IVec3::new(GRID_HALF, 0, 0), Some(planks())),
            Err(GridRefusal::OutOfGrid)
        );
        assert_eq!(
            vehicle.set_block(IVec3::new(GRID_HALF - 1, 0, 0), Some(planks())),
            Ok(true)
        );
    }

    #[test]
    fn the_bounds_follow_the_blocks_placed_and_broken() {
        let mut vehicle = Vehicle::new(VehiclePose::default());
        vehicle.set_block(IVec3::ZERO, Some(planks())).unwrap();
        vehicle
            .set_block(IVec3::new(-20, 3, 5), Some(planks()))
            .unwrap();
        assert_eq!(
            vehicle.bounds(),
            Some((IVec3::new(-20, 0, 0), IVec3::new(0, 3, 5)))
        );
        vehicle.set_block(IVec3::new(-20, 3, 5), None).unwrap();
        assert_eq!(vehicle.bounds(), Some((IVec3::ZERO, IVec3::ZERO)));
        assert_eq!(vehicle.len(), 1);
    }

    #[test]
    fn the_chunks_around_the_blocks_are_loaded_for_a_player_aboard() {
        let vehicle = Vehicle::from_blocks([(IVec3::ZERO, planks())], VehiclePose::default());
        for offset in [
            IVec3::new(0, 17, 0),
            IVec3::new(-1, -1, -1),
            IVec3::new(20, 0, -16),
        ] {
            assert!(vehicle
                .grid
                .is_chunk_loaded(global_block_to_chunk_pos(&offset)));
        }
    }

    #[test]
    fn a_pose_turns_grid_points_into_the_world_and_back() {
        let pose = VehiclePose {
            translation: Vec3::new(10.0, 64.0, -3.0),
            rotation: Quat::from_euler(bevy::math::EulerRot::YXZ, 0.7, 0.2, -0.4),
        };
        let local = Vec3::new(1.5, -2.0, 7.25);
        assert!(pose.to_local(pose.to_world(local)).abs_diff_eq(local, 1e-4));
    }

    #[test]
    fn a_grid_cut_in_two_by_a_break_splits_and_the_larger_part_stays() {
        let row = (0..5).map(|x| (IVec3::new(x, 0, 0), planks()));
        let mut vehicle = Vehicle::from_blocks(row, VehiclePose::at(Vec3::new(0.0, 10.0, 0.0)));
        vehicle.velocity = Vec3::new(3.0, 0.0, 0.0);
        assert!(vehicle.split_off().is_empty(), "whole");
        vehicle.set_block(IVec3::new(1, 0, 0), None).unwrap();
        let cut = vehicle.split_off();
        assert_eq!(cut.len(), 1);
        assert_eq!(cut[0].len(), 1);
        assert_eq!(cut[0].block(IVec3::ZERO), Some(&planks()));
        assert!(
            cut[0].velocity.abs_diff_eq(vehicle.velocity, 1e-4),
            "moves as it did"
        );
        assert_eq!(vehicle.len(), 3);
        assert!(vehicle.block(IVec3::ZERO).is_none());
    }

    /// The bug caught: a battery cut off a ship by a break lost its charge, as the battery
    /// that stayed must not.
    #[test]
    fn a_split_carries_the_charge_of_a_battery_to_the_piece_that_keeps_it() {
        use crate::world::power::PowerCell;
        let battery = BlockData::new(BlockId::Battery, BlockDirection::Front);
        // a battery at each end of a row, the one at the short end cut off
        let row = (0..5).map(|x| (IVec3::new(x, 0, 0), planks()));
        let ends = [
            (IVec3::new(-1, 0, 0), battery),
            (IVec3::new(5, 0, 0), battery),
        ];
        let mut vehicle = Vehicle::from_blocks(row.chain(ends), VehiclePose::default());
        let charged = |energy| PowerCell {
            energy,
            ..PowerCell::default()
        };
        vehicle
            .grid
            .insert_power_cell(IVec3::new(-1, 0, 0), charged(7));
        vehicle
            .grid
            .insert_power_cell(IVec3::new(5, 0, 0), charged(9));
        vehicle.set_block(IVec3::ZERO, None).unwrap();
        let cut = vehicle.split_off();
        assert_eq!(cut.len(), 1);
        assert_eq!(
            cut[0].grid.power_cell(IVec3::new(-1, 0, 0)),
            Some(&charged(7))
        );
        assert_eq!(
            vehicle.grid.power_cell(IVec3::new(5, 0, 0)),
            Some(&charged(9))
        );
        assert_eq!(vehicle.grid.power_cell(IVec3::new(-1, 0, 0)), None);
    }

    /// The bugs caught: a vehicle that weighs differently on the ground once the map has a
    /// vault, one that keeps its weight in the Void, or one a body does not pull.
    #[test]
    fn a_vehicle_weighs_as_ever_low_down_nothing_in_the_void_and_falls_toward_a_body() {
        let plain = ChunkMap::default();
        let mut vaulted = ChunkMap::default();
        let vault = crate::world::Vault::new(400, 1500).unwrap();
        vaulted.set_vault(Some(vault));
        for y in [-40.0, 0.0, 64.0, vault.fade_bottom as f32] {
            let at = Vec3::new(3.0, y, -7.0);
            assert_eq!(gravity_at(&vaulted, at), gravity_at(&plain, at), "{y}");
            assert!(gravity_at(&plain, at).y < 0.0);
        }
        let high = Vec3::new(
            0.0,
            (vault.fade_bottom + vault.void_bottom) as f32 / 2.0,
            0.0,
        );
        assert!(gravity_at(&vaulted, high).length() < gravity_at(&plain, high).length());
        let void = Vec3::new(0.0, vault.void_bottom as f32 + 10.0, 0.0);
        assert_eq!(gravity_at(&vaulted, void), Vec3::ZERO);

        let body = crate::world::Body {
            centre: IVec3::new(0, 3000, 0),
            half: 40.0,
            strength: 0.4,
            round: false,
        };
        vaulted.set_bodies(crate::world::Bodies::new(vec![body]));
        // beside its east face, in the Void
        let beside = body.middle() + Vec3::X * (body.half + 4.0);
        let pull = gravity_at(&vaulted, beside);
        assert!(pull.normalize().abs_diff_eq(Vec3::NEG_X, 1e-4), "{pull}");
        assert!(
            pull.length() < standard_gravity(),
            "lighter than the ground"
        );
    }

    #[test]
    fn controls_survive_the_wire() {
        let controls = Controls {
            forward: 1.0,
            turn: -0.5,
            strafe: -1.0,
            ..Controls::IDLE
        };
        let back = Controls::from_wire(controls.to_wire());
        assert!((back.forward - 1.0).abs() < 0.01 && (back.turn + 0.5).abs() < 0.01);
        assert_eq!((back.rise, back.strafe), (0.0, -1.0));
    }
}
