//! The forces on a vehicle at each step (`docs/rfcs/vehicles.md`, Physics, Parts and
//! channels): its weight, the push of the liquids its blocks are in, the drag of the water and
//! of the air on its faces, and the forces of its parts read from the driver's controls.
//!
//! Everything here is in world coordinates but where said; masses count blocks of water and
//! forces are masses times blocks per second squared.

use std::collections::VecDeque;

use bevy::math::{IVec3, Mat2, Mat3, Vec2, Vec3};
use shared::vehicles::flight::{Axes, Flight, Way};
use shared::vehicles::parts::{parts_of, Part, PartKind};
use shared::vehicles::{
    gravity_at, power_share, speed_limit, standard_gravity, Controls, Vehicle, VehiclePose,
};
use shared::world::liquid::liquid_height;
use shared::world::ChunkMap;

/// The drag of the water on a submerged block, per block per block/s: against any motion, and
/// against the vertical one (which settles the bobbing).
const WATER_DRAG: f32 = 0.15;
const WATER_HEAVE_DRAG: f32 = 1.2;
/// The pressure on a face moving into the water, per (block/s)², and into the air.
const WATER_FACE_DRAG: f32 = 0.5;
const AIR_FACE_DRAG: f32 = 0.012;
/// The force of a plate (wing, flap) per (block/s)² of its speed times its speed across it, in
/// the air and in the water (a keel).
const PLATE_AIR: f32 = 0.45;
const PLATE_WATER: f32 = 6.0;
/// The most a flap turns from its plate, in radians.
const FLAP_ANGLE: f32 = 0.35;
/// How far up toward its front a level wing lifts as if tilted, in radians (a cambered wing):
/// a plane built flat flies once fast enough.
const WING_INCIDENCE: f32 = 0.14;

/// The power of an engine, in force times blocks per second.
const ENGINE_POWER: f32 = 1600.0;
/// What a propeller asks of the engines at full throttle, in engines.
const PROPELLER_DEMAND: f32 = 1.0;
/// The thrust of a propeller at full throttle, powered, in the air; in the water, `WATER_GAIN`
/// times more.
const PROPELLER_THRUST: f32 = 120.0;
const WATER_GAIN: f32 = 4.0;
/// The share of its push a propeller or a driven wheel gives backward: a vehicle backs off
/// slowly, as a ship's propeller run astern.
const REVERSE: f32 = 0.4;
/// The thrust of a thruster, which needs no engine.
const THRUSTER_THRUST: f32 = 900.0;
/// The thrust of an ion thruster at full throttle and fully fed, in any air and in the void
/// (`docs/rfcs/electricity-aboard.md`, A10).
const ION_THRUST: f32 = THRUSTER_THRUST / 3.0;
/// What a thruster burns at full throttle, in engines at full power (`Push::burn`).
const THRUSTER_BURN: f32 = 2.0;
/// The thrust of a rocket nozzle, twice a thruster's, in any air and in the void
/// (`docs/rfcs/space-living.md`, 5.2).
const NOZZLE_THRUST: f32 = 2.0 * THRUSTER_THRUST;
/// The ergol a nozzle burns at full throttle, a second (`Push::ergol`).
const NOZZLE_BURN: f32 = 60.0;
/// The thrust of a maneuvering thruster, a quarter of a nozzle's, and what it burns.
const MANEUVERING_THRUST: f32 = NOZZLE_THRUST / 4.0;
const MANEUVERING_BURN: f32 = NOZZLE_BURN / 4.0;
/// The drag of an open parachute, per (block/s)² of its speed, in air of density 1.
const CHUTE_DRAG: f32 = 40.0;

/// What a driven wheel asks of the engines at full throttle, in engines.
const WHEEL_DEMAND: f32 = 0.25;
/// The radius of a wheel and how far its suspension reaches below it at rest.
const WHEEL_RADIUS: f32 = 0.5;
const SUSPENSION_TRAVEL: f32 = 0.35;
/// How far a wheel's share of the vehicle sinks its suspension, at rest.
const SUSPENSION_SAG: f32 = 0.15;
/// The damping of the suspension, as a share of its critical damping.
const SUSPENSION_DAMPING: f32 = 0.6;
/// The grip of a tyre: the most force it takes, as a share of its load.
const GRIP: f32 = 1.1;
/// The rolling resistance of a tyre, as a share of its load.
const ROLLING: f32 = 0.015;
/// The most a front wheel steers, in radians, and the speed at which that halves.
const STEER_ANGLE: f32 = 0.55;
const STEER_HALF_SPEED: f32 = 14.0;
/// How much of the tyres' force is put at the height of the centre of mass rather than on the
/// ground: less roll in the turns.
const ANTI_ROLL: f32 = 0.6;

/// The lift of a balloon, in blocks of water it holds up, and how fast `rise` climbs.
const BALLOON_LIFT: f32 = 2.5;
const BALLOON_CLIMB: f32 = 5.0;
/// The torques of a gyroscope: to right the vehicle, to damp its spin and to yaw it.
const GYRO_RIGHTING: f32 = 500.0;
const GYRO_DAMPING: f32 = 180.0;
const GYRO_YAW: f32 = 260.0;

/// The strength of a gyroscope that holds the attitude a pilot gives in space.
const GYRO_ATTITUDE: f32 = 4000.0;
/// The fastest it turns a ship there, in radians a second, and the share of its strength it
/// counts on to stop the turn in time.
const MAX_TURN: f32 = std::f32::consts::FRAC_PI_2;
const BRAKING_SHARE: f32 = 0.6;
/// How fast it closes a small gap, per second, and takes the spin it wants, in seconds.
const ATTITUDE_GAIN: f32 = 5.0;
const SPIN_LAG: f32 = 0.05;
/// How long the dampeners take to stop a slow drift, in seconds, and the drift they leave.
const DAMPENING_TIME: f32 = 0.25;
const DRIFT_LEFT: f32 = 0.02;
/// The least share of its thrust a jet keeps when its group is balanced.
const LEAST_BALANCED: f32 = 0.2;

/// The most cells a grid's box may hold for its sealed air to be found.
const SEALED_AIR_MAX_CELLS: usize = 1 << 19;

/// A force put on a grid: the plate, the propeller, the wheel... it acts at a point.
#[derive(Clone, Copy, Debug)]
struct Plate {
    /// Its centre, in grid coordinates.
    centre: Vec3,
    /// Its normal, in grid axes.
    normal: Vec3,
    /// For a flap: the channel that turns it, and which way.
    hinge: Option<(Channel, f32)>,
}

/// A thruster, a nozzle or an ion thruster, and the way it pushes.
#[derive(Clone, Copy, Debug)]
struct Jet {
    part: Part,
    way: Way,
}

impl Jet {
    /// Its thrust at full throttle.
    fn strength(&self) -> f32 {
        match self.part.kind {
            PartKind::Thruster => THRUSTER_THRUST,
            PartKind::Nozzle => NOZZLE_THRUST,
            PartKind::IonThruster => ION_THRUST,
            _ => MANEUVERING_THRUST,
        }
    }

    /// The share of its thrust it can give: a thruster burns fuel and breathes the air, as thick
    /// as it is there; a rocket carries what it burns, and pushes the same in the void; an ion
    /// thruster is counted whole, as what it gets of the networks follows what it asks.
    fn breath(&self, running: Running, air: f32) -> f32 {
        match self.part.kind {
            PartKind::Thruster if running.fueled => air,
            PartKind::Thruster => 0.0,
            PartKind::IonThruster => 1.0,
            _ => f32::from(u8::from(running.ergol)),
        }
    }

