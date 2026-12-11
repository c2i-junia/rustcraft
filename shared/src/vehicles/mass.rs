//! How heavy a grid is, and how its mass is spread (`docs/rfcs/vehicles.md`, D6).
//!
//! Masses count blocks of water: a block of water weighs 1, a block of density `d` weighs `d`.
//! The server gives these to the physics (`server::vehicles::physics`), and the client's build
//! overlay draws the same centre of mass.

use bevy::math::{IVec3, Mat3, Vec3};

use crate::world::BlockData;

/// The mass of a grid, its centre of mass (in grid coordinates) and its inertia tensor about
/// that centre, in grid axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassReport {
    pub mass: f32,
    pub centre: Vec3,
    pub inertia: Mat3,
}

impl Default for MassReport {
    fn default() -> Self {
        Self {
            mass: 0.0,
            centre: Vec3::ZERO,
            inertia: Mat3::ZERO,
        }
    }
}

/// The mass of one block, in blocks of water.
pub fn block_mass(block: &BlockData) -> f32 {
    block.id.density()
}

/// The mass report of these blocks, each a unit cube of its density at its cell, with `ergol`
/// shared by their ergol tanks, each weighing its share on top (`ergol::mass_of`).
pub fn mass_report(blocks: impl IntoIterator<Item = (IVec3, BlockData)>, ergol: f32) -> MassReport {
    let blocks: Vec<(IVec3, BlockData)> = blocks.into_iter().collect();
    let tanks = blocks
        .iter()
        .filter(|(_, block)| super::ergol::is_tank(block.id))
        .count();
    let share = if tanks > 0 {
        super::ergol::mass_of(ergol) / tanks as f32
    } else {
        0.0
    };
    let blocks: Vec<(Vec3, f32)> = blocks
        .into_iter()
        .map(|(cell, block)| {
            let carried = if super::ergol::is_tank(block.id) {
                share
            } else {
                0.0
            };
            (
                cell.as_vec3() + Vec3::splat(0.5),
                block_mass(&block) + carried,
            )
        })
        .collect();
    let mass: f32 = blocks.iter().map(|(_, m)| m).sum();
    if mass <= 0.0 {
        return MassReport::default();
    }
    let centre = blocks.iter().map(|(at, m)| *at * *m).sum::<Vec3>() / mass;
    // A unit cube about its centre: m (1 + 1) / 12 on each axis; then the parallel axes.
    let mut inertia = Mat3::ZERO;
    for (at, m) in &blocks {
        let r = *at - centre;
        let own = Mat3::from_diagonal(Vec3::splat(m / 6.0));
        let shift = (Mat3::IDENTITY * r.length_squared() - outer(r, r)) * *m;
        inertia += own + shift;
    }
    MassReport {
        mass,
        centre,
        inertia,
    }
}

fn outer(a: Vec3, b: Vec3) -> Mat3 {
    Mat3::from_cols(a * b.x, a * b.y, a * b.z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{BlockDirection, BlockId};

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    #[test]
    fn wood_floats_and_stone_sinks() {
        assert!(block_mass(&block(BlockId::OakPlanks)) < 1.0);
        assert!(block_mass(&block(BlockId::Stone)) > 1.0);
    }

    #[test]
    fn the_centre_of_mass_leans_toward_the_heavy_end() {
        let report = mass_report(
            [
                (IVec3::new(0, 0, 0), block(BlockId::OakPlanks)),
                (IVec3::new(1, 0, 0), block(BlockId::OakPlanks)),
                (IVec3::new(2, 0, 0), block(BlockId::Stone)),
            ],
            0.0,
        );
        let middle = 1.5;
        assert!(report.centre.x > middle, "{report:?}");
        assert!((report.centre.y - 0.5).abs() < 1e-5);
    }

    #[test]
    fn a_long_grid_turns_harder_about_its_short_axes() {
        let row = (0..8).map(|x| (IVec3::new(x, 0, 0), block(BlockId::OakPlanks)));
        let report = mass_report(row, 0.0);
        let about_x = report.inertia.x_axis.x;
        let about_y = report.inertia.y_axis.y;
        assert!(about_y > about_x * 10.0, "{report:?}");
        // symmetric
        assert!((report.inertia.x_axis.y - report.inertia.y_axis.x).abs() < 1e-4);
    }
}
