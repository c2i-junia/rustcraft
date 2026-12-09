//! The Abyss's worldgen, as the pack's `worldgen.wasm`: carves the shape of `common` into the
//! chunks of its region.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use common::{Box3, Cell, Column, Material, Palette, Pull, Shape};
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

/// The chunk columns whose columns (`common::chunk_columns`) an instance keeps: those of the
/// chunks it generated last. A column is worked out once for the 16 or so chunks stacked in
/// the region (its galleries, needles, rivers, traces and wall, where most of the time
/// of a chunk went) rather than once for each. The server asks for the nearest chunks first,
/// shell after shell, so that the chunks of a chunk column come a shell or more apart: the
/// columns of a shell are to be kept until the next, on each thread. A chunk column's columns
/// hold about 375 KiB of the instance's memory, which the server bounds (64 MiB for a worldgen
/// instance): 48 take 18 MiB, beside the 11 MiB of the shape (22 MiB while it is planned), and
/// found the columns of 3 chunks in 4 kept (of the 15 in 16 a cache of any size could) for a
/// player flying through the Abyss at render distance 31.
const KEPT_CHUNK_COLUMNS: usize = 48;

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

/// The columns of the chunk columns generated last (`KEPT_CHUNK_COLUMNS`), the last met at
/// the back. A column only remembers what its cells asked, so a chunk is the same whether its
/// columns are new or kept.
#[derive(Default)]
struct Columns(VecDeque<((i32, i32), Vec<Column<'static>>)>);

impl Columns {
    /// The columns of the chunk column `(cx, cz)`, worked out by `make` unless kept.
    fn of(
        &mut self,
        cx: i32,
        cz: i32,
        make: impl FnOnce() -> Vec<Column<'static>>,
    ) -> &[Column<'static>] {
        match self.0.iter().position(|(at, _)| *at == (cx, cz)) {
            Some(i) => {
                let kept = self.0.remove(i).expect("found above");
                self.0.push_back(kept);
            }
            None => {
                if self.0.len() >= KEPT_CHUNK_COLUMNS {
                    self.0.pop_front();
                }
                self.0.push_back(((cx, cz), make()));
            }
        }
        &self.0.back().expect("pushed above").1
    }
}

/// The shape of the world's abyss, the blocks it is made of, and the ground under it.
struct Abyss {
    /// Made once for the instance and kept for its life: the columns kept borrow it.
    shape: &'static Shape,
    palette: Palette,
    grounds: Grounds,
    columns: Columns,
}

impl Worldgen for Abyss {
    fn init() -> (Self, Vec<Region>) {
        let site = common::site(
            terrain::seed(),
            terrain::surface_height,
            terrain::sea_level(),
            &reserved(),
        );
        let shape: &'static Shape = Box::leak(Box::new(Shape::new(site, &terrain::surface_height)));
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
            travertine: block("abyss_travertine"),
            glowcap: block("abyss_glowcap"),
            reed: block("reed"),
            tall_grass: block("tall_grass"),
            fern: block("fern"),
            blossom: block("abyss_blossom"),
            gloomrock: block("gloomrock"),
            crystals: [
                "abyss_crystal_teal",
                "abyss_crystal_amber",
                "abyss_crystal_violet",
            ]
            .map(block),
            clusters: [
                "abyss_cluster_teal",
                "abyss_cluster_amber",
                "abyss_cluster_violet",
            ]
            .map(block),
            gravity_crystal: block("gravity_crystal"),
            umbral_log: block("abyss_umbral_log"),
            umbral_leaves: block("abyss_umbral_leaves"),
            underturf: block("abyss_underturf"),
            hanging_grass: block("abyss_hanging_grass"),
            hanging_fern: block("abyss_hanging_fern"),
            glowmoss: block("abyss_glowmoss"),
            lake_light: block("abyss_lake_light"),
            waymark: block("abyss_waymark"),
            soft: common::BlockSet::of(SOFT.map(block)),
            submerged: common::BlockSet::of(["kelp", "seagrass"].map(block)),
            canopy: common::BlockSet::of(CANOPY.map(block)),
        };
        let abyss = Self {
            shape,
            palette,
            grounds: Grounds::default(),
            columns: Columns::default(),
        };
        (abyss, regions)
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool {
        let shape = self.shape;
        if !common::chunk_in_regions(shape, [chunk.x, chunk.y, chunk.z]) {
            return false;
        }
        let grounds = &self.grounds;
        let columns = self.columns.of(chunk.x, chunk.z, || {
            let (x0, z0) = (chunk.x * 16, chunk.z * 16);
            grounds.with(chunk.x, chunk.z, |heights| {
                common::chunk_columns(shape, chunk.x, chunk.z, &|x, z| {
                    heights[((x - x0) * 16 + (z - z0)) as usize]
                })
            })
        });
        let mut levels = Vec::new();
        let changed = common::fill_chunk_from(columns, chunk.y, cells, &mut levels, &self.palette);
        for (index, level) in levels {
            cells.set_level(index, level);
        }
        // the gravity crystals of the deep face the blocks that hold them
        if changed && chunk.y * 16 < common::FLOOR_Y {
            let crystal = self.palette.gravity_crystal;
            for index in 0..CHUNK_CELLS {
                if cells[index] != crystal {
                    continue;
                }
                let (x, y, z) = (index / 256, index / 16 % 16, index % 16);
                if let Cell::Put(Material::GravityCrystal(pull)) =
                    columns[x * 16 + z].cell(chunk.y * 16 + y as i32)
                {
                    cells.set_facing(index, way(pull));
                }
            }
        }
        changed
    }

    /// The surface of the column once carved: none out of the region, where the pack lowers no
    /// column.
    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        let site = &self.shape.site;
        if (x - site.x).abs() > common::REACH || (z - site.z).abs() > common::REACH {
            return None;
        }
        let ground = self.grounds.at(x, z);
        common::column(self.shape, x, z, ground).surface(ground)
    }

    /// The zones of the Forêt renversée (docs/design/inverted-forest.md): la Fenêtre's column,
    /// where the gravity pulls away from its axis onto the hole's side (a jump down its middle
    /// lands on its side, never in the lake), then the cavern under la Dalle, where it pulls up,
    /// down to la Ligne de partage; the cavern's look and reach down to the lake, the Salle du Seuil's,
    /// between the caves' and the forest's, which reaches the forest through la Fenêtre, and the
    /// drowned caves' look.
    fn zones(&self) -> Vec<Zone> {
        // over the hall's dome, about 40 high
        const HALL_HIGH: i32 = 48;
        let site = &self.shape.site;
        let (wx, wz) = common::window_centre(site);
        let look = |light: u32, brightness: f32, above: u32, below: u32| ZoneLook {
            light,
            brightness,
            above,
            below,
        };
        vec![
            Zone {
                x: wx,
                z: wz,
                radius: common::WINDOW_RADIUS as u32,
                bottom: common::DIVIDE_Y,
                top: common::SLAB_TOP,
                gravity: Some(ZoneGravity::Outward),
                reach: false,
                look: None,
            },
            Zone {
                x: site.x,
                z: site.z,
                radius: common::CAVERN_RADIUS as u32,
                bottom: common::DIVIDE_Y,
                top: common::SLAB_TOP,
                gravity: Some(ZoneGravity::Pull(Way::Up)),
                reach: false,
                look: None,
            },
            Zone {
                x: site.x,
                z: site.z,
                radius: common::CAVERN_RADIUS as u32,
                bottom: common::DEEP_FLOOR_Y,
                top: common::SLAB_TOP,
                gravity: None,
                reach: true,
                look: Some(look(0x5AA878, 9.0, 0x10301E, 0xB4F2D2)),
            },
            Zone {
                x: wx,
                z: wz,
                radius: common::HALL_RADIUS as u32 + 2,
                bottom: common::SLAB_TOP + 1,
                top: common::SLAB_TOP + HALL_HIGH,
                gravity: None,
                reach: true,
                look: Some(look(0x5FB09A, 12.0, 0x0A2226, 0x7FD8B8)),
            },
            Zone {
                x: site.x,
                z: site.z,
                radius: common::REACH as u32,
                bottom: common::SLAB_TOP + 1,
                top: common::FLOOR_Y - 1,
                gravity: None,
                reach: false,
                look: Some(look(0x58B4B4, 12.0, 0x06222A, 0x06222A)),
            },
        ]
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

/// The modapi's way of a crystal's pull.
fn way(pull: Pull) -> Way {
    match pull {
        Pull::Down => Way::Down,
        Pull::Up => Way::Up,
        Pull::North => Way::North,
        Pull::South => Way::South,
        Pull::East => Way::East,
        Pull::West => Way::West,
    }
}

rustcraft_modapi::worldgen!(Abyss);
