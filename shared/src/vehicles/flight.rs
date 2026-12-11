//! Flying a ship in space (`docs/rfcs/solar-system.md`): the six ways its jets push, when its
//! helm flies it as in space rather than as in the air, and what its pilot asks of it there: an
//! attitude, its dampeners, and the body it keeps still beside.

use bevy::math::{IVec2, IVec3, Quat, Vec3};
use serde::{Deserialize, Serialize};

use super::parts::{Part, PartKind};
use super::{Vehicle, VehicleId};
use crate::world::solar::Frame;
use crate::world::ChunkMap;

/// The share of the world's weight under which a ship begins to fly as in space, and the one
/// over which it flies as in the air again.
const SPACE_BELOW: f32 = 0.25;
const AIR_ABOVE: f32 = 0.35;

/// One of the six ways a ship is pushed, seen from its helm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    Ahead,
    Back,
    Right,
    Left,
    Up,
    Down,
}

impl Way {
    pub const ALL: [Self; 6] = [
        Self::Ahead,
        Self::Back,
        Self::Right,
        Self::Left,
        Self::Up,
        Self::Down,
    ];

    /// Its rank in `ALL`, and in the throttles of a vehicle (`Vehicle::throttles`).
    pub fn index(self) -> usize {
        self as usize
    }
}

/// The forward, right and up of a vehicle, in grid axes: its helm's facing, or the grid's `-Z`
/// without a helm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axes {
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

impl Default for Axes {
    fn default() -> Self {
        Self::facing(IVec3::NEG_Z)
    }
}

impl Axes {
    pub fn facing(forward: IVec3) -> Self {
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

    /// The axes of a vehicle of these parts.
    pub fn of(parts: &[Part]) -> Self {
        Self::facing(
            parts
                .iter()
                .find(|part| part.kind == PartKind::Helm)
                .map_or(IVec3::NEG_Z, |helm| helm.side),
        )
    }

    /// `way`, a unit in grid axes.
    pub fn toward(&self, way: Way) -> Vec3 {
        match way {
            Way::Ahead => self.forward,
            Way::Back => -self.forward,
            Way::Right => self.right,
            Way::Left => -self.right,
            Way::Up => self.up,
            Way::Down => -self.up,
        }
    }

    /// The way `part` pushes, if it is a jet: away from its mouth.
    pub fn way_of(&self, part: &Part) -> Option<Way> {
        let toward = -part.facing.as_vec3();
        let jet = matches!(
            part.kind,
            PartKind::Thruster | PartKind::Nozzle | PartKind::Maneuvering | PartKind::IonThruster
        );
        jet.then(|| {
            Way::ALL
                .into_iter()
                .find(|&way| self.toward(way).dot(toward) > 0.5)
        })?
    }

    /// The turn from a camera's axes (ahead `-Z`) to the grid's.
    pub fn rotation(&self) -> Quat {
        Quat::from_mat3(&bevy::math::Mat3::from_cols(
            self.right,
            self.up,
            -self.forward,
        ))
    }
}

/// Whether the helm of a ship at the height `y` flies it as in space, `was` telling whether it
/// already did: where the world hardly weighs any more, or over a planet, which hangs over the
/// vault. A world without a vault has no space.
pub fn in_space(world: &ChunkMap, y: f32, was: bool) -> bool {
    world.world_pull(y).weight < if was { AIR_ABOVE } else { SPACE_BELOW }
}

/// Whether `vehicle` can be flown as in space: a gyroscope holds its attitude.
pub fn is_ship(vehicle: &Vehicle) -> bool {
    vehicle
        .blocks()
        .any(|(_, block)| PartKind::of(block.id) == Some(PartKind::Gyroscope))
}

/// A body a pilot keeps in its sights, whose motion its dampeners match.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    Earth,
    /// The planet of that rank in `Solar::planets`.
    Planet(u8),
    Vehicle(VehicleId),
}

/// What the pilot of a ship in space asks of it, beside its throttles.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    /// How its grid is to be turned in the map.
    #[serde(with = "packed")]
    pub attitude: Quat,
    /// Whether its thrusters stop it where nothing is asked.
    pub dampeners: bool,
    pub lock: Option<Lock>,
}

