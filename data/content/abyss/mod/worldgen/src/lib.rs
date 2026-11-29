//! The Abyss's worldgen, as the pack's `worldgen.wasm`: carves the shaft of `common` into the
//! chunks of its regions.

use common::{Palette, Site};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

/// The engine's blocks that are not ground, which the faces of the Rim leave as they are: its
/// logs, leaves and plants.
const SOFT: [&str; 30] = [
    "oak_log",
    "spruce_log",
    "jungle_log",
    "acacia_log",
    "willow_log",
    "oak_leaves",
    "spruce_leaves",
    "jungle_leaves",
    "acacia_leaves",
    "willow_leaves",
    "apple_leaves",
    "oak_sapling",
    "spruce_sapling",
    "jungle_sapling",
    "acacia_sapling",
    "willow_sapling",
    "apple_sapling",
    "tall_grass",
    "fern",
    "dandelion",
    "poppy",
    "heather",
    "reed",
    "mushroom",
    "vine",
    "cave_vine",
    "cocoa",
    "cactus",
    "berry_bush",
    "ripe_berry_bush",
];

/// The shaft of the world, and the blocks it is made of.
struct Abyss {
    site: Site,
    palette: Palette,
}

impl Worldgen for Abyss {
    fn init() -> (Self, Vec<Region>) {
        let site = common::site(
            terrain::seed(),
            terrain::surface_height,
            terrain::sea_level(),
            &[],
        );
        let regions = common::regions(&site)
            .iter()
            .map(|&([x0, y0, z0], [x1, y1, z1])| Region {
                min: BlockPos {
                    x: x0,
                    y: y0,
                    z: z0,
                },
                max: BlockPos {
                    x: x1,
                    y: y1,
                    z: z1,
                },
            })
            .collect();
        let palette = Palette {
            air: AIR,
            water: block("water"),
            lava: block("lava"),
            limestone: block("limestone"),
            turf: block("grass"),
            rootstone: block("abyss_rootstone"),
            root: block("abyss_root"),
            leaves: block("abyss_hanging_leaves"),
            liana: block("abyss_liana"),
            hanging_roots: block("abyss_hanging_roots"),
            amber: block("abyss_amber"),
            soft: SOFT.iter().map(|name| block(name)).collect(),
        };
        (Self { site, palette }, regions)
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        common::fill_chunk(
            &self.site,
            [chunk.x, chunk.y, chunk.z],
            cells,
            &self.palette,
        )
    }
}

rustcraft_modapi::worldgen!(Abyss);
