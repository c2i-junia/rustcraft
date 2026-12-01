//! The Abyss's worldgen, as the pack's `worldgen.wasm`: carves the shape of `common` into the
//! chunks of its region.

use std::cell::RefCell;
use std::collections::HashMap;

use common::{Box3, Palette, Shape};
use rustcraft_modapi::prelude::*;
use rustcraft_modapi::terrain;

/// The engine's blocks that are not ground, which the faces of the wall leave as they are: its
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

/// The engine's leaves and the vines that hang from them, which the lip prunes from the kept
/// columns near a carved one.
const CANOPY: [&str; 7] = [
    "oak_leaves",
    "spruce_leaves",
    "jungle_leaves",
    "acacia_leaves",
    "willow_leaves",
    "apple_leaves",
    "vine",
];

/// The birds that fly over the Veil.
const FLOCK: u16 = 60;

/// The chunk columns whose ground the cache holds at most: past them, it starts again empty.
const CACHED_COLUMNS: usize = 4096;

/// The engine's ground of the chunk columns met last, each the heights of its 16 by 16 columns,
/// indexed `x * 16 + z`: a chunk column's 16 chunks read it once. Only looked up, never
/// iterated, so its order is nothing to the chunks.
#[derive(Default)]
struct Grounds(RefCell<HashMap<(i32, i32), Heights>>);

/// The engine's ground of the 16 by 16 columns of a chunk column.
type Heights = Box<[i32; 256]>;

impl Grounds {
    /// Calls `f` with the ground of the chunk column `(cx, cz)`, read from the engine the first
    /// time.
    fn with<R>(&self, cx: i32, cz: i32, f: impl FnOnce(&[i32; 256]) -> R) -> R {
        let mut grounds = self.0.borrow_mut();
        if !grounds.contains_key(&(cx, cz)) {
            if grounds.len() >= CACHED_COLUMNS {
                grounds.clear();
            }
            let (x0, z0) = (cx * 16, cz * 16);
            let heights = std::array::from_fn(|i| {
                terrain::surface_height(x0 + i as i32 / 16, z0 + i as i32 % 16)
            });
            grounds.insert((cx, cz), Box::new(heights));
        }
        f(&grounds[&(cx, cz)])
    }

    /// The ground of the column `(x, z)`: the cache's when it holds its chunk column, else the
    /// engine's, read alone. The server asks `surface` every 8 blocks over the region at load,
    /// four columns a chunk column: reading the 256 of each would be 64 times the work.
    fn at(&self, x: i32, z: i32) -> i32 {
        let grounds = self.0.borrow();
        match grounds.get(&(x.div_euclid(16), z.div_euclid(16))) {
            Some(heights) => heights[(x.rem_euclid(16) * 16 + z.rem_euclid(16)) as usize],
            None => terrain::surface_height(x, z),
        }
    }
}

/// The shape of the world's abyss, the blocks it is made of, and the ground under it.
struct Abyss {
    shape: Shape,
    palette: Palette,
    grounds: Grounds,
}

impl Worldgen for Abyss {
    fn init() -> (Self, Vec<Region>) {
        let site = common::site(
            terrain::seed(),
            terrain::surface_height,
            terrain::sea_level(),
            &reserved(),
        );
        let shape = Shape::new(site, &terrain::surface_height);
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
            stones: [
                "limestone",
                "white_terracotta",
                "light_gray_terracotta",
                "orange_terracotta",
                "brown_terracotta",
                "slate",
            ]
            .map(block),
            moss: block("moss"),
            grass: block("grass"),
            dirt: block("dirt"),
            oak_leaves: block("oak_leaves"),
            rootstone: block("abyss_rootstone"),
            root: block("abyss_root"),
            leaves: block("abyss_hanging_leaves"),
            liana: block("abyss_liana"),
            hanging_roots: block("abyss_hanging_roots"),
            amber: block("abyss_amber"),
            cascade: block("abyss_cascade"),
            oak_log: block("oak_log"),
            jungle_log: block("jungle_log"),
            jungle_leaves: block("jungle_leaves"),
            hewn_stone: block("hewn_stone"),
            polished_basalt: block("polished_basalt"),
            basalt: block("basalt"),
            lantern: block("lantern"),
            glyph: block("abyss_glyph"),
            chain: block("abyss_chain"),
            bracket: block("abyss_bracket"),
            cliff_beard: block("abyss_cliff_beard"),
            plume: block("abyss_plume"),
            leaning_log: block("abyss_leaning_log"),
            leaning_leaves: block("abyss_leaning_leaves"),
            lantern_fruit: block("abyss_lantern_fruit_pod"),
            nest: block("abyss_nest"),
            wyvern_egg: block("abyss_wyvern_egg"),
            soft: common::BlockSet::of(SOFT.map(block)),
            submerged: common::BlockSet::of(["kelp", "seagrass"].map(block)),
            canopy: common::BlockSet::of(CANOPY.map(block)),
        };
        let abyss = Self {
            shape,
            palette,
            grounds: Grounds::default(),
        };
        (abyss, regions)
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let (x0, z0) = (chunk.x * 16, chunk.z * 16);
        self.grounds.with(chunk.x, chunk.z, |heights| {
            common::fill_chunk(
                &self.shape,
                [chunk.x, chunk.y, chunk.z],
                cells,
                &self.palette,
                &|x, z| heights[((x - x0) * 16 + (z - z0)) as usize],
            )
        })
    }

    /// The surface of the column once carved: none out of the region, where the pack lowers no
    /// column.
    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        let site = &self.shape.site;
        if (x - site.x).abs() > common::REACH || (z - site.z).abs() > common::REACH {
            return None;
        }
        let ground = self.grounds.at(x, z);
        common::column(&self.shape, x, z, ground).surface(ground)
    }

    /// The Veil: the sea of clouds the engine draws over the void, and the birds over it.
    fn veil(&self) -> Option<Veil> {
        Some(Veil {
            top: common::VEIL_TOP,
            bottom: common::VEIL_BOTTOM,
            flock: FLOCK,
        })
    }
}

/// The boxes the engine reserved, which the site keeps away from.
fn reserved() -> Vec<Box3> {
    terrain::reserved()
        .iter()
        .map(|r| ([r.min.x, r.min.y, r.min.z], [r.max.x, r.max.y, r.max.z]))
        .collect()
}

rustcraft_modapi::worldgen!(Abyss);