    /// The thrust it can give now, on a vehicle moving as `state`.
    fn thrust(&self, running: Running, state: &BodyState, world: &ChunkMap) -> f32 {
        let air = world.air_at(state.pose.to_world(self.part.centre()));
        self.strength() * self.breath(running, air)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    Turn,
    Rise,
}

impl Channel {
    fn read(self, controls: &Controls) -> f32 {
        match self {
            Self::Turn => controls.turn,
            Self::Rise => controls.rise,
        }
    }
}

/// A throttle as it pushes: whole ahead, `REVERSE` of it backward.
fn astern(throttle: f32) -> f32 {
    if throttle < 0.0 {
        throttle * REVERSE
    } else {
        throttle
    }
}

/// What is derived from a grid's blocks for its forces, rebuilt when they change.
#[derive(Clone, Debug, Default)]
pub struct GridForces {
    /// The centre of each block, in grid coordinates.
    blocks: Vec<Vec3>,
    /// The centres of the empty cells the water cannot reach (`sealed_air`).
    air: Vec<Vec3>,
    /// The faces open to the outside, but those of plates: their centre and outward normal, in
    /// grid coordinates.
    faces: Vec<(Vec3, Vec3)>,
    plates: Vec<Plate>,
    parts: Vec<Part>,
    jets: Vec<Jet>,
    frame: Axes,
    /// The centre of mass, in grid coordinates.
    centre: Vec3,
    /// How many engines burn fuel.
    engines: f32,
    /// The cells of its electric motors.
    motors: Vec<IVec3>,
    /// Whether `rise` is the wheels' handbrake: on a vehicle where no part climbs with it (an
    /// elevator, a lifting propeller or thruster, a balloon), so that a plane pulled up on its
    /// run-up does not stand on its nose.
    rise_brakes: bool,
}

impl GridForces {
    pub fn of(vehicle: &Vehicle) -> Self {
        let blocks: Vec<(IVec3, shared::world::BlockData)> = vehicle.blocks().collect();
        let parts = parts_of(blocks.iter().copied());
        let centre = vehicle.mass().centre;
        let frame = Axes::of(&parts);
        let air = sealed_air(vehicle);
        let air_cells: std::collections::HashSet<IVec3> =
            air.iter().map(|centre| centre.floor().as_ivec3()).collect();
        let is_plate = |cell: IVec3| {
            vehicle
                .block(cell)
                .and_then(|block| PartKind::of(block.id))
                .is_some_and(|kind| matches!(kind, PartKind::Wing | PartKind::Flap))
        };
        let mut faces = Vec::new();
        for (cell, _) in &blocks {
            if is_plate(*cell) {
                continue;
            }
            for normal in SIX {
                let next = *cell + normal;
                if vehicle.block(next).is_none() && !air_cells.contains(&next) {
                    let normal = normal.as_vec3();
                    faces.push((cell.as_vec3() + Vec3::splat(0.5) + normal * 0.5, normal));
                }
            }
        }
        let plates: Vec<Plate> = parts
            .iter()
            .filter(|part| matches!(part.kind, PartKind::Wing | PartKind::Flap))
            .map(|part| plate(part, &frame, centre))
            .collect();
        let rise_brakes = !plates.iter().any(|plate| {
            plate
                .hinge
                .is_some_and(|(channel, _)| channel == Channel::Rise)
        }) && !parts.iter().any(|part| match part.kind {
            PartKind::Balloon => true,
            PartKind::Propeller
            | PartKind::Thruster
            | PartKind::Nozzle
            | PartKind::Maneuvering
            | PartKind::IonThruster => part.facing.y != 0,
            _ => false,
        });
        Self {
            blocks: blocks
                .iter()
                .map(|(cell, _)| cell.as_vec3() + Vec3::splat(0.5))
                .collect(),
            air,
            faces,
            plates,
            engines: parts
                .iter()
                .filter(|part| part.kind == PartKind::Engine)
                .count() as f32,
            motors: parts
                .iter()
                .filter(|part| part.kind == PartKind::Motor)
                .map(|part| part.cell)
                .collect(),
            jets: parts
                .iter()
                .filter_map(|part| {
                    let way = frame.way_of(part)?;
                    Some(Jet { part: *part, way })
                })
                .collect(),
            parts,
            frame,
            centre,
            rise_brakes,
        }
    }

    /// The vehicle's forward, right and up, in grid axes.
    pub fn frame(&self) -> Axes {
        self.frame
    }

    /// How many empty cells of the grid displace water.
    pub fn sealed_air(&self) -> usize {
        self.air.len()
    }

    /// Its parts, in grid coordinates.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }
}

const SIX: [IVec3; 6] = [
    IVec3::X,
    IVec3::NEG_X,
    IVec3::Y,
    IVec3::NEG_Y,
    IVec3::Z,
    IVec3::NEG_Z,
];

/// A wing or a flap as a plate, and for a flap the control that turns it, chosen by its place
/// (`docs/rfcs/vehicles.md`, Flap): a horizontal flap further to the side than ahead or
/// behind is an aileron (`turn`), else an elevator (`rise`); a vertical one is a rudder
/// (`turn`).
fn plate(part: &Part, frame: &Axes, centre: Vec3) -> Plate {
    let normal = part.plate_normal().as_vec3();
    let offset = part.centre() - centre;
    let (ahead, aside) = (offset.dot(frame.forward), offset.dot(frame.right));
    let hinge = (part.kind == PartKind::Flap).then(|| {
        if normal.dot(frame.up).abs() > 0.5 {
            if aside.abs() > ahead.abs() {
                // the right aileron pushes down to roll right
                (Channel::Turn, aside.signum())
            } else {
                // the tail pushes down to pitch up, a canard up
                (Channel::Rise, -ahead.signum())
            }
        } else {
            // a rudder behind pushes the tail left to yaw right
            (Channel::Turn, -ahead.signum())
        }
    });
    // a vertical plate's normal is taken across the vehicle, so that its turn has one sign
    let normal = if normal.dot(frame.up).abs() < 0.5 && normal.dot(frame.right).abs() > 0.5 {
        frame.right
    } else if normal.dot(frame.up) < -0.5 {
        frame.up
    } else {
        normal
    };
    Plate {
        centre: part.centre(),
        normal,
        hinge,
    }
}

/// The empty cells of the grid's box that the water cannot reach: it comes in from the sides
/// and from below, and rises, but never pours down into a hold (`docs/rfcs/vehicles.md`, the
/// bowl test). Their centres, in grid coordinates.
pub fn sealed_air(vehicle: &Vehicle) -> Vec<Vec3> {
    let Some((lo, hi)) = vehicle.bounds() else {
        return Vec::new();
    };
    // the box and a shell of a cell around it, through which the water comes
    let (lo, hi) = (lo - IVec3::ONE, hi + IVec3::ONE);
    let size = (hi - lo + IVec3::ONE).as_uvec3();
    let cells = (size.x * size.y * size.z) as usize;
    if cells > SEALED_AIR_MAX_CELLS {
        return Vec::new();
    }
    let index = |cell: IVec3| {
        let d = (cell - lo).as_uvec3();
        (d.x + size.x * (d.y + size.y * d.z)) as usize
    };
    let inside = |cell: IVec3| cell.cmpge(lo).all() && cell.cmple(hi).all();
    // 0: not reached, 1: a block, 2: reached by the water
    let mut state = vec![0u8; cells];
    for (cell, _) in vehicle.blocks() {
        state[index(cell)] = 1;
    }
    let mut queue = VecDeque::new();
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let on_shell =
                    x == lo.x || x == hi.x || y == lo.y || y == hi.y || z == lo.z || z == hi.z;
                let cell = IVec3::new(x, y, z);
                if on_shell && state[index(cell)] == 0 {
                    state[index(cell)] = 2;
                    queue.push_back(cell);
                }
            }
        }
    }
    while let Some(cell) = queue.pop_front() {
        for step in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y] {
            let next = cell + step;
            if inside(next) && state[index(next)] == 0 {
                state[index(next)] = 2;
                queue.push_back(next);
            }
        }
    }
    let mut air = Vec::new();
    for x in lo.x..=hi.x {
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let cell = IVec3::new(x, y, z);
                if state[index(cell)] == 0 {
                    air.push(cell.as_vec3() + Vec3::splat(0.5));
                }
            }
        }
    }
    air
}

