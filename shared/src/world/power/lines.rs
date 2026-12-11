//! Lines of sight between electrical blocks: what an arc of a Tesla coil may cross. Lot 5 adds
//! the power lines.

use bevy::math::{bounding::Aabb3d, IVec3, Vec3};

use crate::world::ChunkMap;

/// How far a sight moves at each step, as a zipline's (`zipline::in_sight`).
const SIGHT_STEP: f32 = 0.1;

/// Whether nothing a player cannot walk through stands on the straight line from `from` to
/// `to`, but the cells `except` passes over: a zipline's sight (`zipline::in_sight`), between
/// any two points.
pub fn clear_path(world: &ChunkMap, from: Vec3, to: Vec3, except: impl Fn(IVec3) -> bool) -> bool {
    let steps = (from.distance(to) / SIGHT_STEP).ceil().max(1.0) as u32;
    (0..=steps).all(|step| {
        let point = from.lerp(to, step as f32 / steps as f32);
        let probe = Aabb3d::new(point, Vec3::splat(SIGHT_STEP / 2.0));
        !world.check_collision_box_except(&probe, &except)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockData, BlockDirection, BlockId};

    #[test]
    fn a_path_is_clear_over_air_and_cut_by_a_wall_but_not_by_a_cell_let_through() {
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(15));
        let (from, to) = (Vec3::new(0.5, 1.5, 0.5), Vec3::new(6.5, 1.5, 0.5));
        assert!(clear_path(&world, from, to, |_| false));
        let wall = IVec3::new(3, 1, 0);
        world.set_block(wall, BlockData::new(BlockId::Stone, BlockDirection::Front));
        assert!(!clear_path(&world, from, to, |_| false));
        assert!(clear_path(&world, from, to, |cell| cell == wall));
    }
}
