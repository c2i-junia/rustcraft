//! The Drizzle, the upper stratum, where the torches do not last: a torch, standing or on a
//! wall, goes out on its random tick there, and leaves its stick.

use common::{Site, Stratum};
use rustcraft_modapi::prelude::*;

/// The random tick of the torch at `pos`: in the Drizzle of `site`, it goes out, and drops a
/// stick. Elsewhere, nothing.
pub fn tick_torch(site: &Site, pos: BlockPos) {
    if common::stratum(site, pos.x, pos.y, pos.z) != Some(Stratum::Drizzle) {
        return;
    }
    if world::set_block(pos, AIR) {
        let at = Vec3 {
            x: pos.x as f32 + 0.5,
            y: pos.y as f32 + 0.5,
            z: pos.z as f32 + 0.5,
        };
        world::drop_item(item("stick"), 1, at);
    }
}
