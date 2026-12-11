//! The parts of a vehicle drawn moving (`docs/rfcs/vehicles.md`, Client): a propeller is the
//! disc of its blades, turning about its axis as fast as its driver opens the throttle; a wheel
//! is a disc on each side of its cell, rolling with the ground under it, and the band of its tyre
//! between them, which needs no turning to look rolling. The grid's mesh leaves
//! their cells out (`mesh::mesh_vehicles`), so that they do not show as still blocks too. A
//! parachute's block stays in the grid's mesh, and its canopy spreads over it while it is open
//! (`Canopy`).

use std::f32::consts::TAU;

use bevy::prelude::*;
use shared::vehicles::parts::{parts_of, Part, PartKind};
use shared::vehicles::{Vehicle, VehicleId};

use crate::world::ClientWorldMap;

/// How fast a propeller turns at full throttle, in radians per second.
const PROPELLER_SPIN: f32 = 40.0;
/// How quickly a propeller's spin follows its throttle, per second.
const SPIN_UP: f32 = 2.5;
/// The radius of a wheel, in blocks: what it turns by for the distance it rolls.
const WHEEL_RADIUS: f32 = 0.5;
/// How far from its cell's centre each disc of a wheel lies along its axle.
const WHEEL_HALF_WIDTH: f32 = 0.4;
/// The radius of a wheel's tyre band, just inside its discs so that their rims show.
const TYRE_RADIUS: f32 = 0.47;
/// The side of an open canopy, how far past its block it spreads, and how fast it opens and
/// folds, a share a second.
const CANOPY_SIDE: f32 = 4.0;
const CANOPY_HEIGHT: f32 = 2.5;
const CANOPY_SPEED: f32 = 3.0;

/// The canopy of a parachute, a child of the vehicle's entity: spread while the vehicle's
/// parachutes are open (`Vehicle::chute_open`), folded to nothing otherwise.
#[derive(Component, Debug)]
pub struct Canopy {
    vehicle: VehicleId,
    /// How far it is open, from 0 to 1.
    open: f32,
    /// Its place when open, in grid coordinates.
    spread: Transform,
}

/// A part of a vehicle drawn moving, a child of the vehicle's entity.
#[derive(Component, Debug)]
pub struct MovingPart {
    vehicle: VehicleId,
    kind: PartKind,
    /// The centre of its cell, in grid coordinates.
    centre: Vec3,
    /// The axis it turns about, in grid axes: a propeller's facing, a wheel's axle.
    axis: Vec3,
    /// How far it turned, in radians.
    angle: f32,
    /// How fast it turns, in radians per second.
    speed: f32,
    /// Whether its vehicle has an electric motor, which turns a propeller on its power: made
    /// again with the parts when a block of the vehicle changes (`mesh::mesh_vehicles`).
    motors: bool,
}

impl MovingPart {
    /// The orientation of its disc: across its axis, turned by its angle.
    fn rotation(&self) -> Quat {
        Quat::from_axis_angle(self.axis, self.angle) * Quat::from_rotation_arc(Vec3::Z, self.axis)
    }
}

/// The meshes and materials of the moving parts, made once.
pub struct MovingLooks {
    disc: Handle<Mesh>,
    propeller: Handle<StandardMaterial>,
    wheel: Handle<StandardMaterial>,
    /// The band of a wheel's tyre, along Y, closing the gap between its discs.
    tyre: Handle<Mesh>,
    rubber: Handle<StandardMaterial>,
    canopy: Handle<Mesh>,
    cloth: Handle<StandardMaterial>,
}

