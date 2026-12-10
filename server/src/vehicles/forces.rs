//! The forces on a vehicle at each step (`docs/rfcs/vehicles.md`, Physics, Parts and
//! channels): its weight, the push of the liquids its blocks are in, the drag of the water and
//! of the air on its faces, and the forces of its parts read from the driver's controls.
//!
//! Everything here is in world coordinates but where said; masses count blocks of water and
//! forces are masses times blocks per second squared.

use std::collections::VecDeque;

use bevy::math::{IVec3, Vec3};
use shared::vehicles::parts::{parts_of, Part, PartKind};
use shared::vehicles::{gravity_at, Controls, Vehicle, VehiclePose};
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
/// What a thruster burns at full throttle, in engines at full power (`Push::burn`).
const THRUSTER_BURN: f32 = 2.0;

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

/// The most cells a grid's box may hold for its sealed air to be found.
const SEALED_AIR_MAX_CELLS: usize = 1 << 19;

/// The forward, right and up of a vehicle, in grid axes: its helm's facing, or the grid's `-Z`
/// without a helm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

impl Default for Frame {
    fn default() -> Self {
        Self::facing(IVec3::NEG_Z)
    }
}

impl Frame {
    fn facing(forward: IVec3) -> Self {
        let forward = if forward.y == 0 && forward != IVec3::ZERO {
            forward.as_vec3()
        } else {
            Vec3::NEG_Z
        };
        Self {
            forward,
            right: forward.cross(Vec3::Y),
            up: Vec3::Y,
        }
    }
}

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
    frame: Frame,
    /// The centre of mass, in grid coordinates.
    centre: Vec3,
    engines: f32,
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
        let frame = Frame::facing(
            parts
                .iter()
                .find(|part| part.kind == PartKind::Helm)
                .map_or(IVec3::NEG_Z, |helm| helm.side),
        );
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
            PartKind::Propeller | PartKind::Thruster => part.facing.y != 0,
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
            parts,
            frame,
            centre,
            rise_brakes,
        }
    }

    /// The vehicle's forward, right and up, in grid axes.
    pub fn frame(&self) -> Frame {
        self.frame
    }

    /// How many empty cells of the grid displace water.
    pub fn sealed_air(&self) -> usize {
        self.air.len()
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
fn plate(part: &Part, frame: &Frame, centre: Vec3) -> Plate {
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
}

impl BodyState {
    fn velocity_at(&self, at: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(at - self.centre)
    }
}

/// The sum of the forces on a body, and of their torques about its centre of mass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Push {
    pub force: Vec3,
    pub torque: Vec3,
    /// What the engines and thrusters burnt for it, in engines at full power: a furnace's rate
    /// each (`physics::burn_fuel`).
    pub burn: f32,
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

/// Every force on a vehicle for this step. Without fuel (`fueled` false), its engines give no
/// power and its thrusters no thrust.
pub fn apply(
    grid: &GridForces,
    controls: &Controls,
    fueled: bool,
    state: &BodyState,
    world: &ChunkMap,
    cast: &CastRay,
) -> Push {
    let mut push = Push::default();
    let centre = state.centre;
    let gravity = gravity_at(centre);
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
    for (local, normal) in &grid.faces {
        let at = to_world(*local);
        let normal = dir(*normal);
        let into = state.velocity_at(at).dot(normal);
        if into <= 0.0 {
            continue;
        }
        let (share, _) = submerged(world, at);
        let k = AIR_FACE_DRAG + (WATER_FACE_DRAG - AIR_FACE_DRAG) * share;
        push.at(-normal * (k * into * into), at, centre);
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
        let k = PLATE_AIR + (PLATE_WATER - PLATE_AIR) * share;
        let across = velocity.dot(normal);
        let force = -normal * (k * across * velocity.length());
        push.at(clamp_length(force, 50.0 * g), at, centre);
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
    let demand: f32 = parts
        .iter()
        .filter_map(throttle_of)
        .map(|(throttle, _)| throttle.abs() * PROPELLER_DEMAND)
        .sum::<f32>()
        + wheels.len() as f32 * controls.forward.abs() * WHEEL_DEMAND;
    let power = if demand > 0.0 && fueled {
        (grid.engines / demand).min(1.0)
    } else {
        0.0
    };
    push.burn += demand * power;

    for part in parts {
        let at = to_world(part.centre());
        match part.kind {
            PartKind::Propeller => {
                let Some((throttle, axis)) = throttle_of(part) else {
                    continue;
                };
                let (share, _) = submerged(world, at);
                let gain = 1.0 + (WATER_GAIN - 1.0) * share;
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
            PartKind::Thruster => {
                // it pushes away from its nozzle, read from the channel of that way
                let toward = -part.facing.as_vec3();
                let offset = part.centre() - grid.centre;
                let throttle = if toward.dot(forward).abs() > 0.5 {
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
                };
                if throttle > 0.0 && fueled {
                    push.at(
                        dir(toward) * (throttle.min(1.0) * THRUSTER_THRUST),
                        at,
                        centre,
                    );
                    push.burn += throttle.min(1.0) * THRUSTER_BURN;
                }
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
            if grid.rise_brakes && controls.rise > 0.0 {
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
        let lift = needed.clamp(0.0, balloons.len() as f32 * BALLOON_LIFT * g);
        let each = -down * (lift / balloons.len() as f32);
        for balloon in balloons {
            push.at(each, to_world(balloon.centre()), centre);
        }
    }

    // the gyroscopes: a torque that rights the vehicle, damps its spin and yaws it
    let gyros = parts
        .iter()
        .filter(|part| part.kind == PartKind::Gyroscope)
        .count() as f32;
    if gyros > 0.0 {
        let up_w = dir(up);
        let world_up = -down;
        let righting = up_w.cross(world_up) * GYRO_RIGHTING;
        let yaw_rate = state.spin.dot(world_up);
        let wanted_yaw = controls.turn * -1.5;
        let damping = -(state.spin - world_up * yaw_rate) * GYRO_DAMPING
            + world_up * ((wanted_yaw - yaw_rate) * GYRO_YAW);
        let torque = clamp_length((righting + damping) * gyros, gyros * 1500.0);
        if torque.is_finite() {
            push.torque += torque;
        }
    }

    push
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
}