/// How a vehicle's body is moving now.
#[derive(Clone, Copy, Debug)]
pub struct BodyState {
    pub pose: VehiclePose,
    /// The centre of mass, in the world.
    pub centre: Vec3,
    /// The velocity of the centre of mass.
    pub velocity: Vec3,
    pub spin: Vec3,
    pub mass: f32,
    /// About the centre of mass, in grid axes.
    pub inertia: Mat3,
}

impl BodyState {
    fn velocity_at(&self, at: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(at - self.centre)
    }
}

/// The sum of the forces on a body, and of their torques about its centre of mass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Push {
    pub force: Vec3,
    pub torque: Vec3,
    /// What the engines and thrusters burnt for it, in engines at full power: a furnace's rate
    /// each (`physics::burn_fuel`).
    pub burn: f32,
    /// What the rocket nozzles burnt for it, in ergol a second.
    pub ergol: f32,
    /// What it asked of the electric motors together, in motors at full power
    /// (`Vehicle::ask_drive`).
    pub drive: f32,
    /// What it asked of each ion thruster, by grid cell in the parts' order, as a share of its
    /// rated power (`Vehicle::ask_power`).
    pub asked: Vec<(IVec3, f32)>,
    /// How hard its jets pushed each way (`Vehicle::throttles`).
    pub throttles: [f32; 6],
}

/// What a vehicle runs on this step: fuel for its engines and thrusters, ergol for its nozzles,
/// power for its electric motors and ion thrusters, and whether its parachutes are open.
#[derive(Clone, Copy, Debug, Default)]
pub struct Running<'a> {
    pub fueled: bool,
    pub ergol: bool,
    pub chute_open: bool,
    /// What each electric motor and ion thruster got at the last world tick, by grid cell, as a
    /// share of its rated power (`Vehicle::power_fed`).
    pub fed: &'a [(IVec3, f32)],
    /// The velocity the dampeners keep (`Vehicle::reference`).
    pub reference: Vec3,
}

impl<'a> Running<'a> {
    pub fn of(vehicle: &'a Vehicle) -> Self {
        Self {
            fueled: vehicle.has_fuel(),
            ergol: vehicle.has_ergol(),
            chute_open: vehicle.chute_open,
            fed: &vehicle.power_fed,
            reference: vehicle.reference,
        }
    }

    /// What the motor or ion thruster at `cell` got, as a share of its rated power.
    fn fed(&self, cell: IVec3) -> f32 {
        power_share(self.fed, cell)
    }
}

impl Push {
    fn at(&mut self, force: Vec3, at: Vec3, centre: Vec3) {
        if force.is_finite() {
            self.force += force;
            self.torque += (at - centre).cross(force);
        }
    }
}

/// A ray cast against the world for the wheels: from a point, along a unit direction, up to a
/// length; the length to the hit and the normal there.
pub type CastRay<'a> = dyn Fn(Vec3, Vec3, f32) -> Option<(f32, Vec3)> + 'a;

/// How deep a block centred at `at` is in a liquid: the share of its height under the surface,
/// and the liquid's density (none without a liquid).
fn submerged(world: &ChunkMap, at: Vec3) -> (f32, f32) {
    let bottom = at.y - 0.5;
    let cell = IVec3::new(
        at.x.floor() as i32,
        bottom.floor() as i32,
        at.z.floor() as i32,
    );
    let Some(height) = liquid_height(world, cell) else {
        return (0.0, 0.0);
    };
    let mut surface = cell.y as f32 + height;
    if height >= 1.0 {
        if let Some(above) = liquid_height(world, cell + IVec3::Y) {
            surface = cell.y as f32 + 1.0 + above;
        }
    }
    let density = world
        .get_block(cell)
        .map_or(1.0, |block| block.id.density());
    ((surface - bottom).clamp(0.0, 1.0), density)
}