/// A rotation in four components of 1/32767. One that is none comes back as no turn.
mod packed {
    use bevy::math::Quat;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(q: &Quat, to: S) -> Result<S::Ok, S::Error> {
        q.to_array()
            .map(|c| (c.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Quat, D::Error> {
        let wire = <[i16; 4]>::deserialize(from)?;
        let q = Quat::from_array(wire.map(|c| f32::from(c) / 32767.0));
        Ok(if q.length() > 0.5 {
            q.normalize()
        } else {
            Quat::IDENTITY
        })
    }
}

/// The velocity of what a pilot at `at` keeps still beside, in its frame, at `time` (`running`:
/// whether the clock goes), for the Earth of `anchor`: the body it locked, or with none the
/// nearest, still in its own frame, as space is far from them all. None for a vehicle gone.
pub fn reference_velocity(
    world: &ChunkMap,
    at: Vec3,
    (time, running): (f64, bool),
    anchor: IVec2,
    lock: Option<Lock>,
) -> Option<Vec3> {
    let vehicle = match lock {
        None => return Some(Vec3::ZERO),
        Some(Lock::Vehicle(id)) => Some(world.vehicles().get(id)?),
        _ => None,
    };
    let Some(solar) = world.solar() else {
        return Some(vehicle.map_or(Vec3::ZERO, |vehicle| vehicle.velocity));
    };
    // how fast a frame goes in space
    let speed = |frame: Frame| match solar.planet(frame) {
        Some(planet) if running => planet.orbit.velocity(time),
        _ => Vec3::ZERO,
    };
    let target = match (lock, vehicle) {
        (_, Some(vehicle)) => {
            let place = vehicle.pose.translation;
            let turn = solar.view(place, time, vehicle.sky_anchor).turn;
            turn * vehicle.velocity + speed(solar.frame_of(place))
        }
        (Some(Lock::Planet(rank)), _) => speed(Frame::Planet(usize::from(rank))),
        _ => Vec3::ZERO,
    };
    let own = speed(solar.frame_of(at));
    Some(solar.view(at, time, anchor).direction(target - own))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::VehiclePose;
    use crate::world::solar::{Orbit, Planet, Solar, Terrain};
    use crate::world::{BlockData, BlockDirection, BlockId, Body, Vault};

    /// The bug caught: a pilot whose helm goes to and fro between its two ways of flying at the
    /// height where they change, or a world without a vault flown as space.
    #[test]
    fn a_helm_changes_its_way_of_flying_once_on_a_climb_and_once_on_a_descent() {
        let mut world = ChunkMap::default();
        assert!(!in_space(&world, 5000.0, false), "no vault, no space");
        world.set_vault(Vault::new(400, 1500));
        let mut space = false;
        let mut changes = 0;
        // a climb with a wobble, and back down
        for i in 0..6000 {
            let climb = if i < 3000 { i } else { 6000 - i } as f32;
            let y = climb + (i as f32 * 0.7).sin() * 20.0;
            let now = in_space(&world, y, space);
            changes += i32::from(now != space);
            space = now;
        }
        assert_eq!(changes, 2);
        assert!(!space, "back on the ground");
        assert!(in_space(&world, 1600.0, false), "in the Void");
    }

    /// The bug caught: a thruster sorted with those of another side when the helm does not face
    /// the grid's `-Z`.
    #[test]
    fn a_jet_pushes_away_from_its_mouth_as_seen_from_the_helm() {
        for helm in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            let axes = Axes::facing(helm);
            for way in Way::ALL {
                let jet = Part {
                    kind: PartKind::Nozzle,
                    cell: IVec3::ZERO,
                    facing: -axes.toward(way).as_ivec3(),
                    side: IVec3::Z,
                };
                assert_eq!(axes.way_of(&jet), Some(way));
            }
            let ahead = axes.rotation() * Vec3::NEG_Z;
            assert!(ahead.distance(helm.as_vec3()) < 1e-5);
        }
    }

    /// The bug caught: an attitude lost on the wire, or numbers of a client that turn a ship
    /// into nothing.
    #[test]
    fn an_attitude_survives_the_wire_and_one_that_is_none_is_no_turn() {
        let flight = Flight {
            attitude: Quat::from_euler(bevy::math::EulerRot::YXZ, 2.0, -0.4, 1.2),
            dampeners: true,
            lock: Some(Lock::Planet(1)),
        };
        let back: Flight = ron::from_str(&ron::to_string(&flight).unwrap()).unwrap();
        assert!(back.attitude.angle_between(flight.attitude) < 1e-3);
        assert_eq!(back.lock, flight.lock);
        let nothing = "(attitude:(0,0,0,0),dampeners:false,lock:None)";
        let back: Flight = ron::from_str(nothing).unwrap();
        assert!(back.attitude.is_normalized());
    }

    fn planet(id: &str, x: i32, radius: f32) -> Planet {
        Planet {
            id: id.into(),
            body: Body {
                centre: IVec3::new(x, 4200, 0),
                half: 192.0,
                strength: 0.4,
                round: true,
            },
            orbit: Orbit {
                radius,
                axis: Vec3::X,
                period: 24_000,
                phase: 0.25,
            },
            air: 0.0,
            ground: BlockId::Stone,
            patches: BlockId::Stone,
            poles: BlockId::Ice,
            terrain: Terrain::Craters,
        }
    }

    fn system() -> ChunkMap {
        let mut world = ChunkMap::default();
        world.set_vault(Vault::new(400, 1500));
        world.set_bodies(crate::world::Bodies::default().with_solar(Some(Solar {
            earth: 1600.0,
            ceiling: 1600,
            sky: 400,
            centre: Vec3::new(0.0, 10_450.0, 0.0),
            edge: 12_800.0,
            floor: 4800,
            planets: vec![planet("near", 0, 5200.0), planet("far", 4000, 7600.0)],
            belt: None,
        })));
        world
    }

    /// The bug caught: dampeners that match a body in the wrong frame: two ships that keep still
    /// beside a planet, one in open space and one from its ground, must agree.
    #[test]
    fn a_locked_body_moves_as_seen_from_the_frame_of_the_pilot() {
        let mut world = system();
        let solar = world.solar().unwrap().clone();
        let clock = (3000.0, true);
        let space = Vec3::new(9000.0, 10_000.0, 0.0);
        let home = solar.planets[0].body.middle() + Vec3::Y * 300.0;
        let of = |world: &ChunkMap, at, lock| {
            reference_velocity(world, at, clock, IVec2::ZERO, lock).unwrap()
        };
        let orbit = solar.planets[0].orbit.velocity(clock.0);
        let near = |a: Vec3, b: Vec3| a.distance(b) < 1e-2;
        assert!(orbit.length() > 1.0);
        assert!(near(of(&world, space, Some(Lock::Planet(0))), orbit));
        assert!(near(of(&world, home, Some(Lock::Planet(0))), Vec3::ZERO));
        assert!(near(of(&world, home, Some(Lock::Earth)), -orbit));
        assert!(near(of(&world, space, Some(Lock::Earth)), Vec3::ZERO));
        assert!(near(of(&world, space, None), Vec3::ZERO));
        // a still clock holds the planets
        let still = reference_velocity(
            &world,
            space,
            (clock.0, false),
            IVec2::ZERO,
            Some(Lock::Planet(0)),
        );
        assert_eq!(still, Some(Vec3::ZERO));
        // a ship hovering over the planet goes with it, seen from open space
        let mut other = Vehicle::from_blocks(
            [(
                IVec3::ZERO,
                BlockData::new(BlockId::Stone, BlockDirection::Front),
            )],
            VehiclePose::at(home),
        );
        other.velocity = Vec3::X;
        world.vehicles_mut().insert(VehicleId(3), other);
        let lock = Some(Lock::Vehicle(VehicleId(3)));
        assert!(near(of(&world, space, lock), orbit + Vec3::X));
        assert!(near(of(&world, home, lock), Vec3::X));
        let gone = Some(Lock::Vehicle(VehicleId(4)));
        assert!(reference_velocity(&world, space, clock, IVec2::ZERO, gone).is_none());
    }
}
