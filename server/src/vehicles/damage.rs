//! Damage (`docs/rfcs/vehicles.md`, Damage): an impact harder than a vehicle's blocks tears
//! them off where it hit, and a grid cut in two parts becomes two vehicles.
//!
//! Rapier tells the contacts of a vehicle whose force passes a threshold, `IMPACT_G` times the
//! vehicle's weight (`ImpactCollector`). Each such contact names the cells of the grid it
//! touched; the blocks there whose hardness does not stand the impact break (`break_cells`).

use std::sync::Mutex;

use bevy::math::{IVec3, Vec3};
use rapier3d::prelude as r;
use shared::vehicles::{Vehicle, VehicleId};

use super::physics::from_r;

/// An impact below this many times the vehicle's weight breaks nothing: a landing, a bump.
pub const IMPACT_G: f32 = 20.0;
/// How many times its weight more an impact must be to break a block, per point of hardness.
const G_PER_HARDNESS: f32 = 10.0;
/// The most blocks one contact breaks in a step.
const MOST_BROKEN: usize = 3;

/// A contact of a step whose force passed its threshold: the two colliders, and for each the
/// points of the contact and the outward normal there, in the collider's frame.
pub struct Contact {
    pub colliders: [r::ColliderHandle; 2],
    pub points: [Vec<(Vec3, Vec3)>; 2],
    pub force: f32,
}

/// Collects the contacts of a step whose force passed the threshold of their colliders.
#[derive(Default)]
pub struct ImpactCollector(Mutex<Vec<Contact>>);

impl ImpactCollector {
    pub fn take(&self) -> Vec<Contact> {
        std::mem::take(&mut *self.0.lock().expect("not poisoned"))
    }
}

impl r::EventHandler for ImpactCollector {
    fn handle_collision_event(
        &self,
        _bodies: &r::RigidBodySet,
        _colliders: &r::ColliderSet,
        _event: r::CollisionEvent,
        _contact_pair: Option<&r::ContactPair>,
    ) {
    }

    fn handle_contact_force_event(
        &self,
        _dt: r::Real,
        _bodies: &r::RigidBodySet,
        _colliders: &r::ColliderSet,
        contact_pair: &r::ContactPair,
        total_force_magnitude: r::Real,
    ) {
        let r::PairContacts::Rigid(contacts) = &contact_pair.contacts else {
            return;
        };
        let mut points = [Vec::new(), Vec::new()];
        for manifold in &contacts.manifolds {
            // A point of a composite shape (the voxels of a grid, of a chunk) is given in the
            // frame of the subshape it touched
            let (pose1, pose2) = (manifold.subshape_pos1(), manifold.subshape_pos2());
            for point in &manifold.points {
                let p1 = pose1.map_or(point.local_p1, |pose| pose.transform_point(point.local_p1));
                let p2 = pose2.map_or(point.local_p2, |pose| pose.transform_point(point.local_p2));
                points[0].push((from_r(p1), from_r(manifold.local_n1)));
                points[1].push((from_r(p2), from_r(manifold.local_n2)));
            }
        }
        self.0.lock().expect("not poisoned").push(Contact {
            colliders: [contact_pair.collider1, contact_pair.collider2],
            points,
            force: total_force_magnitude,
        });
    }

    fn handle_soft_body_tear_event(
        &self,
        _soft_bodies: &r::SoftBodySet,
        _event: &r::SoftBodyTearEvent,
    ) {
    }
}

/// What a vehicle weighs on the ground, the unit of its impacts: a crash in the Void breaks
/// as one on the ground, though nothing weighs there.
fn weight(vehicle: &Vehicle) -> f32 {
    vehicle.mass().mass * shared::vehicles::standard_gravity()
}

/// The threshold of a vehicle's collider: `IMPACT_G` times its weight on the ground.
pub fn threshold(vehicle: &Vehicle) -> f32 {
    IMPACT_G * weight(vehicle)
}

/// The cells of a grid that the points of a contact touched: each point moved a little into the
/// collider, against its outward normal.
pub fn touched_cells(points: &[(Vec3, Vec3)]) -> Vec<IVec3> {
    let mut cells: Vec<IVec3> = points
        .iter()
        .map(|(point, normal)| (*point - *normal * 0.25).floor().as_ivec3())
        .collect();
    cells.sort_by_key(|cell| cell.to_array());
    cells.dedup();
    cells
}

/// Breaks the blocks of `vehicle` at `cells` that an impact of `force` does not stand: one whose
/// hardness is `h` breaks past `IMPACT_G + G_PER_HARDNESS * h` times the vehicle's weight; an
/// unbreakable block never. Returns the blocks broken, `MOST_BROKEN` at most.
pub fn break_cells(
    vehicle: &mut Vehicle,
    cells: &[IVec3],
    force: f32,
) -> Vec<(IVec3, shared::world::BlockData)> {
    let weight = weight(vehicle);
    if weight <= 0.0 {
        return Vec::new();
    }
    let severity = force / weight;
    let mut broken = Vec::new();
    for &cell in cells {
        if broken.len() >= MOST_BROKEN {
            break;
        }
        let Some(block) = vehicle.block(cell).copied() else {
            continue;
        };
        // None is unbreakable
        let breaks = block
            .id
            .get_hardness()
            .is_some_and(|hardness| severity > IMPACT_G + G_PER_HARDNESS * hardness);
        if breaks && vehicle.set_block(cell, None).unwrap_or(false) {
            broken.push((cell, block));
        }
    }
    broken
}

/// The vehicle a collider belongs to, by the user data of its body.
pub fn vehicle_of(world: &r::PhysicsWorld, collider: r::ColliderHandle) -> Option<VehicleId> {
    let body = world.colliders.get(collider)?.parent()?;
    // `physics::make_body` gives a vehicle's body its number plus one: the terrain's has none
    let data = world.bodies.get(body)?.user_data;
    (data != 0).then(|| VehicleId((data - 1) as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::vehicles::VehiclePose;
    use shared::world::{BlockData, BlockDirection, BlockId};

    #[test]
    fn a_contact_on_a_face_touches_the_cell_behind_it() {
        // the top face of the cell (2, 0, 3), its normal up
        let cells = touched_cells(&[
            (Vec3::new(2.5, 1.0, 3.5), Vec3::Y),
            (Vec3::new(2.9, 1.0, 3.1), Vec3::Y),
        ]);
        assert_eq!(cells, vec![IVec3::new(2, 0, 3)]);
    }

    #[test]
    fn a_hard_impact_breaks_soft_blocks_first_and_a_bump_breaks_none() {
        let mut vehicle = Vehicle::from_blocks(
            [
                (
                    IVec3::ZERO,
                    BlockData::new(BlockId::OakPlanks, BlockDirection::Front),
                ),
                (
                    IVec3::X,
                    BlockData::new(BlockId::Obsidian, BlockDirection::Front),
                ),
            ],
            VehiclePose::default(),
        );
        let weight = weight(&vehicle);
        let cells = [IVec3::ZERO, IVec3::X];
        assert!(
            break_cells(&mut vehicle, &cells, weight * 2.0).is_empty(),
            "a bump"
        );
        let planks = IMPACT_G + G_PER_HARDNESS * BlockId::OakPlanks.get_hardness().unwrap();
        let broken = break_cells(&mut vehicle, &cells, weight * (planks + 1.0));
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].0, IVec3::ZERO);
        assert!(vehicle.block(IVec3::X).is_some(), "obsidian stands it");
    }
}