/// Every force on a vehicle for this step. Without fuel (`Running::fueled` false), its engines
/// give no power and its thrusters no thrust; without ergol, its nozzles none. Its electric
/// motors and ion thrusters give what they got at the last world tick (`Running::fed`), and the
/// push records what they are asked (`Push::asked`).
pub fn apply(
    grid: &GridForces,
    controls: &Controls,
    running: Running,
    state: &BodyState,
    world: &ChunkMap,
    cast: &CastRay,
) -> Push {
    let mut push = Push::default();
    let centre = state.centre;
    let gravity = gravity_at(world, centre);
    let g = gravity.length();
    let down = gravity.normalize_or(Vec3::NEG_Y);
    push.at(gravity * state.mass, centre, centre);

    let to_world = |local: Vec3| state.pose.to_world(local);
    let dir = |local: Vec3| state.pose.dir_to_world(local);

    // the liquids: each block and each cell of sealed air is pushed up by the liquid it
    // displaces, and the water holds back a block moving in it
    for (local, is_block) in grid
        .blocks
        .iter()
        .map(|b| (*b, true))
        .chain(grid.air.iter().map(|a| (*a, false)))
    {
        let at = to_world(local);
        let (share, density) = submerged(world, at);
        if share <= 0.0 {
            continue;
        }
        let mut force = -gravity * share * density;
        if is_block {
            let velocity = state.velocity_at(at);
            let vertical = down * velocity.dot(down);
            force -= (velocity * WATER_DRAG + vertical * WATER_HEAVE_DRAG) * share * density;
        }
        push.at(force, at, centre);
    }

    // the faces moving into the water or the air are held back
    let mut windage = Vec3::ZERO;
    for (local, normal) in &grid.faces {
        let at = to_world(*local);
        let normal = dir(*normal);
        let into = state.velocity_at(at).dot(normal);
        if into <= 0.0 {
            continue;
        }
        let (share, _) = submerged(world, at);
        let air = AIR_FACE_DRAG * world.air_at(at) * (1.0 - share);
        let k = air + WATER_FACE_DRAG * share;
        push.at(-normal * (k * into * into), at, centre);
        windage += (at - centre).cross(-normal * (air * into * into));
    }

    // the plates: lift and drag across them, a flap turned by its control
    for plate in &grid.plates {
        let mut normal = plate.normal;
        if let Some((channel, sign)) = plate.hinge {
            let angle = channel.read(controls).clamp(-1.0, 1.0) * sign * FLAP_ANGLE;
            // a flap turned by a positive angle leans its normal forward: going forward, the
            // flow pushes it against its normal
            normal = normal * angle.cos() + grid.frame.forward * angle.sin();
        } else if normal.dot(grid.frame.up) > 0.5 {
            // a level wing leans its normal back: going forward, it lifts
            normal = normal * WING_INCIDENCE.cos() - grid.frame.forward * WING_INCIDENCE.sin();
        }
        let at = to_world(plate.centre);
        let normal = dir(normal);
        let velocity = state.velocity_at(at);
        let (share, _) = submerged(world, at);
        let k = PLATE_AIR * world.air_at(at) * (1.0 - share) + PLATE_WATER * share;
        let across = velocity.dot(normal);
        let force = -normal * (k * across * velocity.length());
        push.at(clamp_length(force, 50.0 * standard_gravity()), at, centre);
    }

    let frame = grid.frame();
    let (forward, right, up) = (frame.forward, frame.right, frame.up);
    let parts = &grid.parts;

    // the engines' power, shared by the propellers and the wheels asking for it
    let throttle_of = |part: &Part| -> Option<(f32, Vec3)> {
        if part.kind != PartKind::Propeller {
            return None;
        }
        let axis = part.facing.as_vec3();
        let offset = part.centre() - grid.centre;
        Some(if axis.dot(forward).abs() > 0.5 {
            let aside = offset.dot(right);
            let differential = if aside.abs() > 0.75 {
                -aside.signum()
            } else {
                0.0
            };
            (
                (controls.forward + controls.turn * differential).clamp(-1.0, 1.0),
                forward,
            )
        } else if axis.dot(up).abs() > 0.5 {
            (controls.rise, up)
        } else {
            let ahead = if offset.dot(forward) >= 0.0 {
                1.0
            } else {
                -1.0
            };
            (controls.turn * ahead, right)
        })
    };
    // the wheels on the ground, and how far it is under each: only they ask for power
    let up_w = dir(up);
    let reach = WHEEL_RADIUS + SUSPENSION_TRAVEL;
    let all_wheels = parts
        .iter()
        .filter(|part| part.kind == PartKind::Wheel)
        .count();
    let wheels: Vec<(&Part, Vec3, f32)> = parts
        .iter()
        .filter(|part| part.kind == PartKind::Wheel)
        .filter_map(|part| {
            let at = to_world(part.centre());
            cast(at, -up_w, reach).map(|(distance, _)| (part, at, distance))
        })
        .collect();
    // how hard a propeller at `at` bites: the air carries it as thick as it is there, the
    // water harder
    let gain_at = |at: Vec3| {
        let (share, _) = submerged(world, at);
        world.air_at(at) * (1.0 - share) + WATER_GAIN * share
    };
    // the handbrake holds the wheels: they ask nothing of the engines
    let braking = grid.rise_brakes && controls.rise > 0.0;
    // a propeller asks its whole demand wherever it bites, however thin the air; only one with
    // nothing to bite, in the Void, asks nothing
    let demand: f32 = parts
        .iter()
        .filter_map(|part| {
            let (throttle, _) = throttle_of(part)?;
            let bites = gain_at(to_world(part.centre())) > 0.0;
            bites.then_some(throttle.abs() * PROPELLER_DEMAND)
        })
        .sum::<f32>()
        + if braking {
            0.0
        } else {
            wheels.len() as f32 * controls.forward.abs() * WHEEL_DEMAND
        };
    // the fuel engines give first, the electric motors the rest (A9): the motors are asked
    // together what the fuel engines leave, which the networks aboard serve with those that can,
    // and give what they got of it
    let fuel_engines = if running.fueled { grid.engines } else { 0.0 };
    let motors: f32 = grid.motors.iter().map(|&cell| running.fed(cell)).sum();
    let power = if demand > 0.0 {
        ((fuel_engines + motors) / demand).min(1.0)
    } else {
        0.0
    };
    push.burn += (demand * power).min(fuel_engines);
    push.drive = (demand - fuel_engines).clamp(0.0, grid.motors.len() as f32);

    // the jets, each group as its way is asked: their torque is what the gyroscopes hold
    let shares = balanced_jets(grid, running, state, world);
    let cruise = cruise_throttles(grid, &shares, controls, running, state, world);
    let throttles = match &controls.flight {
        Some(flight) => space_throttles(
            grid, &shares, &cruise, controls, flight, running, state, world,
        ),
        None => grid
            .jets
            .iter()
            .zip(&shares)
            .map(|(jet, share)| {
                let throttle = jet_throttle(&jet.part, grid, controls);
                match jet.way {
                    // these turn the vehicle
                    Way::Right | Way::Left => throttle,
                    way => throttle.min(cruise[way.index()]) * share,
                }
            })
            .collect(),
    };
    let before = push.torque;
    for (jet, throttle) in grid.jets.iter().zip(throttles) {
        let at = to_world(jet.part.centre());
        let throttle = throttle.clamp(0.0, 1.0) * jet.breath(running, world.air_at(at));
        if throttle <= 0.0 {
            continue;
        }
        let throttle = if jet.part.kind == PartKind::IonThruster {
            // power alone, in any air and in the void: no more than what it got at the last
            // world tick, nor than its throttle asks now
            push.asked.push((jet.part.cell, throttle));
            running.fed(jet.part.cell).min(throttle)
        } else {
            throttle
        };
        push.at(
            dir(frame.toward(jet.way)) * (throttle * jet.strength()),
            at,
            centre,
        );
        match jet.part.kind {
            PartKind::Thruster => push.burn += throttle * THRUSTER_BURN,
            PartKind::Nozzle => push.ergol += throttle * NOZZLE_BURN,
            PartKind::IonThruster => {}
            _ => push.ergol += throttle * MANEUVERING_BURN,
        }
        let shown = &mut push.throttles[jet.way.index()];
        *shown = shown.max(throttle);
    }
    let jets = push.torque - before;

    for part in parts {
        let at = to_world(part.centre());
        match part.kind {
            PartKind::Propeller => {
                let Some((throttle, axis)) = throttle_of(part) else {
                    continue;
                };
                let gain = gain_at(at);
                // backward along the vehicle, it pushes less; aside or up, as much either way
                let throttle = if axis == forward {
                    astern(throttle)
                } else {
                    throttle
                };
                push.at(
                    dir(axis) * (throttle * PROPELLER_THRUST * gain * power),
                    at,
                    centre,
                );
            }
            PartKind::Parachute if running.chute_open => {
                // an open canopy holds back the motion through the air, as thick as it is
                let velocity = state.velocity_at(at);
                let drag = -velocity * (CHUTE_DRAG * world.air_at(at) * velocity.length());
                // never more than half of what stops the vehicle in a step
                let most = state.mass * velocity.length() / super::physics::STEP * 0.5;
                push.at(clamp_length(drag, most), at, centre);
            }
            _ => {}
        }
    }

    // the wheels: a spring under each, and the grip of its tyre
    if !wheels.is_empty() {
        let share = state.mass / all_wheels as f32;
        let stiffness = share * g / SUSPENSION_SAG;
        let damping = SUSPENSION_DAMPING * 2.0 * (stiffness * share).sqrt();
        let speed = state.velocity.length();
        for &(wheel, at, distance) in &wheels {
            let compression = reach - distance;
            let velocity = state.velocity_at(at);
            let load = (stiffness * compression - damping * velocity.dot(up_w)).max(0.0);
            push.at(up_w * load, at, centre);

            let offset = wheel.centre() - grid.centre;
            let steer = if offset.dot(forward) > 0.5 {
                controls.turn * STEER_ANGLE / (1.0 + speed / STEER_HALF_SPEED)
            } else {
                0.0
            };
            let rolling = dir(forward * steer.cos() + right * steer.sin());
            let lateral = rolling.cross(up_w);
            let ground = at - up_w * distance;
            let v_long = velocity.dot(rolling);
            let v_lat = velocity.dot(lateral);
            let grip = GRIP * load;
            let resistance = -(v_long * 2.0).clamp(-1.0, 1.0) * ROLLING * grip;
            let mut long = if controls.forward != 0.0 {
                let drive = ENGINE_POWER * WHEEL_DEMAND * power / v_long.abs().max(2.0);
                astern(controls.forward) * drive.min(0.6 * grip) + resistance
            } else {
                // and the engine's braking
                resistance * 4.0
            };
            if braking {
                long = -(v_long * 4.0).clamp(-1.0, 1.0) * grip * controls.rise;
            }
            let lat = -(v_lat * 3.0).clamp(-1.0, 1.0) * grip;
            let tyre = clamp_length(rolling * long + lateral * lat, grip);
            // put the grip partly at the height of the centre of mass: less roll
            let lever = ground + up_w * ((centre - ground).dot(up_w) * ANTI_ROLL);
            push.at(tyre, lever, centre);
        }
    }

    // the balloons: they hold the vehicle's height, or climb and sink with `rise`
    let balloons: Vec<&Part> = parts
        .iter()
        .filter(|part| part.kind == PartKind::Balloon)
        .collect();
    if !balloons.is_empty() {
        let climb = -state.velocity.dot(down);
        let wanted = controls.rise.clamp(-1.0, 1.0) * BALLOON_CLIMB;
        let needed = state.mass * (g + (wanted - climb) * 2.0);
        // each lifts as thick as the air is around it
        let carried: Vec<(Vec3, f32)> = balloons
            .iter()
            .map(|balloon| {
                let at = to_world(balloon.centre());
                (at, world.air_at(at))
            })
            .collect();
        let air: f32 = carried.iter().map(|(_, air)| air).sum();
        if air > 0.0 {
            let lift = needed.clamp(0.0, air * BALLOON_LIFT * g);
            for (at, share) in carried {
                push.at(-down * (lift * share / air), at, centre);
            }
        }
    }

    // the gyroscopes: a torque that rights the vehicle, damps its spin and yaws it
    let gyros = parts
        .iter()
        .filter(|part| part.kind == PartKind::Gyroscope)
        .count() as f32;
    if let (true, Some(flight)) = (gyros > 0.0, &controls.flight) {
        let torque = hold_attitude(flight, state, gyros * GYRO_ATTITUDE, jets);
        if torque.is_finite() {
            push.torque += torque;
        }
    } else if gyros > 0.0 {
        let up_w = dir(up);
        let world_up = -down;
        let righting = up_w.cross(world_up) * GYRO_RIGHTING;
        let yaw_rate = state.spin.dot(world_up);
        let wanted_yaw = controls.turn * -1.5;
        let damping = -(state.spin - world_up * yaw_rate) * GYRO_DAMPING
            + world_up * ((wanted_yaw - yaw_rate) * GYRO_YAW);
        // and they hold it against the wind on a hull larger on a side, which would lean a
        // rocket on its climb
        let torque = clamp_length((righting + damping) * gyros - windage, gyros * 1500.0);
        if torque.is_finite() {
            push.torque += torque;
        }
    }

    push
}