impl MovingLooks {
    pub fn new(
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        asset_server: &AssetServer,
    ) -> Self {
        let mut material = |texture: &str| {
            materials.add(StandardMaterial {
                base_color_texture: Some(
                    asset_server.load(format!("graphics/base_textures/blocks/{texture}.png")),
                ),
                alpha_mode: AlphaMode::Mask(0.5),
                perceptual_roughness: 0.9,
                reflectance: 0.1,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        };
        Self {
            disc: meshes.add(Rectangle::new(1.0, 1.0)),
            propeller: material("VehiclePropeller"),
            wheel: material("VehicleWheel"),
            tyre: meshes.add(Cylinder::new(TYRE_RADIUS, 2.0 * WHEEL_HALF_WIDTH)),
            canopy: meshes.add(Cuboid::new(CANOPY_SIDE, 0.2, CANOPY_SIDE)),
            cloth: material("VehicleParachute"),
            // the rim of the wheel's texture
            rubber: materials.add(StandardMaterial {
                base_color: Color::srgb_u8(49, 49, 52),
                perceptual_roughness: 0.9,
                reflectance: 0.1,
                ..default()
            }),
        }
    }
}

/// The cells of a grid drawn as moving parts: its propellers and wheels.
pub fn moving_cells(vehicle: &Vehicle) -> Vec<IVec3> {
    moving_parts(vehicle).map(|part| part.cell).collect()
}

/// Whether `vehicle` has an electric motor.
fn has_motors(vehicle: &Vehicle) -> bool {
    vehicle
        .blocks()
        .any(|(_, block)| PartKind::of(block.id) == Some(PartKind::Motor))
}

fn moving_parts(vehicle: &Vehicle) -> impl Iterator<Item = Part> {
    parts_of(vehicle.blocks())
        .into_iter()
        .filter(|part| matches!(part.kind, PartKind::Propeller | PartKind::Wheel))
}

/// Spawns the moving parts of `vehicle` under its entity `root`; returns their entities.
pub fn spawn_moving_parts(
    id: VehicleId,
    vehicle: &Vehicle,
    root: Entity,
    looks: &MovingLooks,
    commands: &mut Commands,
) -> Vec<Entity> {
    let mut spawned = Vec::new();
    let chutes = parts_of(vehicle.blocks())
        .into_iter()
        .filter(|part| part.kind == PartKind::Parachute);
    for chute in chutes {
        let up = chute.facing.as_vec3();
        let spread = Transform::from_translation(chute.centre() + up * CANOPY_HEIGHT)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, up));
        spawned.push(
            commands
                .spawn((
                    Name::new("Vehicle canopy"),
                    Canopy {
                        vehicle: id,
                        open: 0.0,
                        spread,
                    },
                    spread.with_scale(Vec3::ZERO),
                    Visibility::Inherited,
                    Mesh3d(looks.canopy.clone()),
                    MeshMaterial3d(looks.cloth.clone()),
                    ChildOf(root),
                ))
                .id(),
        );
    }
    let motors = has_motors(vehicle);
    for part in moving_parts(vehicle) {
        let axis = part.facing.as_vec3();
        if part.kind == PartKind::Wheel {
            spawned.push(
                commands
                    .spawn((
                        Name::new("Vehicle tyre"),
                        Transform::from_translation(part.centre())
                            .with_rotation(Quat::from_rotation_arc(Vec3::Y, axis)),
                        Visibility::Inherited,
                        Mesh3d(looks.tyre.clone()),
                        MeshMaterial3d(looks.rubber.clone()),
                        ChildOf(root),
                    ))
                    .id(),
            );
        }
        let (material, offsets) = match part.kind {
            PartKind::Propeller => (&looks.propeller, vec![0.0]),
            _ => (&looks.wheel, vec![-WHEEL_HALF_WIDTH, WHEEL_HALF_WIDTH]),
        };
        for offset in offsets {
            let moving = MovingPart {
                vehicle: id,
                kind: part.kind,
                centre: part.centre(),
                axis,
                angle: 0.0,
                speed: 0.0,
                motors,
            };
            let transform = Transform {
                translation: part.centre() + axis * offset,
                rotation: moving.rotation(),
                scale: Vec3::ONE,
            };
            spawned.push(
                commands
                    .spawn((
                        Name::new("Vehicle part"),
                        moving,
                        transform,
                        Visibility::Inherited,
                        Mesh3d(looks.disc.clone()),
                        MeshMaterial3d(material.clone()),
                        ChildOf(root),
                    ))
                    .id(),
            );
        }
    }
    spawned
}

/// Turns the propellers with their vehicle's throttle and rolls the wheels with its speed.
pub(super) fn turn_moving_parts(
    time: Res<Time<Real>>,
    world: Res<ClientWorldMap>,
    mut parts: Query<(&mut MovingPart, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut part, mut transform) in &mut parts {
        let Some(vehicle) = world.blocks.vehicles().get(part.vehicle) else {
            continue;
        };
        part.speed = match part.kind {
            PartKind::Propeller => {
                let wanted = throttle(vehicle, part.axis, part.motors) * PROPELLER_SPIN;
                part.speed + (wanted - part.speed) * (SPIN_UP * dt).min(1.0)
            }
            _ => rolling(vehicle, part.centre, part.axis),
        };
        part.angle = (part.angle + part.speed * dt).rem_euclid(TAU);
        transform.rotation = part.rotation();
    }
}

