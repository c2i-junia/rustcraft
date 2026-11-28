//! The Abyss's gameplay, as the pack's `gameplay.wasm`: `/locate abyss` finds the shaft.

use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

/// The Abyss's mod, which keeps nothing yet.
struct Abyss;

impl Gameplay for Abyss {
    fn init(reg: &mut Registry) -> Self {
        reg.locate_place("abyss");
        Self
    }

    /// The centre of the shaft, at the height of the surface block over its mouth. Worked out
    /// at each call: the ground the mod reads is the world's only once the server made its
    /// generator, after `init`.
    fn locate(&mut self, place: &str, _from: BlockPos) -> Option<BlockPos> {
        let site = common::site(terrain::seed(), terrain::surface_height);
        (place == "abyss").then_some(BlockPos {
            x: site.x,
            y: site.top,
            z: site.z,
        })
    }
}

rustcraft_modapi::gameplay!(Abyss);
