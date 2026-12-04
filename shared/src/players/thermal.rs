//! Thermals: the air rising above lava, fire, lit campfires and magma, which lifts a glider and
//! gives its wings their flaps back (`movement::rise_in_thermal`). A thermal is found from the
//! blocks alone, scanning down from the glider's feet, so that the client and the server find
//! the same one: walkers feel nothing, and nothing is scanned for them.

use bevy::prelude::*;

use super::constants::{THERMAL_FADE, THERMAL_SCAN_DEPTH};
use crate::world::{BlockId, ChunkMap};

/// How far above it the heat of `block` rises, in blocks: a lava pool's the highest, a fire's
/// and a campfire's less, magma's the least. `None` for a block that gives off no heat.
pub fn heat_reach(block: BlockId) -> Option<f32> {
    match block {
        BlockId::Lava => Some(32.0),
        BlockId::Fire | BlockId::Campfire => Some(24.0),
        BlockId::Magma => Some(16.0),
        _ => None,
    }
}

/// A thermal under a glider: how high above its source the feet are, and how far up its heat
/// rises.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thermal {
    pub height: f32,
    pub reach: f32,
}

impl Thermal {
    /// From 1, low over the source, to 0 at the top of its reach: full up to `THERMAL_FADE`
    /// blocks under the top, fading linearly above.
    pub fn strength(&self) -> f32 {
        ((self.reach - self.height) / THERMAL_FADE).clamp(0.0, 1.0)
    }
}

/// The strongest thermal under `feet`: down each column of the feet's and the eight around it,
/// at most `THERMAL_SCAN_DEPTH` blocks, the first block met gives off heat or blocks the air
/// that rises. Air and unloaded terrain let it through.
pub fn thermal_under(world_map: &ChunkMap, feet: Vec3) -> Option<Thermal> {
    let cell = feet.floor().as_ivec3();
    let mut strongest: Option<Thermal> = None;
    for dx in -1..=1 {
        for dz in -1..=1 {
            let found = (0..=THERMAL_SCAN_DEPTH).find_map(|depth| {
                let at = IVec3::new(cell.x + dx, cell.y - depth, cell.z + dz);
                world_map.get_block(at).map(|block| (at.y, block.id))
            });
            let Some((y, block)) = found else {
                continue;
            };
            let Some(reach) = heat_reach(block) else {
                continue;
            };
            let thermal = Thermal {
                height: (feet.y - (y + 1) as f32).max(0.0),
                reach,
            };
            if strongest.is_none_or(|best| thermal.strength() > best.strength()) {
                strongest = Some(thermal);
            }
        }
    }
    strongest.filter(|thermal| thermal.strength() > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pool of lava 9 by 9 whose top is at y = 64, the rest stone, open air above.
    fn lava_pool() -> ChunkMap {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-32, 48, -32), IVec3::new(31, 127, 31));
        world.fill_box(
            IVec3::new(-32, 60, -32),
            IVec3::new(31, 63, 31),
            BlockId::Stone,
        );
        world.fill_box(IVec3::new(-4, 60, -4), IVec3::new(4, 63, 4), BlockId::Lava);
        world
    }

    #[test]
    fn a_thermal_rises_over_lava_and_not_over_stone() {
        let world = lava_pool();
        let over_lava = thermal_under(&world, Vec3::new(0.5, 74.0, 0.5)).unwrap();
        assert_eq!(over_lava.height, 10.0);
        assert_eq!(over_lava.strength(), 1.0);
        assert_eq!(thermal_under(&world, Vec3::new(20.5, 74.0, 0.5)), None);
        // A column beside the pool feels it, two away does not
        assert!(thermal_under(&world, Vec3::new(5.5, 74.0, 0.5)).is_some());
        assert_eq!(thermal_under(&world, Vec3::new(6.5, 74.0, 0.5)), None);
        // Out of the scan, or under a roof, nothing
        assert_eq!(thermal_under(&world, Vec3::new(0.5, 97.5, 0.5)), None);
        let mut roofed = lava_pool();
        roofed.fill_box(IVec3::new(-6, 70, -6), IVec3::new(6, 70, 6), BlockId::Stone);
        assert_eq!(thermal_under(&roofed, Vec3::new(0.5, 74.0, 0.5)), None);
    }

    #[test]
    fn a_thermal_fades_with_the_height_and_by_its_source() {
        let world = lava_pool();
        let strength =
            |y: f32| thermal_under(&world, Vec3::new(0.5, y, 0.5)).map_or(0.0, |t| t.strength());
        assert_eq!(strength(70.0), 1.0);
        assert_eq!(strength(80.0), 1.0);
        assert!(strength(84.0) < 1.0 && strength(84.0) > strength(90.0));
        assert!(strength(90.0) > 0.0);
        assert_eq!(strength(96.0), 0.0);
        // A campfire's rises less high than lava's, magma's less still
        let height = 12.0;
        let of = |block| {
            Thermal {
                height,
                reach: heat_reach(block).unwrap(),
            }
            .strength()
        };
        assert!(of(BlockId::Lava) > of(BlockId::Campfire));
        assert!(of(BlockId::Campfire) > of(BlockId::Magma));
        assert_eq!(heat_reach(BlockId::Stone), None);
        assert_eq!(heat_reach(BlockId::UnlitCampfire), None);
    }
}