/// Spreads the canopies of the vehicles whose parachutes are open, and folds the others.
pub(super) fn open_canopies(
    time: Res<Time<Real>>,
    world: Res<ClientWorldMap>,
    mut canopies: Query<(&mut Canopy, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut canopy, mut transform) in &mut canopies {
        let open = world
            .blocks
            .vehicles()
            .get(canopy.vehicle)
            .is_some_and(|vehicle| vehicle.chute_open);
        let wanted = if open { 1.0 } else { 0.0 };
        let step = (CANOPY_SPEED * dt).min(1.0);
        canopy.open += (wanted - canopy.open).clamp(-step, step);
        // it unfolds from its block
        let share = canopy.open;
        *transform = Transform {
            translation: canopy.spread.translation.lerp(
                canopy.spread.translation - canopy.spread.up() * CANOPY_HEIGHT,
                1.0 - share,
            ),
            rotation: canopy.spread.rotation,
            scale: Vec3::splat(share),
        };
    }
}

/// The throttle a propeller turning about `axis` reads: `rise` for a lifting one, else
/// `forward`, or `turn` when only that is held; none once the vehicle is out of fuel and its
/// electric motors, if it has `motors`, out of power (`Vehicle::powered`, which its ion
/// thrusters' power sets too).
fn throttle(vehicle: &Vehicle, axis: Vec3, motors: bool) -> f32 {
    let controls = vehicle.controls;
    if !vehicle.has_fuel() && !(motors && vehicle.powered) {
        0.0
    } else if axis.y.abs() > 0.5 {
        controls.rise
    } else if controls.forward != 0.0 {
        controls.forward
    } else {
        controls.turn.abs()
    }
}

/// How fast a wheel at `centre` with its axle along `axis` (grid frame) turns, in radians per
/// second about its axle: rolling with the ground speed under it.
fn rolling(vehicle: &Vehicle, centre: Vec3, axis: Vec3) -> f32 {
    let at = vehicle.pose.to_world(centre);
    let velocity = vehicle.velocity_at(at);
    let up = vehicle.pose.dir_to_world(Vec3::Y);
    // rolling without slipping: the point on the ground stands still, ω × (-up · r) = -v
    up.cross(velocity).dot(vehicle.pose.dir_to_world(axis)) / WHEEL_RADIUS
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::parts::facing_block;
    use shared::vehicles::VehiclePose;
    use shared::world::BlockId;

    #[test]
    fn a_wheel_rolls_with_its_top_going_the_way_the_vehicle_goes() {
        let mut vehicle = Vehicle::from_blocks(
            [(IVec3::ZERO, facing_block(BlockId::VehicleWheel, IVec3::X))],
            VehiclePose::at(Vec3::ZERO),
        );
        assert_eq!(rolling(&vehicle, Vec3::splat(0.5), Vec3::X), 0.0, "still");
        for ahead in [Vec3::NEG_Z, Vec3::Z] {
            vehicle.velocity = ahead * 3.0;
            let turn = rolling(&vehicle, Vec3::splat(0.5), Vec3::X);
            let top = Quat::from_axis_angle(Vec3::X, turn * 0.01) * Vec3::Y;
            assert!(top.dot(ahead) > 0.0, "going {ahead}, turned by {turn}");
        }
    }

    /// The bug caught: the propellers of a vehicle with no fuel and no motor spun on the power
    /// its ion thrusters got (`Vehicle::powered`), which drives no propeller.
    #[test]
    fn a_propeller_turns_on_fuel_or_on_its_motors_power_only() {
        let blocks = |engine: BlockId| {
            [
                (
                    IVec3::ZERO,
                    facing_block(BlockId::VehiclePropeller, IVec3::Z),
                ),
                (IVec3::X, facing_block(engine, IVec3::NEG_Y)),
            ]
        };
        let ahead = |engine: BlockId| {
            let mut vehicle = Vehicle::from_blocks(blocks(engine), VehiclePose::at(Vec3::ZERO));
            vehicle.controls.forward = 1.0;
            vehicle.powered = true;
            vehicle
        };
        let turns = |vehicle: &Vehicle| throttle(vehicle, Vec3::Z, has_motors(vehicle));
        assert_eq!(
            turns(&ahead(BlockId::IonThruster)),
            0.0,
            "no fuel, no motor"
        );
        assert!(
            turns(&ahead(BlockId::ElectricMotor)) > 0.0,
            "its motor powered"
        );
    }
}