/// How hard each way is asked of the jets.
fn asked(controls: &Controls, way: Way) -> f32 {
    match way {
        Way::Ahead => controls.forward,
        Way::Back => -controls.forward,
        Way::Right => controls.strafe,
        Way::Left => -controls.strafe,
        Way::Up => controls.rise,
        Way::Down => -controls.rise,
    }
}

/// The thrust the jets of `way` can give together now.
fn group_thrust(
    grid: &GridForces,
    shares: &[f32],
    way: Way,
    running: Running,
    state: &BodyState,
    world: &ChunkMap,
) -> f32 {
    grid.jets
        .iter()
        .zip(shares)
        .filter(|(jet, _)| jet.way == way)
        .map(|(jet, share)| jet.thrust(running, state, world) * share)
        .sum()
}

/// The most each way is throttled, from 0 to 1: a ship that goes the way asked as fast as a
/// vehicle may (`shared::vehicles::speed_limit`) only holds its weight, and burns no more.
fn cruise_throttles(
    grid: &GridForces,
    shares: &[f32],
    controls: &Controls,
    running: Running,
    state: &BodyState,
    world: &ChunkMap,
) -> [f32; 6] {
    let toward = |way| state.pose.dir_to_world(grid.frame.toward(way));
    let wanted: Vec3 = Way::ALL
        .map(|way| toward(way) * asked(controls, way).max(0.0))
        .into_iter()
        .sum();
    let wanted = wanted.normalize_or_zero();
    let left = speed_limit(world, state.centre) - state.velocity.dot(wanted);
    let faster = wanted * (left.max(0.0) / super::physics::STEP) - gravity_at(world, state.centre);
    Way::ALL.map(|way| {
        let full = group_thrust(grid, shares, way, running, state, world);
        if full <= 0.0 {
            return 1.0;
        }
        (faster.dot(toward(way)) * state.mass / full).clamp(0.0, 1.0)
    })
}

/// The throttle of each jet of a ship flown as in space (`Controls::flight`): its group pushes
/// as its way is asked, or, where nothing is asked along an axis, as the dampeners need to stop
/// the ship there beside its reference and to hold its weight. `shares`: `balanced_jets`;
/// `cruise`: `cruise_throttles`.
#[allow(clippy::too_many_arguments)]
fn space_throttles(
    grid: &GridForces,
    shares: &[f32],
    cruise: &[f32; 6],
    controls: &Controls,
    flight: &Flight,
    running: Running,
    state: &BodyState,
    world: &ChunkMap,
) -> Vec<f32> {
    let gravity = gravity_at(world, state.centre);
    let drift = state.velocity - running.reference;
    let throttles = Way::ALL.map(|way| {
        let asked = asked(controls, way);
        if asked != 0.0 {
            return asked.min(cruise[way.index()]);
        }
        let full = group_thrust(grid, shares, way, running, state, world);
        if !flight.dampeners || full <= 0.0 {
            return 0.0;
        }
        let axis = state.pose.dir_to_world(grid.frame.toward(way));
        let drift = drift.dot(axis);
        let braking = if drift.abs() < DRIFT_LEFT {
            0.0
        } else {
            drift / DAMPENING_TIME
        };
        -(braking + gravity.dot(axis)) * state.mass / full
    });
    grid.jets
        .iter()
        .zip(shares)
        .map(|(jet, share)| throttles[jet.way.index()].clamp(0.0, 1.0) * share)
        .collect()
}

/// The share of its thrust each jet gives, the strongest of its group 1, so that together those
/// of a group turn the vehicle as little as they can: less from those farther from its centre of mass.
fn balanced_jets(
    grid: &GridForces,
    running: Running,
    state: &BodyState,
    world: &ChunkMap,
) -> Vec<f32> {
    let centre = state.pose.to_local(state.centre);
    let mut shares = vec![1.0; grid.jets.len()];
    for way in Way::ALL {
        // across the push, on two axes
        let toward = grid.frame.toward(way);
        let side = toward.any_orthonormal_vector();
        let over = toward.cross(side);
        let group: Vec<(usize, Vec2, f32)> = grid
            .jets
            .iter()
            .enumerate()
            .filter(|(_, jet)| jet.way == way)
            .map(|(i, jet)| {
                let at = jet.part.centre() - centre;
                let lever = Vec2::new(at.dot(side), at.dot(over));
                (i, lever, jet.thrust(running, state, world))
            })
            .collect();
        // a share 1 - k.lever, with the k that leaves no torque
        let (mut sum, mut spread) = (Vec2::ZERO, Mat2::ZERO);
        for &(_, lever, thrust) in &group {
            sum += lever * thrust;
            spread += Mat2::from_cols(lever * lever.x, lever * lever.y) * thrust;
        }
        // jets in line leave a way across it that no share changes
        spread += Mat2::IDENTITY * (1e-3 * (spread.x_axis.x + spread.y_axis.y) + 1e-3);
        let k = spread.inverse() * sum;
        let share = |lever: Vec2| 1.0 - k.dot(lever);
        // of those that push: a thruster without air or fuel is no measure of the others
        let most = group
            .iter()
            .filter(|(_, _, thrust)| *thrust > 0.0)
            .map(|(_, lever, _)| share(*lever))
            .fold(1e-6, f32::max);
        for (i, lever, _) in group {
            shares[i] = (share(lever) / most).clamp(LEAST_BALANCED, 1.0);
        }
    }
    shares
}

/// The torque by which gyroscopes of `strength` turn a ship to the attitude its pilot asks,
/// without going past it, and hold it against the torque of its `jets`.
fn hold_attitude(flight: &Flight, state: &BodyState, strength: f32, jets: Vec3) -> Vec3 {
    let turn = Mat3::from_quat(state.pose.rotation);
    let inertia = turn * state.inertia * turn.transpose();
    let gap = flight.attitude * state.pose.rotation.inverse();
    // the short way round
    let gap = if gap.w < 0.0 { -gap } else { gap }.to_scaled_axis();
    let (axis, angle) = (gap.normalize_or_zero(), gap.length());
    let heavy = (inertia * axis).length().max(1e-3);
    // the fastest turn it can still stop in time
    let stopped = (2.0 * BRAKING_SHARE * strength / heavy * angle).sqrt();
    let wanted = axis * MAX_TURN.min(stopped).min(ATTITUDE_GAIN * angle);
    clamp_length(inertia * (wanted - state.spin) / SPIN_LAG - jets, strength)
}

/// The throttle of a jet in the air: it pushes away from its mouth, read from the
/// channel of that way.
fn jet_throttle(part: &Part, grid: &GridForces, controls: &Controls) -> f32 {
    let Axes { forward, right, up } = grid.frame;
    let toward = -part.facing.as_vec3();
    let offset = part.centre() - grid.centre;
    if toward.dot(forward).abs() > 0.5 {
        controls.forward * toward.dot(forward).signum()
    } else if toward.dot(up).abs() > 0.5 {
        controls.rise * toward.dot(up).signum()
    } else {
        let ahead = if offset.dot(forward) >= 0.0 {
            1.0
        } else {
            -1.0
        };
        controls.turn * toward.dot(right).signum() * ahead
    }
}

fn clamp_length(v: Vec3, max: f32) -> Vec3 {
    let length = v.length();
    if length > max && length > 0.0 {
        v * (max / length)
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::VehiclePose;
    use shared::world::{BlockData, BlockDirection, BlockId};

    fn bowl(hole: Option<IVec3>) -> Vehicle {
        let mut blocks = Vec::new();
        for x in 0..5 {
            for y in 0..3 {
                for z in 0..5 {
                    let wall = y == 0 || x == 0 || z == 0 || x == 4 || z == 4;
                    let cell = IVec3::new(x, y, z);
                    if wall && Some(cell) != hole {
                        blocks.push((cell, BlockData::new(BlockId::Stone, BlockDirection::Front)));
                    }
                }
            }
        }
        Vehicle::from_blocks(blocks, VehiclePose::default())
    }

    #[test]
    fn the_hold_of_a_bowl_is_sealed_air_until_its_floor_or_its_wall_is_holed() {
        assert_eq!(sealed_air(&bowl(None)).len(), 3 * 2 * 3);
        assert!(
            sealed_air(&bowl(Some(IVec3::new(2, 0, 2)))).is_empty(),
            "a hole in the floor"
        );
        assert!(
            sealed_air(&bowl(Some(IVec3::new(0, 1, 2)))).is_empty(),
            "a hole in a wall"
        );
    }

    #[test]
    fn faces_inside_the_hold_are_not_dragged() {
        let open = GridForces::of(&bowl(Some(IVec3::new(2, 0, 2))));
        let sealed = GridForces::of(&bowl(None));
        assert!(sealed.faces.len() < open.faces.len());
    }

    /// A map with the vault of Space and nothing in it.
    fn vaulted() -> ChunkMap {
        let mut world = ChunkMap::default();
        world.set_vault(shared::world::Vault::new(400, 1500));
        world
    }

    /// The vault of `vaulted`.
    fn vault() -> shared::world::Vault {
        vaulted().vault().unwrap()
    }

    /// Fuel and ergol aboard, the parachutes folded, no motor fed.
    const FULL: Running = Running {
        fueled: true,
        ergol: true,
        chute_open: false,
        fed: &[],
        reference: Vec3::ZERO,
    };

    /// The push on a vehicle of `blocks` whose centre of mass is at the height `y` of `world`,
    /// moving at `velocity`, driven by `controls`, its tanks full.
    fn push_on(
        world: &ChunkMap,
        blocks: Vec<(IVec3, BlockData)>,
        y: f32,
        velocity: Vec3,
        controls: Controls,
    ) -> Push {
        push_with(world, blocks, y, velocity, controls, FULL)
    }

    /// `push_on`, running on `running`.
    fn push_with(
        world: &ChunkMap,
        blocks: Vec<(IVec3, BlockData)>,
        y: f32,
        velocity: Vec3,
        controls: Controls,
        running: Running,
    ) -> Push {
        let vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(Vec3::new(0.0, y, 0.0)));
        let grid = GridForces::of(&vehicle);
        let state = BodyState {
            pose: vehicle.pose,
            centre: vehicle.centre_of_mass(),
            velocity,
            spin: Vec3::ZERO,
            mass: vehicle.mass().mass,
            inertia: vehicle.mass().inertia,
        };
        apply(&grid, &controls, running, &state, world, &|_, _, _| None)
    }

    /// What lifts a vehicle against the world's down, its weight taken out.
    fn lift(world: &ChunkMap, push: &Push, y: f32, mass: f32) -> f32 {
        (push.force - gravity_at(world, Vec3::new(0.0, y, 0.0)) * mass).y
    }

    /// The bug caught: a plane whose wings carry it as well up in the vault as on the ground,
    /// or a plane that changed under it (`docs/rfcs/space-living.md`, 5.1).
    #[test]
    fn a_wing_lifts_as_ever_low_down_less_up_in_the_vault_and_nothing_in_the_void() {
        let wing = vec![(
            IVec3::ZERO,
            BlockData::new(BlockId::VehicleWing, BlockDirection::Front),
        )];
        let mass = Vehicle::from_blocks(wing.clone(), VehiclePose::default())
            .mass()
            .mass;
        let ahead = Vec3::new(0.0, 0.0, -30.0);
        let at = |world: &ChunkMap, y: f32| {
            let push = push_on(world, wing.clone(), y, ahead, Controls::IDLE);
            lift(world, &push, y, mass)
        };
        let vault = vault();
        let ground = at(&vaulted(), 10.0);
        assert!(ground > 0.0, "a wing lifts going forward: {ground}");
        assert_eq!(ground, at(&ChunkMap::default(), 10.0), "as without a vault");
        let middle = (vault.fade_bottom + vault.void_bottom) as f32 / 2.0;
        let high = at(&vaulted(), middle);
        assert!(
            high > 0.0 && high < ground,
            "thinner air: {high} of {ground}"
        );
        let void = at(&vaulted(), vault.void_bottom as f32 + 10.0);
        assert!(void.abs() < 1e-4, "no air: {void}");
    }

    /// The bug caught: an air-breathing thruster pushing in the Void.
    #[test]
    fn a_thruster_pushes_in_the_air_and_does_nothing_in_the_void() {
        let thruster = vec![(
            IVec3::ZERO,
            shared::vehicles::parts::facing_block(BlockId::VehicleThruster, IVec3::NEG_Y),
        )];
        let mass = Vehicle::from_blocks(thruster.clone(), VehiclePose::default())
            .mass()
            .mass;
        let rise = Controls {
            rise: 1.0,
            ..Controls::IDLE
        };
        let world = vaulted();
        let low = push_on(&world, thruster.clone(), 10.0, Vec3::ZERO, rise);
        assert!(lift(&world, &low, 10.0, mass) > 0.0, "it pushes up");
        assert!(low.burn > 0.0, "and burns");
        let y = vault().void_bottom as f32 + 10.0;
        let void = push_on(&world, thruster, y, Vec3::ZERO, rise);
        assert!(
            void.force.length() < 1e-4,
            "nothing in the Void: {}",
            void.force
        );
        assert_eq!(void.burn, 0.0, "nor burns");
    }

    fn mass_of(blocks: &[(IVec3, BlockData)]) -> f32 {
        Vehicle::from_blocks(blocks.to_vec(), VehiclePose::default())
            .mass()
            .mass
    }

    /// The bug caught: a rocket nozzle that breathes air like a thruster, that pushes without
    /// ergol, or that burns the engines' fuel (`docs/rfcs/space-living.md`, 5.2).
    #[test]
    fn a_nozzle_pushes_harder_than_a_thruster_and_as_well_in_the_void_on_ergol_alone() {
        let one = |id| {
            vec![(
                IVec3::ZERO,
                shared::vehicles::parts::facing_block(id, IVec3::NEG_Y),
            )]
        };
        let (nozzle, thruster) = (one(BlockId::RocketNozzle), one(BlockId::VehicleThruster));
        let rise = Controls {
            rise: 1.0,
            ..Controls::IDLE
        };
        let world = vaulted();
        let lift_at = |blocks: &Vec<(IVec3, BlockData)>, y: f32, running: Running| {
            let push = push_with(&world, blocks.clone(), y, Vec3::ZERO, rise, running);
            (lift(&world, &push, y, mass_of(blocks)), push)
        };
        let (low, push) = lift_at(&nozzle, 10.0, FULL);
        let (jet, _) = lift_at(&thruster, 10.0, FULL);
        assert!(
            low > jet,
            "a nozzle outpushes a thruster: {low} against {jet}"
        );
        assert!(push.ergol > 0.0, "it burns ergol");
        assert_eq!(push.burn, 0.0, "and no fuel");
        let void = vault().void_bottom as f32 + 10.0;
        let (high, _) = lift_at(&nozzle, void, FULL);
        assert!(
            (high - low).abs() < 1e-2,
            "as much in the Void: {high} of {low}"
        );
        let dry = Running {
            ergol: false,
            ..FULL
        };
        let (none, push) = lift_at(&nozzle, 10.0, dry);
        assert!(none.abs() < 1e-4, "nothing without ergol: {none}");
        assert_eq!(push.ergol, 0.0);
    }

    fn part(id: BlockId, cell: IVec3, toward: IVec3) -> (IVec3, BlockData) {
        (cell, shared::vehicles::parts::facing_block(id, toward))
    }

    const AHEAD: Controls = Controls {
        forward: 1.0,
        ..Controls::IDLE
    };

    /// How hard `push` drives a vehicle without a helm forward, along its grid's `-Z`.
    fn ahead(push: &Push) -> f32 {
        -push.force.z
    }

    /// What `push` asks of the ion thruster at `cell`, as a share of its rated power.
    fn asked(push: &Push, cell: IVec3) -> f32 {
        let mut asked = push.asked.clone();
        shared::vehicles::sort_shares(&mut asked);
        shared::vehicles::power_share(&asked, cell)
    }

    /// The bugs caught: a motor that drives without power, a starved one that drives as hard
    /// as a fed one, one weaker or stronger than the engine it stands for, or one that burns
    /// the tank (`docs/rfcs/electricity-aboard.md`, A9).
    #[test]
    fn a_motor_drives_with_the_power_it_got_as_an_engine_and_burns_no_fuel() {
        let motor = IVec3::ZERO;
        let propeller = part(BlockId::VehiclePropeller, IVec3::Z, IVec3::Z);
        let electric = vec![
            (
                motor,
                BlockData::new(BlockId::ElectricMotor, BlockDirection::Front),
            ),
            propeller,
        ];
        let fuelled = vec![
            (
                motor,
                BlockData::new(BlockId::VehicleEngine, BlockDirection::Front),
            ),
            propeller,
        ];
        let world = ChunkMap::default();
        let drive = |blocks: &Vec<(IVec3, BlockData)>, fed: &[(IVec3, f32)]| {
            let running = Running { fed, ..FULL };
            push_with(&world, blocks.clone(), 10.0, Vec3::ZERO, AHEAD, running)
        };
        let fed = drive(&electric, &[(motor, 1.0)]);
        let starved = drive(&electric, &[(motor, 0.5)]);
        let unfed = drive(&electric, &[]);
        let engine = drive(&fuelled, &[]);
        assert!(ahead(&fed) > 0.0, "fed, it drives: {}", ahead(&fed));
        assert!(
            ahead(&starved) > 0.0 && ahead(&starved) < ahead(&fed),
            "starved, it drives less: {} of {}",
            ahead(&starved),
            ahead(&fed)
        );
        assert!(ahead(&unfed).abs() < 1e-4, "unfed, it drives nothing");
        assert!(
            (ahead(&fed) - ahead(&engine)).abs() < 1e-3,
            "fed, as an engine: {} and {}",
            ahead(&fed),
            ahead(&engine)
        );
        for push in [&fed, &starved, &unfed] {
            assert_eq!(push.burn, 0.0, "a motor burns no fuel");
            assert!(push.drive > 0.0, "the drive asks it");
            assert_eq!(push.drive, fed.drive, "whatever it got");
        }
        assert!(engine.burn > 0.0);
    }

    /// The bug caught: a motor that draws on its vehicle's batteries while its driver lets go.
    #[test]
    fn an_idle_motor_asks_nothing() {
        let motor = IVec3::ZERO;
        let blocks = vec![
            (
                motor,
                BlockData::new(BlockId::ElectricMotor, BlockDirection::Front),
            ),
            part(BlockId::VehiclePropeller, IVec3::Z, IVec3::Z),
        ];
        let fed = [(motor, 1.0)];
        let running = Running { fed: &fed, ..FULL };
        let push = push_with(
            &ChunkMap::default(),
            blocks,
            10.0,
            Vec3::ZERO,
            Controls::IDLE,
            running,
        );
        assert_eq!(push.drive, 0.0);
        assert!(ahead(&push).abs() < 1e-4);
    }

    /// The bugs caught: a car with an engine and a motor that runs on its batteries while its
    /// tank is full, or that stops when the tank runs dry; the engines give first, the motors
    /// the rest (A9).
    #[test]
    fn fuel_engines_drive_first_and_motors_for_the_rest() {
        let motor = IVec3::new(1, 0, 0);
        // enough propellers to ask two engines at full throttle: an engine and a motor give them
        let propellers = (2.0 / PROPELLER_DEMAND).ceil().max(2.0) as i32;
        let mut blocks = vec![
            (
                IVec3::ZERO,
                BlockData::new(BlockId::VehicleEngine, BlockDirection::Front),
            ),
            (
                motor,
                BlockData::new(BlockId::ElectricMotor, BlockDirection::Front),
            ),
        ];
        blocks.extend(
            (0..propellers).map(|x| part(BlockId::VehiclePropeller, IVec3::new(x, 0, 1), IVec3::Z)),
        );
        let world = ChunkMap::default();
        let fed = [(motor, 1.0)];
        let drive = |controls: Controls, running: Running| {
            push_with(&world, blocks.clone(), 10.0, Vec3::ZERO, controls, running)
        };
        // the throttle that asks one engine: the engine alone, the motor asked nothing
        let one_engine = Controls {
            forward: 1.0 / (propellers as f32 * PROPELLER_DEMAND),
            ..AHEAD
        };
        let slow = drive(one_engine, Running { fed: &fed, ..FULL });
        assert!(
            slow.drive.abs() < 1e-5,
            "the engine is enough: {}",
            slow.drive
        );
        assert!(slow.burn > 0.0);
        // full throttle: the engine burns, the motor gives the rest
        let both = drive(AHEAD, Running { fed: &fed, ..FULL });
        let engine_only = drive(AHEAD, FULL);
        assert!(both.drive > 0.0, "the motor is asked the rest");
        assert!(ahead(&both) > ahead(&engine_only), "and drives it");
        assert_eq!(both.burn, engine_only.burn, "the motor burns nothing more");
        // the tank dry: the motor alone, asked all it gives
        let dry = Running {
            fueled: false,
            fed: &fed,
            ..FULL
        };
        let electric = drive(AHEAD, dry);
        assert_eq!(electric.burn, 0.0);
        assert_eq!(electric.drive, 1.0, "one motor's whole power");
        assert!(ahead(&electric) > 0.0 && ahead(&electric) < ahead(&both));
    }

    /// The bug caught: propellers paid for in the Void, where they push nothing: an electric
    /// ship drained its battery there, a fuel one burnt its tank, for no push.
    #[test]
    fn a_propeller_in_the_void_asks_no_power() {
        let motor = IVec3::ZERO;
        let propeller = part(BlockId::VehiclePropeller, IVec3::Z, IVec3::Z);
        let with = |engine: BlockId| {
            vec![
                (motor, BlockData::new(engine, BlockDirection::Front)),
                propeller,
            ]
        };
        let world = vaulted();
        let void = vault().void_bottom as f32 + 10.0;
        let fed = [(motor, 1.0)];
        let running = Running { fed: &fed, ..FULL };
        let drive = |blocks: Vec<(IVec3, BlockData)>, y: f32| {
            push_with(&world, blocks, y, Vec3::ZERO, AHEAD, running)
        };
        let (low, high) = (
            drive(with(BlockId::ElectricMotor), 10.0),
            drive(with(BlockId::ElectricMotor), void),
        );
        assert!(low.drive > 0.0, "in the air, it asks");
        assert_eq!(high.drive, 0.0, "in the Void, nothing");
        let (low, high) = (
            drive(with(BlockId::VehicleEngine), 10.0),
            drive(with(BlockId::VehicleEngine), void),
        );
        assert!(low.burn > 0.0, "in the air, it burns");
        assert_eq!(high.burn, 0.0, "in the Void, nothing");
    }

    /// The bug caught: propellers asking for less in the thinner air of the vault: planes burnt
    /// less up there, and an airship of more propellers than engines pushed as hard as low
    /// down, its propellers given more of the engines' power. A propeller that bites at all
    /// asks as much as ever, and pushes as the air is thick.
    #[test]
    fn a_propeller_in_thin_air_asks_as_much_as_low_down_and_pushes_less() {
        let engine = IVec3::ZERO;
        let with = |id: BlockId, propellers: i32| {
            let mut blocks = vec![(engine, BlockData::new(id, BlockDirection::Front))];
            blocks.extend(
                (0..propellers)
                    .map(|x| part(BlockId::VehiclePropeller, IVec3::new(x, 0, 1), IVec3::Z)),
            );
            blocks
        };
        let world = vaulted();
        let vault = vault();
        let thin = (vault.fade_bottom + vault.void_bottom) as f32 / 2.0;
        let air = world.air_at(Vec3::Y * thin);
        assert!(air > 0.0 && air < 1.0);
        let fed = [(engine, 1.0)];
        let running = Running { fed: &fed, ..FULL };
        let low_and_high = |id: BlockId, propellers: i32| {
            [10.0, thin]
                .map(|y| push_with(&world, with(id, propellers), y, Vec3::ZERO, AHEAD, running))
        };
        let [low, high] = low_and_high(BlockId::VehicleEngine, 1);
        assert_eq!(high.burn, low.burn, "it burns as much");
        let [low, high] = low_and_high(BlockId::ElectricMotor, 1);
        assert_eq!(high.drive, low.drive, "it asks the motor as much");
        // an engine for two propellers, as the stock airship
        let [low, high] = low_and_high(BlockId::VehicleEngine, 2);
        let (low, high) = (ahead(&low), ahead(&high));
        assert!(high > 0.0 && high < low, "{high} up there, {low} low down");
    }

    /// The bug caught: a car held by its handbrake (`rise`, on a car with no part that rises)
    /// paying its engines and motors for a drive its wheels do not give.
    #[test]
    fn a_car_held_by_its_handbrake_asks_no_power() {
        let motor = IVec3::ZERO;
        let blocks = vec![
            (
                motor,
                BlockData::new(BlockId::ElectricMotor, BlockDirection::Front),
            ),
            part(BlockId::VehicleWheel, IVec3::NEG_X, IVec3::NEG_X),
            part(BlockId::VehicleWheel, IVec3::X, IVec3::X),
        ];
        let vehicle = Vehicle::from_blocks(blocks, VehiclePose::at(Vec3::new(0.0, 10.0, 0.0)));
        let grid = GridForces::of(&vehicle);
        assert!(grid.rise_brakes);
        let state = BodyState {
            pose: vehicle.pose,
            centre: vehicle.centre_of_mass(),
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            mass: vehicle.mass().mass,
            inertia: vehicle.mass().inertia,
        };
        let fed = [(motor, 1.0)];
        let running = Running { fed: &fed, ..FULL };
        // its wheels on the ground, their springs half pressed
        let ground = |_: Vec3, _: Vec3, _: f32| Some((WHEEL_RADIUS, Vec3::Y));
        let on_ground = |controls: Controls| {
            apply(
                &grid,
                &controls,
                running,
                &state,
                &ChunkMap::default(),
                &ground,
            )
        };
        assert!(on_ground(AHEAD).drive > 0.0, "driven, its wheels ask");
        let held = on_ground(Controls { rise: 1.0, ..AHEAD });
        assert_eq!(held.drive, 0.0, "held, they ask nothing");
    }

    /// The bugs caught: an ion thruster that needs air, fuel or ergol, one that pushes unfed,
    /// more than its throttle, or as hard as a thruster (`docs/rfcs/electricity-aboard.md`,
    /// A10); and a fuel thruster beside it pushing in the Void.
    #[test]
    fn an_ion_thruster_pushes_on_power_alone_in_the_void_and_nothing_unfed() {
        let ion = IVec3::ZERO;
        let ship = vec![
            part(BlockId::IonThruster, ion, IVec3::NEG_Y),
            part(BlockId::VehicleThruster, IVec3::X, IVec3::NEG_Y),
        ];
        let mass = mass_of(&ship);
        let world = vaulted();
        let void = vault().void_bottom as f32 + 10.0;
        let rise = |share: f32| Controls {
            rise: share,
            ..Controls::IDLE
        };
        let fed = [(ion, 1.0)];
        let dry = Running {
            fueled: false,
            ergol: false,
            fed: &fed,
            ..FULL
        };
        let lift_of = |y: f32, controls: Controls, running: Running| {
            let push = push_with(&world, ship.clone(), y, Vec3::ZERO, controls, running);
            (lift(&world, &push, y, mass), push)
        };
        let (pushed, push) = lift_of(void, rise(1.0), dry);
        assert!(pushed > 0.0, "it pushes in the Void, dry: {pushed}");
        assert_eq!((push.burn, push.ergol), (0.0, 0.0), "burning nothing");
        assert_eq!(asked(&push, ion), 1.0);
        let (unfed, push) = lift_of(void, rise(1.0), FULL);
        assert!(
            unfed.abs() < 1e-4,
            "unfed, nothing; nor the fuel thruster: {unfed}"
        );
        assert_eq!(asked(&push, ion), 1.0, "it still asks");
        let (half, push) = lift_of(void, rise(0.5), dry);
        assert!(
            half > 0.0 && half < pushed,
            "half the throttle: {half} of {pushed}"
        );
        assert_eq!(asked(&push, ion), 0.5);
        let (_, push) = lift_of(void, Controls::IDLE, dry);
        assert_eq!(asked(&push, ion), 0.0, "idle, it asks nothing");

        // in the air, weaker than a thruster
        let one = |id| vec![part(id, IVec3::ZERO, IVec3::NEG_Y)];
        let (ions, jets) = (one(BlockId::IonThruster), one(BlockId::VehicleThruster));
        let fed = [(IVec3::ZERO, 1.0)];
        let low = |blocks: &Vec<(IVec3, BlockData)>| {
            let running = Running { fed: &fed, ..FULL };
            let push = push_with(&world, blocks.clone(), 10.0, Vec3::ZERO, rise(1.0), running);
            lift(&world, &push, 10.0, mass_of(blocks))
        };
        assert!(
            low(&ions) > 0.0 && low(&ions) < low(&jets),
            "{} and {}",
            low(&ions),
            low(&jets)
        );
    }

    /// The bug caught: a parachute that brakes in the Void, or not at all in the air.
    #[test]
    fn an_open_parachute_holds_back_a_fall_in_the_air_and_not_in_the_void() {
        let chute = vec![(
            IVec3::ZERO,
            shared::vehicles::parts::facing_block(BlockId::VehicleParachute, IVec3::Y),
        )];
        let mass = mass_of(&chute);
        let falling = Vec3::new(0.0, -20.0, 0.0);
        let world = vaulted();
        let open = Running {
            chute_open: true,
            ..FULL
        };
        let held = |y: f32, running: Running| {
            let push = push_with(&world, chute.clone(), y, falling, Controls::IDLE, running);
            lift(&world, &push, y, mass)
        };
        let (opened, folded) = (held(10.0, open), held(10.0, FULL));
        assert!(
            opened > folded && opened > 0.0,
            "open, it brakes: {opened} against {folded}"
        );
        let void = vault().void_bottom as f32 + 10.0;
        assert!(held(void, open).abs() < 1e-4, "nothing to hold in the Void");
    }
}
