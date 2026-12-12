use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use bevy::prelude::*;
use shared::{players::PLAYER_HEIGHT, world::*, CHUNK_SIZE};

use super::caves::{CaveMask, Caves, Noise3};
use crate::mods::WorldgenMods;
use jungle::{GIANT_MARGIN, GIANT_SINK, GIANT_STEP};
use shared::world::depths::{Underground, ROUGH_BEDROCK};

mod animals;
pub mod caverns;
pub mod dungeon;
mod islets;
mod jungle;
pub mod ocean;
mod ores;
mod structure;
mod trees;
pub mod village;

use dungeon::{DungeonKind, DungeonPlan, Lair};
use village::VillagePlan;

/// Largest horizontal distance between the column a structure is rooted in and any of its
/// blocks. It is set by the big tree: a branch starts at most 1 block from the trunk and is
/// at most 2 blocks long, and its tip carries one more leaf (`x + 1 + 2`). Generating a chunk
/// therefore looks at the columns of the chunk plus this margin on each side, and beyond it,
/// up to `GIANT_MARGIN`, at the giant trees only.
const STRUCTURE_MARGIN: i32 = 3;

/// Highest block of any structure above the surface of its column: the crown of a giant tree
/// (see `Decoration::height`). Only the chunks generated before their columns are known use it.
const STRUCTURE_HEIGHT: i32 = jungle::GIANT_HEIGHT;

// the chunks under the lowest surface less the sub-surface are made of rock alone: no ground
// of a biome, which lies under a land column, nor its bands, go as deep (`DEEPEST_GROUND`,
// `Bands::from` checked as they are read)
const _: () = assert!(SEA_LEVEL - DEEPEST_GROUND >= LOWEST_SURFACE);

// the shapes of trees of the content are checked against these bounds as they are read
const _: () = assert!(
    STRUCTURE_MARGIN >= shared::world::tree::TREE_REACH
        && STRUCTURE_HEIGHT >= shared::world::tree::TREE_HEIGHT
);

// Salts: each random decision of a column hashes `(seed, x, z, salt)` with its own salt.
const SALT_FLOWER_ROLL: u64 = 1;
const SALT_FLOWER_KIND: u64 = 2;
const SALT_TALL_GRASS_ROLL: u64 = 3;
const SALT_TREE_ROLL: u64 = 4;
const SALT_TRUNK_HEIGHT: u64 = 5;
const SALT_CACTUS_ROLL: u64 = 6;
const SALT_CACTUS_HEIGHT: u64 = 7;
const SALT_ROCK_LINE: u64 = 8;
const SALT_FERN_ROLL: u64 = 9;
const SALT_SPIKE_ROLL: u64 = 10;
const SALT_SPIKE_HEIGHT: u64 = 11;
const SALT_WILLOW_ROLL: u64 = 12;
const SALT_REED_ROLL: u64 = 13;
const SALT_PLANT_ROLL: u64 = 14;

/// Willows and reeds stand at most this high above the sea.
const WILLOW_REACH: i32 = 3;
const REED_REACH: i32 = 1;
const WILLOW_CHANCE: f32 = 0.01;
const REED_CHANCE: f32 = 0.06;
/// Heather grows on grass from this height.
const HEATHER_LINE: i32 = 80;
const HEATHER_CHANCE: f32 = 0.06;
const MUSHROOM_CHANCE: f32 = 0.006;
const BERRY_CHANCE: f32 = 0.004;
/// The rough bedrock and the edge of the gloomrock draw from these, by cell.
const SALT_BEDROCK: u64 = 0x3600;
const SALT_GLOOMROCK: u64 = 0x3601;
/// The gloomrock gives way to stone over this many layers, up to height 0.
const GLOOMROCK_EDGE: i32 = 3;

/// Each of the two branches of a big tree uses 4 consecutive salts from here.
const SALT_BRANCH: u64 = 0x100;
/// One salt per leaf of the 5x5x3 crown, from here.
const SALT_LEAF: u64 = 0x200;

/// The random decisions tied to a place of the world: a column `[x, z]`, or a chunk or a cell
/// `[x, y, z]`. Every value is a pure function of `(seed, coords, salt)`, so a place decides
/// the same thing whichever chunk asks.
struct PositionRandom<const N: usize> {
    seed: u32,
    coords: [i32; N],
}

/// The random decisions of one world column.
type ColumnRandom = PositionRandom<2>;

impl<const N: usize> PositionRandom<N> {
    /// Folds the seed, the coordinates and the salt into one 64-bit hash, one `splitmix64`
    /// round after each of them.
    fn bits(&self, salt: u64) -> u64 {
        let mut hash = splitmix64(self.seed as u64);
        for coord in self.coords {
            hash = splitmix64(hash ^ coord as u32 as u64);
        }
        splitmix64(hash ^ salt)
    }

    /// A number in `[0, 1)`.
    fn unit(&self, salt: u64) -> f32 {
        (self.bits(salt) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A number in `0..count`.
    fn below(&self, salt: u64, count: u64) -> i32 {
        ((self.bits(salt) >> 32) % count) as i32
    }

    /// -1 or 1 one time in four each, 0 the rest of the time.
    fn jitter(&self, salt: u64) -> i32 {
        match self.below(salt, 4) {
            0 => -1,
            3 => 1,
            _ => 0,
        }
    }
}

/// What can grow on a column, before it is expanded into blocks.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Decoration {
    Flower(BlockId),
    TallGrass,
    Tree,
    BigTree,
    Cactus,
    Fern,
    JungleTree,
    Bush,
    GiantTree,
    BounceMushroom,
    IceSpike,
    Willow,
    Acacia,
    Reed,
    /// A tree of a shape of the content: the `tree`th of the flora of its column's biome, as
    /// high as its shape's tallest (`TreeShape::height`), its trunk 2 wide if `wide`.
    Shape {
        tree: u8,
        height: i32,
        wide: bool,
    },
}

impl Decoration {
    /// The highest block the decoration may reach above the surface of its column.
    fn height(&self) -> i32 {
        match self {
            Decoration::Flower(_) | Decoration::TallGrass | Decoration::Fern | Decoration::Reed => {
                1
            }
            // a trunk of up to 5 logs, whose top holds the lowest of the 3 layers of the crown
            Decoration::Tree | Decoration::Willow | Decoration::Acacia => 7,
            // a 6-log trunk from the block above the surface, its leaves reaching 3 blocks above
            // the top of the trunk (`1 + 6 - 2 + 2 + 2`)
            Decoration::BigTree => 9,
            Decoration::Cactus => 3,
            // a log under a layer of leaves, a plus and one more leaf
            Decoration::Bush => 3,
            // a trunk of up to 9 logs under a plus of leaves
            Decoration::JungleTree => 10,
            // a stem of up to 5 under a cap of two layers
            Decoration::BounceMushroom => 7,
            Decoration::GiantTree => jungle::GIANT_HEIGHT,
            // a column of ice (see `ice_spike_blocks`)
            Decoration::IceSpike => ICE_SPIKE_HEIGHT,
            Decoration::Shape { height, .. } => *height,
        }
    }

    /// How far under the block above the surface of its column the decoration may reach: a
    /// sunk trunk.
    fn sunk(&self) -> i32 {
        match self {
            Decoration::GiantTree => GIANT_SINK,
            Decoration::Shape { wide: true, .. } => shared::world::tree::WIDE_TRUNK_SINK,
            _ => 0,
        }
    }
}

/// From this height the ground is bare stone, and from `SNOW_LINE` snow over stone: both lines
/// move up or down by up to `ROCK_LINE_JITTER` from one column to the next.
const STONE_LINE: i32 = 104;
const ROCK_LINE_JITTER: u64 = 3;
/// A mountain column higher than a neighbour by more than this is a rock face: bare stone,
/// even under the snow line.
const ROCK_FACE: i32 = 3;

/// What covers the ground under the water is chosen by a noise of patches this wide, which
/// leans from sand toward gravel then stone by `BED_DEPTH_BIAS` per block of water above it.
/// A bed sloping down by more than `BED_STEEP` blocks is bare stone.
const BED_PATCH_WAVELENGTH: f64 = 24.0;
const BED_DEPTH_BIAS: f64 = 0.03;
const BED_GRAVEL_BELOW: f64 = -0.1;
const BED_STONE_BELOW: f64 = -0.4;
/// Patches of clay lie in the sand of the shallows.
const BED_CLAY_ABOVE: f64 = 0.35;
const BED_STEEP: i32 = 2;
/// The salt of the bed patch noise, apart from those of the caves.
const SALT_BED_PATCHES: u64 = 0x200;

/// Which of the four columns of a giant tree's trunk a column is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum GiantTrunk {
    /// The column the giant is rooted on, the `-x -z` corner of its trunk.
    Root,
    /// One of the three others.
    Beside,
}

/// The part of a giant tree's trunk the column `(x, z)` holds, if any, given whether a giant
/// roots on a column.
fn giant_trunk(roots: impl Fn(i32, i32) -> bool, x: i32, z: i32) -> Option<GiantTrunk> {
    if roots(x, z) {
        Some(GiantTrunk::Root)
    } else if roots(x - 1, z) || roots(x, z - 1) || roots(x - 1, z - 1) {
        Some(GiantTrunk::Beside)
    } else {
        None
    }
}

/// Terrain of one world column: the noise is evaluated once per column and reused.
struct Column {
    x: i32,
    z: i32,
    height: i32,
    biome: BiomeId,
    /// The biomes of the world, which `biome` is one of.
    biomes: Arc<Biomes>,
    /// How far the column lies inside its biome (see `ColumnShape::depth_in_biome`).
    depth_in_biome: f32,
    surface: BlockId,
    sub_surface: BlockId,
    /// How many blocks of `sub_surface` lie under the surface.
    sub_depth: i32,
    /// Whether the strata of its biome lie under its sub-surface, and whether the bands of its
    /// biome stripe it (see `layered_block`).
    strata: bool,
    banded: bool,
    /// Whether it stands above a neighbour by more than `ROCK_FACE`.
    steep: bool,
    /// The highest cell of the column caves may carve.
    cave_ceiling: i32,
    /// The part of a giant tree's trunk the column holds, decided with the columns around.
    giant: Option<GiantTrunk>,
    /// Whether a village or a dungeon on the ground keeps the column clear: nothing grows on it
    /// (see `VillagePlan::covers`).
    village: bool,
}

impl Column {
    /// `drop` is how far the column stands above its lowest neighbour, and `bed_patch` the
    /// value there of the noise that picks what covers the ground under the water. The biome
    /// of `shape` is one of `biomes`.
    #[allow(clippy::too_many_arguments)]
    fn new(
        seed: u32,
        x: i32,
        z: i32,
        shape: ColumnShape,
        biomes: &Arc<Biomes>,
        drop: i32,
        bed_patch: f64,
        giant: Option<GiantTrunk>,
    ) -> Self {
        let random = PositionRandom {
            seed,
            coords: [x, z],
        };
        let cover = &biomes.get(shape.biome).ground;
        let ground = Ground {
            height: shape.height,
            cover,
            drop,
            bed_patch,
        };
        let blocks = ground_blocks(&ground, &random);
        let mut column = Column {
            x,
            z,
            height: shape.height,
            biome: shape.biome,
            biomes: biomes.clone(),
            depth_in_biome: shape.depth_in_biome,
            surface: blocks.surface,
            sub_surface: blocks.sub_surface,
            sub_depth: if blocks.own {
                cover.depth
            } else {
                SUB_SURFACE_DEPTH
            },
            strata: blocks.own && !cover.strata.is_empty(),
            banded: shape.height >= SEA_LEVEL && cover.bands.is_some(),
            steep: drop > ROCK_FACE,
            cave_ceiling: shape.height,
            giant,
            village: false,
        };
        column.cave_ceiling = cave_ceiling(&column, drop, &random);
        column
    }

    /// The column, kept clear by a village or a dungeon on the ground if `village`: nothing
    /// grows on it, and the caves stay `VILLAGE_ROOF` under its surface, under the streets and
    /// the foundations.
    fn in_village(mut self, village: bool) -> Self {
        if village {
            self.village = true;
            self.cave_ceiling = self.cave_ceiling.min(self.height - VILLAGE_ROOF);
        }
        self
    }

    /// The definition of the column's biome.
    fn def(&self) -> &BiomeDef {
        self.biomes.get(self.biome)
    }
}

/// Thickness of the rock kept between a cave and the water above it or beside it.
const CAVE_ROOF: i32 = 4;
/// Thickness of the ground kept above the caves under a village.
const VILLAGE_ROOF: i32 = 6;

/// The highest cell of `column` caves may carve: they stay `CAVE_ROOF` under the ground of the
/// column and of its neighbours where either holds water, so that no water touches a cave,
/// and they leave the ground under anything growing, under the foot of a giant's trunk on its
/// columns and of a sunk trunk on its root. Elsewhere they may open at the surface.
fn cave_ceiling(column: &Column, drop: i32, random: &ColumnRandom) -> i32 {
    let lowest = column.height - drop.max(0);
    if lowest < SEA_LEVEL {
        lowest - CAVE_ROOF
    } else if column.giant.is_some() {
        // the foot lies `GIANT_SINK - 1` under the root's surface, within `GIANT_STEP` of this one
        column.height - (GIANT_SINK - 1) - GIANT_STEP - 1
    } else {
        let decorations = column_decorations(column, random);
        match decorations.iter().map(Decoration::sunk).max() {
            // under a sunk trunk too
            Some(sunk) => column.height - 1 - sunk,
            None => column.height,
        }
    }
}

/// What the ground blocks of a column are chosen from.
struct Ground<'a> {
    height: i32,
    /// The ground of its biome.
    cover: &'a shared::world::Ground,
    /// How far the column stands above its lowest neighbour.
    drop: i32,
    bed_patch: f64,
}

/// The surface and sub-surface blocks of a column, and whether they are of its biome's own
/// ground, which its depth and its strata lie under.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GroundBlocks {
    surface: BlockId,
    sub_surface: BlockId,
    own: bool,
}

impl GroundBlocks {
    fn of((surface, sub_surface): (BlockId, BlockId)) -> Self {
        Self {
            surface,
            sub_surface,
            own: false,
        }
    }
}

/// The surface and sub-surface blocks of a column: those of its biome, except under the water,
/// where they are sand, gravel or stone (see [`bed_blocks`]), on the beach just above it, which
/// is sand (a frozen shore stays as it is), and high in the mountains, which are bare stone,
/// then snow over stone. Those of its biome are those of a patch where one lies (see
/// [`patch_roll`]), and of the slope on a steep face.
fn ground_blocks(ground: &Ground, random: &ColumnRandom) -> GroundBlocks {
    let Ground {
        height,
        cover,
        drop,
        ..
    } = *ground;
    let beach = height <= SEA_LEVEL + 1 && !cover.frozen;
    let jitter = random.below(SALT_ROCK_LINE, 2 * ROCK_LINE_JITTER + 1) - ROCK_LINE_JITTER as i32;
    let rock_face = height >= MOUNTAIN_FROM && drop > ROCK_FACE;
    if height < SEA_LEVEL {
        GroundBlocks::of(bed_blocks(ground))
    } else if beach {
        GroundBlocks::of((BlockId::Sand, BlockId::Sand))
    } else if height >= SNOW_LINE + jitter && !rock_face {
        GroundBlocks::of((BlockId::Snow, BlockId::Stone))
    } else if height >= STONE_LINE + jitter || rock_face {
        GroundBlocks::of((BlockId::Stone, BlockId::Stone))
    } else {
        let mut blocks = (cover.surface, cover.sub_surface);
        if !cover.patches.is_empty() {
            let roll = patch_roll(random, SALT_PATCH_ROLL);
            let mut share = 0.0;
            for patch in &cover.patches {
                share += patch.share;
                if roll < share {
                    blocks = (
                        patch.surface,
                        patch.sub_surface.unwrap_or(cover.sub_surface),
                    );
                    break;
                }
            }
        }
        if let Some(slope) = cover.slope.filter(|_| drop > ROCK_FACE) {
            blocks = (slope, slope);
        }
        GroundBlocks {
            own: true,
            ..GroundBlocks::of(blocks)
        }
    }
}

/// The patches of a ground (`Ground::patches`) are cells about this many columns wide, around
/// points scattered one per square of this side, their borders ragged by up to
/// `PATCH_RAGGED` columns.
const PATCH_CELL: i32 = 12;
const PATCH_RAGGED: u64 = 2;
const SALT_PATCH_RAGGED_X: u64 = 16;
const SALT_PATCH_RAGGED_Z: u64 = 17;
/// Drawn by the square of each point, as the column of its coordinates.
const SALT_PATCH_POINT_X: u64 = 0x3610;
const SALT_PATCH_POINT_Z: u64 = 0x3611;
const SALT_PATCH_ROLL: u64 = 0x3612;
/// The patches of the plants of a biome (`Flora::plants`) are those of the ground, each plant
/// rolling them from its own salt, two apart from here, the other one rolling the columns.
const SALT_PLANTS: u64 = 0x3620;

/// The roll in `[0, 1)`, from `salt`, of the patch of ground the column of `random` lies in:
/// that of the nearest point to it, moved a little to rag the borders. Every column of a patch
/// rolls the same, and the patches roll evenly, so that a ground in patches takes its share of
/// them.
fn patch_roll(random: &ColumnRandom, salt: u64) -> f32 {
    let [x, z] = random.coords;
    let ragged = |salt| random.below(salt, 2 * PATCH_RAGGED + 1) - PATCH_RAGGED as i32;
    let at = IVec2::new(
        x + ragged(SALT_PATCH_RAGGED_X),
        z + ragged(SALT_PATCH_RAGGED_Z),
    );
    let square = at.div_euclid(IVec2::splat(PATCH_CELL));
    let point_of = |square: IVec2| PositionRandom {
        seed: random.seed,
        coords: square.to_array(),
    };
    let mut nearest = (i32::MAX, square);
    for dz in -1..=1 {
        for dx in -1..=1 {
            let square = square + IVec2::new(dx, dz);
            let draw = point_of(square);
            let point = square * PATCH_CELL
                + IVec2::new(
                    draw.below(SALT_PATCH_POINT_X, PATCH_CELL as u64),
                    draw.below(SALT_PATCH_POINT_Z, PATCH_CELL as u64),
                );
            let distance = (point - at).length_squared();
            if distance < nearest.0 {
                nearest = (distance, square);
            }
        }
    }
    point_of(nearest.1).unit(salt)
}

/// The ground under the water: sand in the shallows, giving way to gravel and stone as the
/// water deepens, in patches, and bare stone where the bed is steep.
fn bed_blocks(ground: &Ground) -> (BlockId, BlockId) {
    let depth = SEA_LEVEL - ground.height;
    let score = ground.bed_patch - BED_DEPTH_BIAS * depth as f64;
    if ground.drop > BED_STEEP || score < BED_STONE_BELOW {
        (BlockId::Stone, BlockId::Stone)
    } else if score > BED_CLAY_ABOVE {
        (BlockId::Clay, BlockId::Clay)
    } else if score < BED_GRAVEL_BELOW {
        (BlockId::Gravel, BlockId::Gravel)
    } else {
        (BlockId::Sand, BlockId::Sand)
    }
}

/// The rock of the world of `seed` at `pos`, deep under any surface: the bedrock at the bottom,
/// rough over `ROUGH_BEDROCK` layers in a deep world, whose rock under height 0 is gloomrock,
/// mingled with stone over `GLOOMROCK_EDGE` layers; stone elsewhere. Under the bottom, nothing
/// but bedrock in a deep world, and stone in a shallow one, as it always was.
fn rock(seed: u32, underground: Underground, pos: IVec3) -> BlockId {
    let random = || PositionRandom {
        seed,
        coords: pos.to_array(),
    };
    match underground {
        _ if pos.y > 0 => BlockId::Stone,
        Underground::Shallow if pos.y == 0 => BlockId::Bedrock,
        Underground::Shallow => BlockId::Stone,
        Underground::Deep => {
            let above = pos.y - underground.bottom();
            if above < 0
                || above <= ROUGH_BEDROCK
                    && random().below(SALT_BEDROCK, ROUGH_BEDROCK as u64 + 1) >= above
            {
                BlockId::Bedrock
            } else if pos.y < -GLOOMROCK_EDGE + 1
                || pos.y < random().below(SALT_GLOOMROCK, GLOOMROCK_EDGE as u64 + 1) - 2
            {
                BlockId::Gloomrock
            } else {
                BlockId::Stone
            }
        }
    }
}

/// The rock every cell from `lowest` to `highest` holds, if they all hold the same (`rock`).
fn uniform_rock(underground: Underground, lowest: i32, highest: i32) -> Option<BlockId> {
    let bottom = underground.bottom();
    match underground {
        _ if lowest > 0 => Some(BlockId::Stone),
        Underground::Shallow => (highest < 0).then_some(BlockId::Stone),
        Underground::Deep if highest < bottom => Some(BlockId::Bedrock),
        Underground::Deep => (lowest > bottom + ROUGH_BEDROCK && highest < -GLOOMROCK_EDGE + 1)
            .then_some(BlockId::Gloomrock),
    }
}

/// The block at height `y` of a terrain column, or `None` above the surface and the sea, in
/// the world of `seed` and `underground`.
fn terrain_block(y: i32, column: &Column, seed: u32, underground: Underground) -> Option<BlockId> {
    let height = column.height;
    let layered = (column.strata || column.banded) && y <= height;
    if y > height && y > SEA_LEVEL {
        None
    } else if let Some(block) = layered.then(|| layered_block(y, column)).flatten() {
        Some(block)
    } else if y < height - column.sub_depth {
        Some(rock(seed, underground, IVec3::new(column.x, y, column.z)))
    } else if y < height {
        Some(column.sub_surface)
    } else if y == height {
        Some(column.surface)
    } else if y == SEA_LEVEL && column.def().ground.frozen {
        Some(BlockId::Ice)
    } else {
        Some(BlockId::Water)
    }
}

/// The block at height `y` of the ground of `column` its biome's strata or bands make, if
/// they make it: a band from its height up, under the surface, and at the surface of a steep
/// face; a stratum under the sub-surface of the biome's own ground.
fn layered_block(y: i32, column: &Column) -> Option<BlockId> {
    let ground = &column.def().ground;
    let band = ground.bands.as_ref().filter(|_| column.banded);
    if let Some(block) = band
        .filter(|_| y < column.height || column.steep)
        .and_then(|bands| bands.at(y))
    {
        return Some(block);
    }
    let mut top = column.height - column.sub_depth;
    if !column.strata || y >= top {
        return None;
    }
    for stratum in &ground.strata {
        if y >= top - stratum.depth {
            return Some(stratum.block);
        }
        top -= stratum.depth;
    }
    None
}

/// Which of two blocks claiming the same cell stays: the higher rank wins. Terrain (and any
/// block not listed) beats every decoration, a trunk or a cactus beats a pod of cocoa or a bounce
/// mushroom, which beat leaves, leaves beat tall grass and tall grass beats flowers. Equal ranks keep the
/// block placed first; columns are visited in world coordinate order, so that choice is the
/// same in every chunk. The logs the shapes of trees of the content name rank as those of oak
/// (`the_woods_of_the_tree_shapes_rank_as_logs_and_leaves`): a new wood adds its log here, and a
/// new plant its block; the leaves are those that drop a sapling.
fn precedence(block: BlockId) -> u8 {
    match block {
        BlockId::Dandelion
        | BlockId::Poppy
        | BlockId::Heather
        | BlockId::Mushroom
        | BlockId::Reed
        | BlockId::DeadBush
        | BlockId::Lavender
        | BlockId::LeafLitter
        | BlockId::RipeBerryBush => 1,
        BlockId::TallGrass | BlockId::Fern | BlockId::LargeFern | BlockId::Vine => 2,
        BlockId::Cocoa | BlockId::BounceMushroomCap | BlockId::BounceMushroomStem => 4,
        BlockId::OakLog
        | BlockId::JungleLog
        | BlockId::WillowLog
        | BlockId::AcaciaLog
        | BlockId::SpruceLog
        | BlockId::BirchLog
        | BlockId::DarkOakLog
        | BlockId::MapleLog
        | BlockId::LarchLog
        | BlockId::Cactus => 5,
        leaves if leaves.sapling().is_some() => 3,
        _ => 6,
    }
}

/// What a cell that a cave carves at height `y` holds: a lava source up to the lava level of
/// `underground`, air above.
fn carved_block(y: i32, underground: Underground) -> Option<BlockData> {
    (y <= underground.lava_level()).then(|| BlockData::new(BlockId::Lava, BlockDirection::Front))
}

/// Writes `block`, turned to `direction`, at a world position if it falls inside the chunk and
/// does not displace a block of higher or equal rank. `cells` are those of the chunk
/// (`Chunk::cells_mut`).
fn place(
    cells: &mut [Option<BlockData>],
    chunk_origin: IVec3,
    world_pos: IVec3,
    block: BlockId,
    direction: BlockDirection,
) {
    let Some(index) = Chunk::index(world_pos - chunk_origin) else {
        return;
    };
    let cell = &mut cells[index];
    let outranked = cell.is_some_and(|existing| precedence(existing.id) >= precedence(block));
    if !outranked {
        *cell = Some(BlockData::new(block, direction));
    }
}

/// Places a block of a structure as [`place`] does, but for a vine at or below the surface of
/// its column: as a chain of vines hangs straight down, it stops at its first cell of terrain,
/// and no vine hangs in the mouth of a cave. The columns of the cells inside the chunk, the only
/// ones placed, are all in `columns`.
fn place_structure_block(
    cells: &mut [Option<BlockData>],
    chunk_origin: IVec3,
    columns: &ChunkColumns,
    (pos, block, direction): (IVec3, BlockId, BlockDirection),
) {
    let local = pos - chunk_origin;
    if block == BlockId::Vine
        && Chunk::contains(local)
        && pos.y <= columns.at(local.x, local.z).height
    {
        return;
    }
    place(cells, chunk_origin, pos, block, direction);
}

fn random_of(seed: u32, column: &Column) -> ColumnRandom {
    PositionRandom {
        seed,
        coords: [column.x, column.z],
    }
}

/// Decides, from `(seed, x, z)` only, what is rooted on the column, but for the giant trees,
/// decided with the columns around (`Column::giant`). The four columns of a giant's trunk carry
/// the giant only.
fn column_decorations(column: &Column, random: &ColumnRandom) -> Vec<Decoration> {
    match column.giant {
        Some(GiantTrunk::Root) => return vec![Decoration::GiantTree],
        Some(GiantTrunk::Beside) => return Vec::new(),
        None => {}
    }
    let mut decorations = Vec::new();
    if column.village {
        return decorations;
    }
    if column.height <= SEA_LEVEL {
        return decorations;
    }
    let flora = &column.def().flora;
    let plant = flora.plants.iter().zip(0..).find(|(plant, index)| {
        let salt = SALT_PLANTS + 2 * index;
        plant.grows_on(column.surface)
            && random.unit(salt) < plant.chance
            && (plant.share >= 1.0 || patch_roll(random, salt + 1) < plant.share)
    });
    if let Some((plant, _)) = plant {
        decorations.push(Decoration::Flower(plant.block));
    }
    match column.surface {
        BlockId::Sand | BlockId::RedSand => {
            if random.unit(SALT_CACTUS_ROLL) < flora.cacti {
                decorations.push(Decoration::Cactus);
            } else if column.height <= SEA_LEVEL + REED_REACH
                && !column.def().ground.frozen
                && random.unit(SALT_REED_ROLL) < REED_CHANCE
            {
                decorations.push(Decoration::Reed);
            }
            return decorations;
        }
        BlockId::Snow if random.unit(SALT_SPIKE_ROLL) < flora.ice_spikes => {
            decorations.push(Decoration::IceSpike);
            return decorations;
        }
        // nothing else grows on stone or ice, nor on the snow over them
        BlockId::Snow if column.sub_surface.roots_plants() => {}
        ground if ground.roots_plants() => {}
        _ => return decorations,
    }

    let depth = column.depth_in_biome;
    if plant.is_none() {
        undergrowth(column, random, &mut decorations);
    }

    // the giant first, then each tree after the previous one
    let tree_roll = random.unit(SALT_TREE_ROLL);
    let mut chance = if flora.giant_trees {
        jungle::giant_chance(depth)
    } else {
        0.0
    };
    // below it, a candidate for a giant (see `jungle::giant_roots`) that none roots on
    if tree_roll >= chance {
        for (index, (tree, tree_chance)) in flora.trees.iter().enumerate() {
            chance += tree_chance.at(depth);
            if tree_roll < chance {
                decorations.push(match tree {
                    Tree::Oak => Decoration::Tree,
                    Tree::BigOak => Decoration::BigTree,
                    Tree::Jungle => Decoration::JungleTree,
                    Tree::Bush => Decoration::Bush,
                    Tree::Acacia => Decoration::Acacia,
                    Tree::BounceMushroom => Decoration::BounceMushroom,
                    Tree::Shape(shape) => Decoration::Shape {
                        tree: u8::try_from(index).expect("a flora of at most 256 trees"),
                        height: shape.height(),
                        wide: shape.wide,
                    },
                });
                return decorations;
            }
        }
        // where no other tree grows, near the water of a temperate land
        if column.height <= SEA_LEVEL + WILLOW_REACH
            && !column.def().ground.frozen
            && !column.def().has_tag(shared::world::biome::tags::HOT)
            && random.unit(SALT_WILLOW_ROLL) < WILLOW_CHANCE
        {
            decorations.push(Decoration::Willow);
        }
    }
    decorations
}

/// The flowers, the ferns and the grass of `column`, whose surface roots them, added to
/// `decorations`.
fn undergrowth(column: &Column, random: &ColumnRandom, decorations: &mut Vec<Decoration>) {
    let flora = &column.def().flora;
    let forest = column.def().has_tag(shared::world::biome::tags::FOREST);
    let hot = column.def().has_tag(shared::world::biome::tags::HOT);
    let plant_roll = random.unit(SALT_PLANT_ROLL);
    if column.height >= HEATHER_LINE && plant_roll < HEATHER_CHANCE {
        decorations.push(Decoration::Flower(BlockId::Heather));
    } else if forest && !hot && plant_roll > 1.0 - BERRY_CHANCE {
        decorations.push(Decoration::Flower(BlockId::RipeBerryBush));
    } else if forest && !hot && plant_roll < MUSHROOM_CHANCE {
        decorations.push(Decoration::Flower(BlockId::Mushroom));
    }

    if random.unit(SALT_FLOWER_ROLL) < flora.flowers {
        let flower = if random.unit(SALT_FLOWER_KIND) < 0.5 {
            BlockId::Dandelion
        } else {
            BlockId::Poppy
        };
        decorations.push(Decoration::Flower(flower));
    }

    // some biomes, such as the jungle, grow denser from their border to their heart
    let depth = column.depth_in_biome;
    if random.unit(SALT_FERN_ROLL) < flora.ferns.at(depth) {
        decorations.push(Decoration::Fern);
    } else if random.unit(SALT_TALL_GRASS_ROLL) < flora.tall_grass.at(depth) {
        decorations.push(Decoration::TallGrass);
    }
}

/// Blocks of structures in world coordinates, each with its direction: the front but for vines.
pub(super) type Blocks = Vec<(IVec3, BlockId, BlockDirection)>;

/// A 5x5 crown of leaves, 3 layers high starting at `bottom`: a diamond with a few extra
/// leaves jittered onto the edge of its two lower layers.
fn crown_blocks(bottom: IVec3, random: &ColumnRandom, blocks: &mut Blocks) {
    for layer in 0..3 {
        for offset_x in -2i32..=2 {
            for offset_z in -2i32..=2 {
                let distance = offset_x.abs() + offset_z.abs();
                let leaf_index = (layer * 5 + offset_x + 2) * 5 + offset_z + 2;
                let jittered = distance == 3 - layer
                    && layer < 2
                    && random.unit(SALT_LEAF + leaf_index as u64) < 0.2;
                if distance < 3 - layer || jittered {
                    let pos = bottom + IVec3::new(offset_x, layer, offset_z);
                    blocks.push((pos, BlockId::OakLeaves, BlockDirection::Front));
                }
            }
        }
    }
}

fn trunk_blocks(root: IVec3, trunk_height: i32, blocks: &mut Blocks) {
    for dy in 0..trunk_height {
        blocks.push((root + IVec3::Y * dy, BlockId::OakLog, BlockDirection::Front));
    }
}

fn tree_blocks(root: IVec3, random: &ColumnRandom, blocks: &mut Blocks) {
    let trunk_height = 3 + random.below(SALT_TRUNK_HEIGHT, 3); // 3 to 5
    trunk_blocks(root, trunk_height, blocks);
    crown_blocks(root + IVec3::Y * (trunk_height - 1), random, blocks);
}

fn big_tree_blocks(root: IVec3, random: &ColumnRandom, blocks: &mut Blocks) {
    let trunk_height = 4 + random.below(SALT_TRUNK_HEIGHT, 3); // 4 to 6
    let leaf_start_y = root.y + trunk_height - 2;

    for branch in 0..2u64 {
        let salt = SALT_BRANCH + branch * 4;
        let branch_x = root.x + random.jitter(salt);
        let branch_z = root.z + random.jitter(salt + 1);
        let branch_y = leaf_start_y - 1 - random.jitter(salt + 2);
        let length = 1 + random.below(salt + 3, 2);
        for x in branch_x..branch_x + length {
            blocks.push((
                IVec3::new(x, branch_y, branch_z + 1),
                BlockId::OakLeaves,
                BlockDirection::Front,
            ));
            blocks.push((
                IVec3::new(x, branch_y, branch_z - 1),
                BlockId::OakLeaves,
                BlockDirection::Front,
            ));
            blocks.push((
                IVec3::new(x, branch_y + 1, branch_z),
                BlockId::OakLeaves,
                BlockDirection::Front,
            ));
            blocks.push((
                IVec3::new(x, branch_y, branch_z),
                BlockId::OakLog,
                BlockDirection::Front,
            ));
        }
        let tip = IVec3::new(branch_x + length, branch_y, branch_z);
        blocks.push((tip, BlockId::OakLeaves, BlockDirection::Front));
    }

    trunk_blocks(root, trunk_height, blocks);

    // two flat rings of leaves around the top of the trunk, without their corners
    for layer in 0..2 {
        for offset_x in -2i32..=2 {
            for offset_z in -2i32..=2 {
                let is_axis = offset_x == 0 && offset_z == 0;
                let is_corner = offset_x.abs() == 2 && offset_z.abs() == 2;
                if !is_axis && !is_corner {
                    let pos =
                        IVec3::new(root.x + offset_x, leaf_start_y + layer, root.z + offset_z);
                    blocks.push((pos, BlockId::OakLeaves, BlockDirection::Front));
                }
            }
        }
    }
    crown_blocks(IVec3::new(root.x, leaf_start_y + 2, root.z), random, blocks);
}

/// The trees a sapling may grow into, rooted at `root`, each as its blocks, the first it has
/// room for being the one it grows: those of the shapes of the content whose leaves drop it, in
/// the order of the files, or the Classic tree of its wood when there is none.
pub(super) fn sapling_trees(sapling: BlockId, root: IVec3, seed: u32) -> Vec<Blocks> {
    let random = PositionRandom {
        seed,
        coords: [root.x, root.z],
    };
    let drops_it = |leaves: BlockId| {
        leaves
            .sapling()
            .is_some_and(|item| item.get_default_type() == ItemType::Block(sapling))
    };
    let shapes: Vec<Blocks> = shared::content::content()
        .trees
        .iter()
        .filter(|shape| drops_it(shape.leaves))
        .map(|shape| {
            let mut blocks = Blocks::new();
            trees::shape_blocks(shape, root, &random, &mut blocks);
            blocks
        })
        .collect();
    if !shapes.is_empty() {
        return shapes;
    }
    let mut blocks = Blocks::new();
    let wood = match sapling {
        BlockId::JungleSapling => {
            jungle::jungle_tree_blocks(root, &random, &mut blocks);
            return vec![blocks];
        }
        BlockId::AcaciaSapling => (BlockId::AcaciaLog, BlockId::AcaciaLeaves),
        BlockId::AppleSapling => (BlockId::OakLog, BlockId::AppleLeaves),
        _ => (BlockId::OakLog, BlockId::OakLeaves),
    };
    tree_of_wood(root, wood, &random, &mut blocks);
    vec![blocks]
}

/// An oak whose log and leaves are those of another wood.
fn tree_of_wood(
    root: IVec3,
    (log, leaves): (BlockId, BlockId),
    random: &ColumnRandom,
    blocks: &mut Blocks,
) {
    let mut oak = Blocks::new();
    tree_blocks(root, random, &mut oak);
    blocks.extend(oak.into_iter().map(|(pos, block, direction)| {
        let own = if block == BlockId::OakLog {
            log
        } else {
            leaves
        };
        (pos, own, direction)
    }));
}

/// The kinds of things `grown` grows, as the agents name them (`crate::agent`).
pub(crate) const GROWN: [&str; 12] = [
    "oak",
    "big_oak",
    "spruce",
    "willow",
    "acacia",
    "apple",
    "jungle",
    "giant_jungle",
    "bush",
    "bounce_mushroom",
    "cactus",
    "ice_spike",
];

/// Every block of the tree, bush or spike of `kind` (one of `GROWN`) that the generator grows
/// rooted at `root`, the cell above the ground; none for a kind it does not grow.
pub(crate) fn grown(
    kind: &str,
    root: IVec3,
    seed: u32,
) -> Option<Vec<(IVec3, BlockId, BlockDirection)>> {
    let decoration = match kind {
        "oak" => Decoration::Tree,
        "big_oak" => Decoration::BigTree,
        "willow" => Decoration::Willow,
        "acacia" => Decoration::Acacia,
        "jungle" => Decoration::JungleTree,
        "giant_jungle" => Decoration::GiantTree,
        "bush" => Decoration::Bush,
        "bounce_mushroom" => Decoration::BounceMushroom,
        "cactus" => Decoration::Cactus,
        "ice_spike" => Decoration::IceSpike,
        "spruce" => {
            return sapling_trees(BlockId::SpruceSapling, root, seed)
                .into_iter()
                .next()
        }
        "apple" => {
            return sapling_trees(BlockId::AppleSapling, root, seed)
                .into_iter()
                .next()
        }
        _ => return None,
    };
    let random = PositionRandom {
        seed,
        coords: [root.x, root.z],
    };
    let mut blocks = Blocks::new();
    // only the shapes of a biome read it, and none of these is one
    let biomes = Biomes::classic();
    decoration_blocks(decoration, &biomes.defs()[0], root, &random, &mut blocks);
    Some(blocks)
}

/// The highest an ice spike rises above the snow.
const ICE_SPIKE_HEIGHT: i32 = 10;

/// A spike of ice: a column of 4 to `ICE_SPIKE_HEIGHT` blocks. It keeps to its own column: ice
/// ranks as the ground, so that a wider spike would take cells of the ground of a higher
/// neighbour.
fn ice_spike_blocks(root: IVec3, random: &ColumnRandom, blocks: &mut Blocks) {
    let height = 4 + random.below(SALT_SPIKE_HEIGHT, (ICE_SPIKE_HEIGHT - 3) as u64);
    for dy in 0..height {
        blocks.push((root + IVec3::Y * dy, BlockId::Ice, BlockDirection::Front));
    }
}

fn cactus_blocks(root: IVec3, random: &ColumnRandom, blocks: &mut Blocks) {
    let cactus_height = 2 + random.below(SALT_CACTUS_HEIGHT, 2);
    for dy in 0..cactus_height {
        blocks.push((root + IVec3::Y * dy, BlockId::Cactus, BlockDirection::Front));
    }
}

/// Every block, in world coordinates, of everything rooted on the column. Chunk bounds and
/// ranks are applied later by [`place`].
#[cfg(test)]
fn column_blocks(seed: u32, column: &Column) -> Blocks {
    let random = random_of(seed, column);
    let root = IVec3::new(column.x, column.height + 1, column.z);
    let mut blocks = Vec::new();
    for decoration in column_decorations(column, &random) {
        decoration_blocks(decoration, column.def(), root, &random, &mut blocks);
    }
    blocks
}

/// Every block of `decoration`, rooted at `root`, the block above the surface of its column,
/// whose biome is `biome`.
fn decoration_blocks(
    decoration: Decoration,
    biome: &BiomeDef,
    root: IVec3,
    random: &ColumnRandom,
    blocks: &mut Blocks,
) {
    match decoration {
        Decoration::Flower(flower) => blocks.push((root, flower, BlockDirection::Front)),
        Decoration::TallGrass => blocks.push((root, BlockId::TallGrass, BlockDirection::Front)),
        Decoration::Tree => tree_blocks(root, random, blocks),
        Decoration::Willow => {
            let wood = (BlockId::WillowLog, BlockId::WillowLeaves);
            tree_of_wood(root, wood, random, blocks);
        }
        Decoration::Acacia => {
            let wood = (BlockId::AcaciaLog, BlockId::AcaciaLeaves);
            tree_of_wood(root, wood, random, blocks);
        }
        Decoration::Reed => blocks.push((root, BlockId::Reed, BlockDirection::Front)),
        Decoration::BigTree => big_tree_blocks(root, random, blocks),
        Decoration::Cactus => cactus_blocks(root, random, blocks),
        Decoration::Fern => blocks.push((root, BlockId::Fern, BlockDirection::Front)),
        Decoration::JungleTree => jungle::jungle_tree_blocks(root, random, blocks),
        Decoration::Bush => jungle::bush_blocks(root, random, blocks),
        Decoration::BounceMushroom => jungle::bounce_mushroom_blocks(root, random, blocks),
        Decoration::GiantTree => jungle::giant_tree_blocks(root, random, blocks),
        Decoration::IceSpike => ice_spike_blocks(root, random, blocks),
        Decoration::Shape { tree, .. } => match &biome.flora.trees[usize::from(tree)].0 {
            Tree::Shape(shape) => trees::shape_blocks(shape, root, random, blocks),
            other => unreachable!("{other:?} is no shape"),
        },
    }
}

/// The columns a chunk generated from the noise reads: those of the chunk and of the margin
/// around it, the same for every chunk of a column of chunks.
struct ChunkColumns {
    /// Indexed by `(dz + STRUCTURE_MARGIN) * MARGIN_SIDE + dx + STRUCTURE_MARGIN`.
    columns: Vec<Column>,
    /// What is rooted on each of `columns` (`column_decorations`), one after the other: those
    /// of the column of index `i` are `decorations[decoration_starts[i]..decoration_starts[i +
    /// 1]]`. Decided once here, for every chunk of the column of chunks.
    decorations: Vec<Decoration>,
    decoration_starts: Vec<u32>,
    /// The highest surface of the columns of the chunk.
    top: i32,
    /// The highest block of the ground of all of them or of anything rooted on them or in the
    /// ring.
    highest: i32,
    /// The giant trees rooted in the ring beyond the margin, up to `GIANT_MARGIN` columns from
    /// the chunk: the block above the surface of each root, in world coordinate order.
    ring_giants: Vec<IVec3>,
    /// The villages that change or keep clear a column of the chunk or of its margin.
    villages: Vec<Arc<VillagePlan>>,
    /// The dungeons on the ground that do, likewise: a ruin, a great structure.
    surface: Vec<Arc<DungeonPlan>>,
}

/// Columns along a side of `ChunkColumns`.
const MARGIN_SIDE: i32 = CHUNK_SIZE + 2 * STRUCTURE_MARGIN;

impl ChunkColumns {
    fn index(dx: i32, dz: i32) -> usize {
        ((dz + STRUCTURE_MARGIN) * MARGIN_SIDE + dx + STRUCTURE_MARGIN) as usize
    }

    fn at(&self, dx: i32, dz: i32) -> &Column {
        &self.columns[Self::index(dx, dz)]
    }

    /// What is rooted on the column `at(dx, dz)`.
    fn decorations_at(&self, dx: i32, dz: i32) -> &[Decoration] {
        let index = Self::index(dx, dz);
        let (start, end) = (
            self.decoration_starts[index],
            self.decoration_starts[index + 1],
        );
        &self.decorations[start as usize..end as usize]
    }
}

/// The highest block above the surface of a column that `decorations` rooted on it may reach.
fn tallest(decorations: &[Decoration]) -> i32 {
    decorations
        .iter()
        .map(Decoration::height)
        .max()
        .unwrap_or(0)
}

/// Columns of chunks whose `ChunkColumns` a generator keeps, twice over: a dozen chunks of
/// each column of chunks are generated from the noise, from tasks that each take a few, and
/// the columns of a large render distance are too many to keep them all.
const KEPT_CHUNK_COLUMNS: usize = 1024;

/// Values laid out once each, by key: the first task to ask for a key lays its value out, and
/// the others that ask for it meanwhile wait for that one rather than laying it out again. The
/// generation pool's tasks reach the same village or dungeon together, each for a chunk of it:
/// laying it out once per task multiplied the cost of a plan (tens to hundreds of milliseconds)
/// by the threads, and each of those chunks waited for the whole of it anyway.
pub(crate) struct OnceMap<K, V>(Mutex<HashMap<K, Arc<OnceLock<V>>>>);

impl<K, V> Default for OnceMap<K, V> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<K: std::hash::Hash + Eq, V: Clone> OnceMap<K, V> {
    /// The value of `key`, laid out by `make` unless it was or is being laid out.
    pub(crate) fn get_or_make(&self, key: K, make: impl FnOnce() -> V) -> V {
        let cell = self.0.lock().unwrap().entry(key).or_default().clone();
        cell.get_or_init(make).clone()
    }
}

/// The `ChunkColumns` used last: those of `recent`, and of `older` before it filled up.
#[derive(Default)]
struct ColumnsCache {
    recent: HashMap<IVec2, ColumnsCell>,
    older: HashMap<IVec2, ColumnsCell>,
}

/// The `ChunkColumns` of a column of chunks, computed by the first task that needs them, the
/// others waiting for it: a column's chunks, one above the other, are made together on the
/// threads of the generation pool.
type ColumnsCell = Arc<OnceLock<Arc<ChunkColumns>>>;

/// The shapes of the columns of a column of chunks, `CHUNK_SIZE` by `CHUNK_SIZE`, row by row
/// along x, as `TerrainNoises::column_shapes` gives them.
type ShapeTile = Arc<[ColumnShape]>;

/// The `ShapeTile`s of the columns of chunks whose `ChunkColumns` were computed last, as
/// `ColumnsCache`: the margin of a column of chunks is made of the edges of its neighbours,
/// which need not be computed again once those are.
#[derive(Default)]
struct ShapesCache {
    recent: HashMap<IVec2, ShapeTile>,
    older: HashMap<IVec2, ShapeTile>,
}

impl ShapesCache {
    fn get(&mut self, chunk_column: IVec2) -> Option<ShapeTile> {
        if let Some(tile) = self.recent.get(&chunk_column) {
            return Some(tile.clone());
        }
        let tile = self.older.remove(&chunk_column)?;
        self.insert(chunk_column, tile.clone());
        Some(tile)
    }

    fn insert(&mut self, chunk_column: IVec2, tile: ShapeTile) {
        if self.recent.len() >= KEPT_CHUNK_COLUMNS {
            self.older = std::mem::take(&mut self.recent);
        }
        self.recent.insert(chunk_column, tile);
    }
}

/// The columns of chunks around one, its own among them, by `(dx + 1) + 3 * (dz + 1)`.
type TilesAround = [Option<ShapeTile>; 9];

/// How the world being played is generated beyond its seed: its settings, saved with it, and
/// its biomes, those of the base game and of the mods. It stays the same while the server runs.
#[derive(Resource, Clone)]
pub struct WorldGeneration {
    pub settings: WorldGenSettings,
    pub biomes: Arc<Biomes>,
}

impl Default for WorldGeneration {
    fn default() -> Self {
        Self {
            settings: WorldGenSettings::default(),
            biomes: Biomes::of(WorldGenSettings::default().biomes),
        }
    }
}

impl WorldGeneration {
    /// The generation of a world saved with `settings`. Fails when they name a biome that is
    /// not among `biomes`, which a world made with a mod no longer loaded may do.
    pub fn new(settings: WorldGenSettings, biomes: Arc<Biomes>) -> Result<Self, String> {
        if let WorldPreset::SingleBiome(key) = &settings.preset {
            if biomes.id(key).is_none() {
                return Err(format!("the world is made of the unknown biome {key}"));
            }
        }
        Ok(Self { settings, biomes })
    }

    /// The generator of the world of `seed` made this way.
    pub fn generator(&self, seed: u32) -> WorldGenerator {
        WorldGenerator::with(seed, &self.settings, self.biomes.clone())
    }
}

/// Generates the chunks of one world. Its noises are built once, from the seed.
pub struct WorldGenerator {
    seed: u32,
    /// Shared with the mods, whose `terrain` reads them.
    terrain: Arc<TerrainNoises>,
    caves: Caves,
    bed_patches: Noise3,
    columns: Mutex<ColumnsCache>,
    shapes: Mutex<ShapesCache>,
    /// Whether the world has villages (`WorldGenSettings::villages`).
    villages: bool,
    /// The village of each region laid out so far, or `None` for a region without one.
    plans: OnceMap<IVec2, Option<Arc<VillagePlan>>>,
    /// Whether the world has dungeons (`WorldGenSettings::dungeons`).
    dungeons: bool,
    /// The dungeons of each kind and region laid out so far, as `plans`.
    dungeon_plans: OnceMap<(DungeonKind, IVec2), Option<Arc<DungeonPlan>>>,
    /// The regions kept from the great structures (`WorldGenSettings::great_structures`), or
    /// `None` in a world that has none.
    kept_from_great: Option<HashSet<IVec2>>,
    /// The lair of the Ember Mother, in a world that has dungeons.
    lair: Option<Lair>,
    /// How deep the world goes (`WorldGenSettings::deep`).
    underground: Underground,
    /// The biomes of the deep caves.
    caverns: caverns::Caverns,
    /// The plants, the reefs, the fish and the wrecks of the seas.
    seas: ocean::Seas,
    /// What the packs add to the chunks, after the engine made them.
    mods: Option<Arc<WorldgenMods>>,
    /// Whether the world is a `WorldPreset::Void`: the engine makes nothing, only the mods do.
    void: bool,
    /// The bodies of its sky, its islets (`WorldGenSettings::bodies`), which the server's
    /// `ChunkMap` holds too.
    bodies: Bodies,
}

impl WorldGenerator {
    /// The generator of a new default world, of the Atlas biomes.
    pub fn new(seed: u32) -> Self {
        let settings = WorldGenSettings::default();
        Self::with(seed, &settings, Biomes::of(settings.biomes))
    }

    /// The generator of the world of `seed` and `settings`, whose biomes are `biomes`.
    pub fn with(seed: u32, settings: &WorldGenSettings, biomes: Arc<Biomes>) -> Self {
        let terrain = Arc::new(TerrainNoises::with(seed, settings, biomes));
        let bodies = settings.bodies(seed, terrain.clone());
        let underground = settings.underground();
        let void = settings.preset == WorldPreset::Void;
        Self {
            seed,
            lair: (settings.dungeons && !void).then(|| Lair::new(seed, &terrain, underground)),
            terrain,
            caves: Caves::new(seed, underground),
            underground,
            bed_patches: Noise3::new(seed, SALT_BED_PATCHES, BED_PATCH_WAVELENGTH, 1.0),
            columns: Mutex::default(),
            shapes: Mutex::default(),
            villages: settings.villages && !void,
            plans: OnceMap::default(),
            dungeons: settings.dungeons && !void,
            dungeon_plans: OnceMap::default(),
            kept_from_great: settings
                .great_structures
                .as_ref()
                .map(|kept| kept.iter().map(|&[x, z]| IVec2::new(x, z)).collect()),
            caverns: caverns::Caverns::new(seed),
            seas: ocean::Seas::new(seed),
            mods: None,
            void,
            bodies,
        }
    }

    /// The generator whose chunks `mods` change once it made them (`WorldgenMods::apply`).
    pub fn with_mods(self, mods: Arc<WorldgenMods>) -> Self {
        Self {
            mods: Some(mods),
            ..self
        }
    }

    /// The biomes of the deep caves of the world.
    pub fn caverns(&self) -> &caverns::Caverns {
        &self.caverns
    }

    /// The wreck of `region`, if it holds one (`ocean::WRECK_REGION`).
    pub fn wreck(&self, region: IVec2) -> Option<Arc<ocean::Wreck>> {
        self.seas.wreck(&self.terrain, region)
    }

    /// How deep the world goes.
    pub fn underground(&self) -> Underground {
        self.underground
    }

    /// The lair of the Ember Mother, if the world has one.
    pub fn lair(&self) -> Option<&Lair> {
        self.lair.as_ref()
    }

    /// The village of `region`, if it holds one, from the cache or laid out.
    pub fn village(&self, region: IVec2) -> Option<Arc<VillagePlan>> {
        if !self.villages {
            return None;
        }
        self.plans.get_or_make(region, || {
            shared::perf_scope!("server.worldgen.village_plan");
            village::site(self.seed, &self.terrain, region)
                .map(|site| Arc::new(village::layout(self.seed, &self.terrain, site)))
        })
    }

    /// The villages that change or keep clear a column within `margin` of the columns from
    /// `min` to `max`, by region.
    fn villages_near(&self, min: IVec2, max: IVec2, margin: i32) -> Vec<Arc<VillagePlan>> {
        let (low, high) = (min - margin, max + margin);
        let (first, last) = (
            village::region_of(low.x, low.y),
            village::region_of(high.x, high.y),
        );
        let mut plans = Vec::new();
        for rx in first.x..=last.x {
            for rz in first.y..=last.y {
                if let Some(plan) = self.village(IVec2::new(rx, rz)) {
                    if plan.touches(min, max, margin) {
                        plans.push(plan);
                    }
                }
            }
        }
        plans
    }

    /// The dungeon of `kind` in `region`, if it holds one, from the cache or laid out.
    pub fn dungeon(&self, kind: DungeonKind, region: IVec2) -> Option<Arc<DungeonPlan>> {
        if !self.dungeons {
            return None;
        }
        self.dungeon_plans.get_or_make((kind, region), || {
            shared::perf_scope!("server.worldgen.dungeon_plan");
            let world = self.dungeon_world();
            self.dungeon_site(kind, region)
                .map(|site| Arc::new(dungeon::plan_at(&world, kind, site)))
        })
    }

    /// Where the dungeon of `kind` in `region` stands, without laying it out.
    pub fn has_dungeons(&self) -> bool {
        self.dungeons
    }

    /// A great structure is only in a region the world does not keep from them, and a region
    /// that holds one has no common dungeon.
    pub fn dungeon_site(&self, kind: DungeonKind, region: IVec2) -> Option<dungeon::Site> {
        if !self.dungeons {
            return None;
        }
        let world = self.dungeon_world();
        if kind.is_great() {
            let kept = self
                .kept_from_great
                .as_ref()
                .is_none_or(|kept| kept.contains(&region));
            if kept {
                return None;
            }
        } else if DungeonKind::GREAT
            .iter()
            .any(|&great| self.dungeon_site(great, region).is_some())
        {
            return None;
        }
        dungeon::site(&world, kind, region)
    }

    fn dungeon_world(&self) -> dungeon::World<'_> {
        dungeon::World {
            seed: self.seed,
            terrain: &self.terrain,
            caves: &self.caves,
            villages: self.villages,
            lair: self.lair.as_ref().map(|lair| lair.centre.xz()),
            underground: self.underground,
        }
    }

    /// The dungeons of `kinds` that change the chunk at `chunk_pos`. A dungeon stays inside its
    /// region, by more than `STRUCTURE_MARGIN`.
    fn dungeons_in<'a>(
        &'a self,
        kinds: &'a [DungeonKind],
        chunk_pos: IVec3,
    ) -> impl Iterator<Item = Arc<DungeonPlan>> + 'a {
        let origin = chunk_pos * CHUNK_SIZE;
        let region = dungeon::region_of(origin.x, origin.z);
        kinds
            .iter()
            .filter(move |kind| kind.heights_meet(origin.y, self.underground))
            .filter_map(move |&kind| self.dungeon(kind, region))
            .filter(move |plan| plan.touches(origin, origin + IVec3::splat(CHUNK_SIZE - 1)))
    }

    /// Whether a village or a dungeon on the ground keeps the column `(x, z)` clear.
    fn village_covers(&self, x: i32, z: i32) -> bool {
        self.village(village::region_of(x, z))
            .is_some_and(|plan| plan.covers(x, z))
            || DungeonKind::SURFACE.iter().any(|&kind| {
                self.dungeon(kind, dungeon::region_of(x, z))
                    .is_some_and(|plan| plan.covers(x, z))
            })
    }

    /// What the containers of the villages and the dungeons in the chunk at `chunk_pos` hold, by their
    /// position in the chunk.
    pub fn chunk_containers(&self, chunk_pos: IVec3) -> Vec<(IVec3, Container)> {
        let origin = chunk_pos.xz() * CHUNK_SIZE;
        let last = origin + IVec2::splat(CHUNK_SIZE - 1);
        self.villages_near(origin, last, 0)
            .iter()
            .flat_map(|plan| plan.chunk_containers(chunk_pos).collect::<Vec<_>>())
            .chain(
                self.dungeons_in(&DungeonKind::ALL, chunk_pos)
                    .flat_map(|plan| plan.chunk_containers(chunk_pos).collect::<Vec<_>>()),
            )
            .chain(
                self.seas
                    .wrecks_near(&self.terrain, chunk_pos.xz())
                    .iter()
                    .flat_map(|wreck| wreck.chunk_containers(chunk_pos).collect::<Vec<_>>()),
            )
            .collect()
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// What the packs add to the chunks, if any.
    pub fn mods(&self) -> Option<&Arc<WorldgenMods>> {
        self.mods.as_ref()
    }

    /// The noises the shape of the world comes from.
    pub fn terrain(&self) -> &Arc<TerrainNoises> {
        &self.terrain
    }

    /// Generates a chunk. It is a pure function of the seed and the position: terrain comes
    /// from the noise, and decorations are decided per world column, so a structure rooted in
    /// a neighbouring column is cut at the chunk border the same way whichever chunk is
    /// generated first. The worldgen mods, pure functions too, then change it.
    pub fn generate_chunk(&self, chunk_pos: IVec3) -> Chunk {
        shared::perf_scope!("server.worldgen.chunk");
        let mut chunk = self.engine_chunk(chunk_pos);
        if let Some(mods) = &self.mods {
            shared::perf_scope!("server.worldgen.mods");
            mods.apply(chunk_pos, &mut chunk);
        }
        chunk
    }

    /// The bodies of the world's sky: its islets.
    pub fn bodies(&self) -> &Bodies {
        &self.bodies
    }

    /// The chunk at `chunk_pos` as the engine makes it, before the mods: its ground, and the
    /// sky islets over it (`islets`).
    fn engine_chunk(&self, chunk_pos: IVec3) -> Chunk {
        let mut chunk = self.ground_chunk(chunk_pos);
        self.place_islets(&mut chunk, chunk_pos);
        chunk
    }

    /// Places the cells of the sky islet of the region of the chunk at `chunk_pos` that lie in
    /// it: nothing is looked up for the chunks out of the heights of the islets.
    fn place_islets(&self, chunk: &mut Chunk, chunk_pos: IVec3) {
        let Some(islets) = self.bodies.islets() else {
            return;
        };
        let origin = chunk_pos * CHUNK_SIZE;
        if !bodies::islet_cells_meet(origin.y, origin.y + CHUNK_SIZE - 1) {
            return;
        }
        // a region holds whole chunks: its side is a multiple of theirs
        if let Some(islet) = islets.islet(bodies::region_of(origin.x, origin.z)) {
            islets::place(&islet, chunk, chunk_pos);
        }
    }

    /// The chunk at `chunk_pos` as the engine makes its ground.
    fn ground_chunk(&self, chunk_pos: IVec3) -> Chunk {
        if self.void {
            return Chunk::new();
        }
        let chunk_origin = chunk_pos * CHUNK_SIZE;
        // Most chunks lie above everything or deep underground: they need no column noise
        if chunk_origin.y > (HIGHEST_SURFACE + STRUCTURE_HEIGHT).max(SEA_LEVEL) {
            return Chunk::new();
        }
        // Under the bottom of a deep world, the bedrock alone
        let top = chunk_origin.y + CHUNK_SIZE - 1;
        if let Some(BlockId::Bedrock) = uniform_rock(self.underground, chunk_origin.y, top) {
            return Chunk::filled(BlockData::new(BlockId::Bedrock, BlockDirection::Front));
        }
        // Below the sub-surface blocks of the lowest surface, which is also as low as the
        // caves are kept from the water, the ground is stone that only caves and ores change
        if chunk_origin.y + CHUNK_SIZE - 1 < LOWEST_SURFACE - CAVE_ROOF.max(4) {
            return self.underground_chunk(chunk_pos);
        }
        let columns = self.chunk_columns(chunk_pos.xz());
        // Above the ground, the sea and anything growing on them around
        if chunk_origin.y > columns.highest.max(SEA_LEVEL) {
            return Chunk::new();
        }
        self.generate_chunk_from_columns(chunk_pos, &columns)
    }

    /// The animals born with the chunk at `chunk_pos` when it is generated (`animals`): none in
    /// a column whose surface a pack lowered (`WorldgenMods::surface_at`).
    pub fn chunk_animals(&self, chunk_pos: IVec3) -> Vec<ServerMob> {
        let mut animals = self.engine_animals(chunk_pos);
        if let Some(mods) = &self.mods {
            animals.retain(|animal| {
                let column = animal.position.floor().as_ivec3();
                mods.surface_at(column.x, column.z).is_none()
            });
        }
        animals
    }

    /// The animals the engine has born with the chunk at `chunk_pos`.
    fn engine_animals(&self, chunk_pos: IVec3) -> Vec<ServerMob> {
        if self.void {
            return Vec::new();
        }
        let chunk_origin = chunk_pos * CHUNK_SIZE;
        // The creatures of the deep caves
        if chunk_origin.y + CHUNK_SIZE - 1 < LOWEST_SURFACE - CAVE_ROOF.max(4) {
            return self.caverns.chunk_creatures(
                self.seed,
                &self.caves,
                self.underground,
                chunk_pos,
            );
        }
        // Animals stand on the surface, which these chunks cannot hold
        if chunk_origin.y > HIGHEST_SURFACE || chunk_origin.y + CHUNK_SIZE - 1 < LOWEST_SURFACE {
            return Vec::new();
        }
        let columns = self.chunk_columns(chunk_pos.xz());
        let mut animals = animals::chunk_animals(self.seed, chunk_pos, &columns);
        animals.extend(self.seas.chunk_fish(chunk_pos, &columns));
        for plan in &columns.villages {
            animals.extend(plan.chunk_animals(chunk_pos));
        }
        animals
    }

    /// The herds the animals coming back to the column at `(x, z)` are drawn from
    /// (`mob::wildlife`): those of its biome, none on a village nor in a column whose surface a
    /// pack lowered.
    pub fn wild_herds_at(&self, x: i32, z: i32) -> Vec<Herd> {
        if self
            .mods
            .as_ref()
            .is_some_and(|mods| mods.surface_at(x, z).is_some())
        {
            return Vec::new();
        }
        let chunk = IVec2::new(x.div_euclid(CHUNK_SIZE), z.div_euclid(CHUNK_SIZE));
        let columns = self.chunk_columns(chunk);
        let column = columns.at(x.rem_euclid(CHUNK_SIZE), z.rem_euclid(CHUNK_SIZE));
        if column.village {
            return Vec::new();
        }
        column.def().herds.clone()
    }

    /// The `ChunkColumns` of the column of chunks `chunk_column`, from the cache or computed.
    fn chunk_columns(&self, chunk_column: IVec2) -> Arc<ChunkColumns> {
        let cell = {
            let mut cache = self.columns.lock().unwrap();
            if let Some(cell) = cache.recent.get(&chunk_column) {
                cell.clone()
            } else if let Some(cell) = cache.older.remove(&chunk_column) {
                cache.recent.insert(chunk_column, cell.clone());
                cell
            } else {
                if cache.recent.len() >= KEPT_CHUNK_COLUMNS {
                    cache.older = std::mem::take(&mut cache.recent);
                }
                let cell = ColumnsCell::default();
                cache.recent.insert(chunk_column, cell.clone());
                cell
            }
        };
        // computed out of the lock, once
        cell.get_or_init(|| Arc::new(self.compute_chunk_columns(chunk_column)))
            .clone()
    }

    fn compute_chunk_columns(&self, chunk_column: IVec2) -> ChunkColumns {
        shared::perf_scope!("server.worldgen.columns");
        let origin = chunk_column * CHUNK_SIZE;
        // The shapes of the columns, and of one more ring that tells the steepness of the
        // outermost ones
        let ring = STRUCTURE_MARGIN + 1;
        let side = CHUNK_SIZE + 2 * ring;
        let (shapes, tiles) = self.shapes_around(chunk_column, ring);
        let shape_at = |dx: i32, dz: i32| shapes[((dz + ring) * side + dx + ring) as usize];
        // The rare shapes the giants need beyond them come from the neighbours computed, or
        // from the noise
        let in_grid = |d: i32| (-ring..CHUNK_SIZE + ring).contains(&d);
        let shape_of = |x: i32, z: i32| {
            let (dx, dz) = (x - origin.x, z - origin.y);
            if in_grid(dx) && in_grid(dz) {
                return shape_at(dx, dz);
            }
            let (tx, tz) = (dx.div_euclid(CHUNK_SIZE), dz.div_euclid(CHUNK_SIZE));
            let tile = ((-1..=1).contains(&tx) && (-1..=1).contains(&tz))
                .then(|| tiles[(tx + 1 + 3 * (tz + 1)) as usize].as_ref())
                .flatten();
            match tile {
                Some(tile) => {
                    let (lx, lz) = (dx.rem_euclid(CHUNK_SIZE), dz.rem_euclid(CHUNK_SIZE));
                    tile[(lz * CHUNK_SIZE + lx) as usize]
                }
                None => self.terrain.column_shape(x, z),
            }
        };
        // Where the giants root, up to `GIANT_MARGIN` columns from the chunk
        let giant_side = CHUNK_SIZE + 2 * GIANT_MARGIN;
        let giant_roots: Vec<bool> = (0..giant_side * giant_side)
            .map(|i| {
                let (dx, dz) = (i % giant_side - GIANT_MARGIN, i / giant_side - GIANT_MARGIN);
                jungle::giant_roots(
                    self.seed,
                    origin.x + dx,
                    origin.y + dz,
                    self.terrain.biomes(),
                    &shape_of,
                )
            })
            .collect();
        let giant_at = |x: i32, z: i32| {
            let (dx, dz) = (x - origin.x + GIANT_MARGIN, z - origin.y + GIANT_MARGIN);
            giant_roots[(dz * giant_side + dx) as usize]
        };

        let villages = self.villages_near(
            origin,
            origin + IVec2::splat(CHUNK_SIZE - 1),
            STRUCTURE_MARGIN,
        );
        let surface: Vec<Arc<DungeonPlan>> = DungeonKind::SURFACE
            .iter()
            .filter_map(|&kind| self.dungeon(kind, dungeon::region_of(origin.x, origin.y)))
            .filter(|plan| {
                let margin = IVec2::splat(STRUCTURE_MARGIN);
                let last = origin + IVec2::splat(CHUNK_SIZE - 1);
                plan.min.xz().cmple(last + margin).all()
                    && plan.max.xz().cmpge(origin - margin).all()
            })
            .collect();
        let kept_clear = |x: i32, z: i32| {
            villages.iter().any(|plan| plan.covers(x, z))
                || surface.iter().any(|plan| plan.covers(x, z))
        };
        let mut columns = Vec::with_capacity((MARGIN_SIDE * MARGIN_SIDE) as usize);
        for dz in -STRUCTURE_MARGIN..CHUNK_SIZE + STRUCTURE_MARGIN {
            for dx in -STRUCTURE_MARGIN..CHUNK_SIZE + STRUCTURE_MARGIN {
                let shape = shape_at(dx, dz);
                let lowest = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .map(|(ox, oz)| shape_at(dx + ox, dz + oz).height)
                    .min()
                    .unwrap();
                let (x, z) = (origin.x + dx, origin.y + dz);
                columns.push(
                    Column::new(
                        self.seed,
                        x,
                        z,
                        shape,
                        self.terrain.biomes(),
                        shape.height - lowest,
                        self.bed_patch(x, z),
                        giant_trunk(giant_at, x, z),
                    )
                    .in_village(kept_clear(x, z)),
                );
            }
        }
        let in_margin = |d: i32| (-STRUCTURE_MARGIN..CHUNK_SIZE + STRUCTURE_MARGIN).contains(&d);
        let mut ring_giants = Vec::new();
        for dx in -GIANT_MARGIN..CHUNK_SIZE + GIANT_MARGIN {
            for dz in -GIANT_MARGIN..CHUNK_SIZE + GIANT_MARGIN {
                let (x, z) = (origin.x + dx, origin.y + dz);
                if !(in_margin(dx) && in_margin(dz)) && giant_at(x, z) {
                    ring_giants.push(IVec3::new(x, shape_of(x, z).height + 1, z));
                }
            }
        }
        let top = (0..CHUNK_SIZE)
            .flat_map(|dx| (0..CHUNK_SIZE).map(move |dz| (dx, dz)))
            .map(|(dx, dz)| shape_at(dx, dz).height)
            .max()
            .unwrap();
        let mut decorations = Vec::new();
        let mut decoration_starts = Vec::with_capacity(columns.len() + 1);
        for column in &columns {
            decoration_starts.push(decorations.len() as u32);
            decorations.extend(column_decorations(column, &random_of(self.seed, column)));
        }
        decoration_starts.push(decorations.len() as u32);
        let decorations_of = |index: usize| {
            &decorations[decoration_starts[index] as usize..decoration_starts[index + 1] as usize]
        };
        let highest = columns
            .iter()
            .enumerate()
            .map(|(index, column)| column.height + tallest(decorations_of(index)))
            .chain(
                ring_giants
                    .iter()
                    .map(|root| root.y - 1 + jungle::GIANT_HEIGHT),
            )
            .chain(villages.iter().map(|plan| plan.top))
            .chain(surface.iter().map(|plan| plan.max.y))
            .max()
            .unwrap();
        ChunkColumns {
            columns,
            decorations,
            decoration_starts,
            top,
            highest,
            ring_giants,
            villages,
            surface,
        }
    }

    /// The shapes of the columns of the column of chunks `chunk_column` and of the `ring`
    /// columns around it, `CHUNK_SIZE + 2 * ring` along each side, row by row along x; and the
    /// shapes of the columns of chunks around, its own among them, those known. Those of
    /// `chunk_column` are kept, and the edges of its neighbours whose shapes are kept are not
    /// computed again. `ring` is at most `CHUNK_SIZE`.
    fn shapes_around(&self, chunk_column: IVec2, ring: i32) -> (Vec<ColumnShape>, TilesAround) {
        let origin = chunk_column * CHUNK_SIZE;
        let side = CHUNK_SIZE + 2 * ring;
        let mut tiles = TilesAround::default();
        {
            let mut cache = self.shapes.lock().unwrap();
            for (i, tile) in tiles.iter_mut().enumerate() {
                let offset = IVec2::new(i as i32 % 3 - 1, i as i32 / 3 - 1);
                *tile = cache.get(chunk_column + offset);
            }
        }
        let shapes = if tiles.iter().all(Option::is_none) {
            // nothing around is known: all at once, which shares the climate of their corners
            self.terrain
                .column_shapes((origin.x - ring, origin.y - ring), side, side)
        } else {
            // along each axis, the ring before the column of chunks, its own, the ring after
            let parts = [(-ring, 0), (0, CHUNK_SIZE), (CHUNK_SIZE, CHUNK_SIZE + ring)];
            let mut shapes = Vec::with_capacity((side * side) as usize);
            for (tz, &(z0, z1)) in parts.iter().enumerate() {
                let tile = |tx: usize| tiles[tx + 3 * tz].as_ref();
                // the runs of unknown tiles of the row, each computed at once: its first column,
                // and its shapes, by the index of its run for each tile
                let mut runs: Vec<(i32, Vec<ColumnShape>)> = Vec::new();
                let mut run_of = [0; 3];
                let mut tx = 0;
                while tx < 3 {
                    if tile(tx).is_some() {
                        tx += 1;
                        continue;
                    }
                    let first = tx;
                    while tx < 3 && tile(tx).is_none() {
                        tx += 1;
                    }
                    let (x0, x1) = (parts[first].0, parts[tx - 1].1);
                    let run = self.terrain.column_shapes(
                        (origin.x + x0, origin.y + z0),
                        x1 - x0,
                        z1 - z0,
                    );
                    run_of[first..tx].fill(runs.len());
                    runs.push((x0, run));
                }
                for dz in z0..z1 {
                    for (tx, &(x0, x1)) in parts.iter().enumerate() {
                        match tile(tx) {
                            Some(tile) => {
                                let lz = dz - (tz as i32 - 1) * CHUNK_SIZE;
                                let row = (lz * CHUNK_SIZE) as usize;
                                let lx0 = x0 - (tx as i32 - 1) * CHUNK_SIZE;
                                let lx1 = x1 - (tx as i32 - 1) * CHUNK_SIZE;
                                shapes.extend_from_slice(
                                    &tile[row + lx0 as usize..row + lx1 as usize],
                                );
                            }
                            None => {
                                let (run_x0, run) = &runs[run_of[tx]];
                                let width = run.len() as i32 / (z1 - z0);
                                let row = ((dz - z0) * width) as usize;
                                shapes.extend_from_slice(
                                    &run[row + (x0 - run_x0) as usize
                                        ..row + (x1 - run_x0) as usize],
                                );
                            }
                        }
                    }
                }
            }
            shapes
        };
        if tiles[4].is_none() {
            let own: ShapeTile = (0..CHUNK_SIZE)
                .flat_map(|dz| {
                    let row = ((dz + ring) * side + ring) as usize;
                    shapes[row..row + CHUNK_SIZE as usize].iter().copied()
                })
                .collect();
            self.shapes
                .lock()
                .unwrap()
                .insert(chunk_column, own.clone());
            tiles[4] = Some(own);
        }
        (shapes, tiles)
    }

    /// A chunk below the lowest surface less the depth of the sub-surface blocks: the rock
    /// (`rock`), the caves and the ores.
    fn underground_chunk(&self, chunk_pos: IVec3) -> Chunk {
        shared::perf_scope!("server.worldgen.underground");
        let chunk_origin = chunk_pos * CHUNK_SIZE;
        let caves = self.caves.carve(chunk_origin);
        let uniform = uniform_rock(
            self.underground,
            chunk_origin.y,
            chunk_origin.y + CHUNK_SIZE - 1,
        );
        // held as a single cell while nothing else is in it
        let fill = uniform.unwrap_or(BlockId::Stone);
        let mut chunk = Chunk::filled(BlockData::new(fill, BlockDirection::Front));
        for y in 0..CHUNK_SIZE {
            let world_y = chunk_origin.y + y;
            // a layer of a single rock keeps the fill
            let layer = uniform.or_else(|| uniform_rock(self.underground, world_y, world_y));
            for z in 0..CHUNK_SIZE {
                for x in 0..CHUNK_SIZE {
                    let local = IVec3::new(x, y, z);
                    if caves.contains(local) {
                        match carved_block(world_y, self.underground) {
                            Some(block) => chunk.set(local, block),
                            None => {
                                chunk.remove(local);
                            }
                        }
                        continue;
                    }
                    let id = layer
                        .unwrap_or_else(|| rock(self.seed, self.underground, chunk_origin + local));
                    if id != fill {
                        chunk.set(local, BlockData::new(id, BlockDirection::Front));
                    }
                }
            }
        }
        ores::place_ores(self.seed, chunk_pos, &mut chunk, self.underground);
        self.caverns.decorate(
            self.seed,
            &self.caves,
            self.underground,
            chunk_pos,
            caves,
            &mut chunk,
        );
        // the great structures reach down here with their foundations and their pits
        for plan in self
            .dungeons_in(&DungeonKind::UNDERGROUND, chunk_pos)
            .chain(self.dungeons_in(&DungeonKind::GREAT, chunk_pos))
        {
            plan.place_blocks(&mut chunk, chunk_pos);
        }
        if let Some(lair) = &self.lair {
            lair.place_blocks(&mut chunk, chunk_pos);
        }
        chunk
    }

    /// `generate_chunk` for any chunk, from the noise of its columns.
    #[cfg(test)]
    fn generate_chunk_from_noise(&self, chunk_pos: IVec3) -> Chunk {
        self.generate_chunk_from_columns(chunk_pos, &self.compute_chunk_columns(chunk_pos.xz()))
    }

    /// `generate_chunk_from_noise`, from the columns the noise gives.
    fn generate_chunk_from_columns(&self, chunk_pos: IVec3, columns: &ChunkColumns) -> Chunk {
        shared::perf_scope!("server.worldgen.surface");
        let seed = self.seed;
        let chunk_origin = chunk_pos * CHUNK_SIZE;

        // written cell by cell through `cells_mut`, then packed once
        let mut chunk = Chunk::new();

        // only a chunk that holds ground above the floor of the caves may be carved
        let caves: Option<CaveMask> = (chunk_origin.y <= columns.top
            && chunk_origin.y + CHUNK_SIZE > self.underground.cave_floor())
        .then(|| self.caves.carve(chunk_origin));

        let chunk_range = 0..CHUNK_SIZE;
        let in_margin = |d: i32| (-STRUCTURE_MARGIN..CHUNK_SIZE + STRUCTURE_MARGIN).contains(&d);
        // the columns are visited in world coordinate order, the giants of the ring among them
        let reach = if columns.ring_giants.is_empty() {
            STRUCTURE_MARGIN
        } else {
            GIANT_MARGIN
        };
        for dx in -reach..CHUNK_SIZE + reach {
            for dz in -reach..CHUNK_SIZE + reach {
                if !(in_margin(dx) && in_margin(dz)) {
                    let (x, z) = (chunk_origin.x + dx, chunk_origin.z + dz);
                    let giant = columns.ring_giants.iter().find(|g| g.x == x && g.z == z);
                    // only a giant reaches the chunk from the ring, from its sunk trunk up
                    if let Some(&root) =
                        giant.filter(|root| root.y - GIANT_SINK < chunk_origin.y + CHUNK_SIZE)
                    {
                        let random = PositionRandom {
                            seed,
                            coords: [x, z],
                        };
                        let mut blocks = Vec::new();
                        jungle::giant_tree_blocks(root, &random, &mut blocks);
                        let cells = chunk.cells_mut();
                        for block in blocks {
                            place_structure_block(cells, chunk_origin, columns, block);
                        }
                    }
                    continue;
                }
                let column = columns.at(dx, dz);

                if chunk_range.contains(&dx) && chunk_range.contains(&dz) {
                    let cells = chunk.cells_mut();
                    for y in chunk_origin.y..chunk_origin.y + CHUNK_SIZE {
                        let local = IVec3::new(dx, y - chunk_origin.y, dz);
                        let carved = y <= column.cave_ceiling
                            && caves.as_ref().is_some_and(|caves| caves.contains(local));
                        if carved {
                            if let Some(block) = carved_block(y, self.underground) {
                                cells[Chunk::index(local).expect("in the chunk")] = Some(block);
                            }
                            continue;
                        }
                        if let Some(block) = terrain_block(y, column, seed, self.underground) {
                            place(
                                cells,
                                chunk_origin,
                                IVec3::new(column.x, y, column.z),
                                block,
                                BlockDirection::Front,
                            );
                        }
                    }
                    self.seas.decorate(&mut chunk, chunk_origin, column);
                }

                // decorations only grow upwards from the surface, but a giant's sunk trunk, and
                // no higher than their height
                let decorations = columns.decorations_at(dx, dz);
                let sunk = decorations.iter().map(Decoration::sunk).max().unwrap_or(0);
                if !decorations.is_empty()
                    && column.height + 1 - sunk < chunk_origin.y + CHUNK_SIZE
                    && column.height + tallest(decorations) >= chunk_origin.y
                {
                    let random = random_of(seed, column);
                    let root = IVec3::new(column.x, column.height + 1, column.z);
                    let mut blocks = Vec::new();
                    for &decoration in decorations {
                        decoration_blocks(decoration, column.def(), root, &random, &mut blocks);
                    }
                    let cells = chunk.cells_mut();
                    for block in blocks {
                        place_structure_block(cells, chunk_origin, columns, block);
                    }
                }
            }
        }
        chunk.pack();
        // the villages replace whatever stands where they are built
        for plan in &columns.villages {
            plan.place_blocks(&mut chunk, chunk_pos);
        }
        for wreck in self.seas.wrecks_near(&self.terrain, chunk_pos.xz()) {
            wreck.place_blocks(&mut chunk, chunk_pos);
        }
        ores::place_ores(seed, chunk_pos, &mut chunk, self.underground);
        // as `underground_chunk`, for a chunk of the deep caves made from its columns
        let mask = caves.unwrap_or_else(|| self.caves.carve(chunk_origin));
        self.caverns.decorate(
            seed,
            &self.caves,
            self.underground,
            chunk_pos,
            mask,
            &mut chunk,
        );
        for plan in self
            .dungeons_in(&DungeonKind::UNDERGROUND, chunk_pos)
            .chain(columns.surface.iter().cloned())
        {
            plan.place_blocks(&mut chunk, chunk_pos);
        }
        if let Some(lair) = &self.lair {
            lair.place_blocks(&mut chunk, chunk_pos);
        }
        chunk
    }
}

/// How far from the origin, in blocks, a new player's spawn is looked for: the origin may lie
/// far out at sea.
const SPAWN_SEARCH_RADIUS: i32 = 1024;

/// The spawn is looked for on one column every this many blocks along each axis: the corners of
/// the cells of the climate, which cost the least to read.
const SPAWN_SEARCH_STEP: i32 = 4;

/// The tags of the biomes no player spawns in: the cold, the water, the heights, and those that
/// say so.
const NO_SPAWN_TAGS: [&str; 5] = [
    tags::SNOWY,
    tags::OCEAN,
    tags::RIVER,
    tags::MOUNTAIN,
    tags::HARSH,
];

/// How deep inside its biome a spawn is, at least (see `ColumnShape::depth_in_biome`): away from
/// the border, where the columns of the next biome mingle.
const SPAWN_DEPTH: f32 = 0.5;

/// How many columns around the spawn, on each side, are as high as it, with nothing growing:
/// a new player can look at the ground ahead and build on it at once.
const SPAWN_CLEARING: i32 = 2;

/// Room left under the feet of a player who spawns, so that its box is clear of the block.
const SPAWN_GAP: f32 = 0.01;

/// Where the players of a world of `seed` made by `generation` spawn and respawn (see
/// [`WorldGenerator::spawn_position`]). It depends on these alone, so that it stays where it
/// was however the world is built over.
pub fn spawn_position(seed: u32, generation: &WorldGeneration) -> Vec3 {
    generation.generator(seed).spawn_position()
}

/// The height of the block a new player stands on in a `WorldPreset::Void`, over the origin: a
/// worldgen mod puts the ground of its spawn there, its gameplay mod moves the players
/// elsewhere if it likes.
pub const VOID_SPAWN_HEIGHT: i32 = 64;

/// The position of a player standing on the surface of the column `(x, z)` at `height`: the
/// middle of its body.
pub(crate) fn standing_on(x: i32, height: i32, z: i32) -> Vec3 {
    Vec3::new(
        x as f32 + 0.5,
        height as f32 + 1.0 + PLAYER_HEIGHT / 2.0 + SPAWN_GAP,
        z as f32 + 0.5,
    )
}

impl WorldGenerator {
    /// Where a new player appears: above the column nearest to the origin, among one every
    /// `SPAWN_SEARCH_STEP` blocks, that is dry, below the mountains, deep inside a biome of
    /// none of `NO_SPAWN_TAGS`, and free of anything growing on it or on the columns around it.
    pub fn spawn_position(&self) -> Vec3 {
        // over the origin, where the maps of the mods put their spawn (`VOID_SPAWN_HEIGHT`)
        if self.void {
            return standing_on(0, VOID_SPAWN_HEIGHT, 0);
        }
        // square rings around the origin, the nearest first
        for ring in 0..=SPAWN_SEARCH_RADIUS / SPAWN_SEARCH_STEP {
            for i in -ring..=ring {
                let cells = [(i, -ring), (i, ring), (-ring, i), (ring, i)];
                for (x, z) in cells.map(|(x, z)| (x * SPAWN_SEARCH_STEP, z * SPAWN_SEARCH_STEP)) {
                    if let Some(height) = self.spawn_height(x, z) {
                        return standing_on(x, height, z);
                    }
                }
            }
        }
        let height = self.terrain.column_shape(0, 0).height.max(SEA_LEVEL);
        standing_on(0, height, 0)
    }

    /// The height of the column `(x, z)` if a player may spawn on it: it is dry, below the
    /// mountains, `SPAWN_DEPTH` inside a biome of none of `NO_SPAWN_TAGS`, nothing grows on it
    /// or on the columns within `SPAWN_CLEARING`, which are as high, and no tree within
    /// `STRUCTURE_MARGIN` columns may spread its crown over it.
    fn spawn_height(&self, x: i32, z: i32) -> Option<i32> {
        let shape = self.terrain.column_shape(x, z);
        if shape.height <= SEA_LEVEL + 1 || shape.height >= MOUNTAIN_FROM {
            return None;
        }
        let biome = self.terrain.biomes().get(shape.biome);
        if shape.depth_in_biome < SPAWN_DEPTH || NO_SPAWN_TAGS.iter().any(|tag| biome.has_tag(tag))
        {
            return None;
        }
        let clearing = -SPAWN_CLEARING..=SPAWN_CLEARING;
        for (dx, dz) in clearing
            .clone()
            .flat_map(|dx| clearing.clone().map(move |dz| (dx, dz)))
        {
            let column = self.column(x + dx, z + dz);
            let decorations = column_decorations(&column, &random_of(self.seed, &column));
            let grown = !decorations.is_empty() || column.giant.is_some() || column.village;
            if grown || column.height != shape.height {
                return None;
            }
        }
        let margin = -STRUCTURE_MARGIN..=STRUCTURE_MARGIN;
        for (dx, dz) in margin
            .clone()
            .flat_map(|dx| margin.clone().map(move |dz| (dx, dz)))
        {
            let column = self.column(x + dx, z + dz);
            let decorations = column_decorations(&column, &random_of(self.seed, &column));
            // anything taller than a plant may reach over its neighbours
            if decorations.iter().any(|d| d.height() > 1) {
                return None;
            }
        }
        Some(shape.height)
    }

    /// Whether a giant tree roots on the column `(x, z)` (see `jungle::giant_roots`).
    fn giant_roots(&self, x: i32, z: i32) -> bool {
        jungle::giant_roots(self.seed, x, z, self.terrain.biomes(), &|x, z| {
            self.terrain.column_shape(x, z)
        })
    }

    /// The column `(x, z)`, its steepness read from the shapes of its four neighbours.
    fn column(&self, x: i32, z: i32) -> Column {
        let shape = self.terrain.column_shape(x, z);
        let lowest = [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .map(|(dx, dz)| self.terrain.column_shape(x + dx, z + dz).height)
            .min()
            .unwrap();
        Column::new(
            self.seed,
            x,
            z,
            shape,
            self.terrain.biomes(),
            shape.height - lowest,
            self.bed_patch(x, z),
            giant_trunk(|x, z| self.giant_roots(x, z), x, z),
        )
        .in_village(self.village_covers(x, z))
    }

    fn bed_patch(&self, x: i32, z: i32) -> f64 {
        self.bed_patches.get(IVec3::new(x, 0, z))
    }
}

/// Generates one chunk of the world of `seed`, building its noises for it alone: a caller that
/// generates many chunks keeps a [`WorldGenerator`] instead.
pub fn generate_chunk(chunk_pos: IVec3, seed: u32) -> Chunk {
    WorldGenerator::new(seed).generate_chunk(chunk_pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::ops::Range;

    /// Whether `block` is part of the ground, not water nor something growing on it.
    fn is_ground(block: BlockId) -> bool {
        !matches!(block, BlockId::Water) && precedence(block) == precedence(BlockId::Stone)
    }

    /// The generator of the world of `seed` of the Classic biomes, which the tests that name
    /// them read.
    fn classic_generator(seed: u32) -> WorldGenerator {
        let settings = WorldGenSettings {
            biomes: shared::world::BiomeSet::Classic,
            ..Default::default()
        };
        WorldGenerator::with(seed, &settings, Biomes::classic())
    }

    /// Height, biome and surface block of a world column of the Classic biomes, read back from
    /// the generated chunks.
    fn probe(seed: u32, x: i32, z: i32) -> (i32, BiomeId, BlockId) {
        let generator = classic_generator(seed);
        let biome = generator.terrain().column_shape(x, z).biome;
        let local = IVec3::new(x.rem_euclid(CHUNK_SIZE), 0, z.rem_euclid(CHUNK_SIZE));
        let mut surface = (-1, BlockId::Debug);
        for cy in 0..12 {
            let chunk_pos = IVec3::new(x.div_euclid(CHUNK_SIZE), cy, z.div_euclid(CHUNK_SIZE));
            let chunk = generator.generate_chunk(chunk_pos);
            for dy in 0..CHUNK_SIZE {
                match chunk.get(local.with_y(dy)).map(|b| b.id) {
                    Some(block) if is_ground(block) => surface = (cy * CHUNK_SIZE + dy, block),
                    _ => {}
                }
            }
        }
        (surface.0, biome, surface.1)
    }

    /// The probe pack's worldgen says it lowered the columns of `x` and `z` in `0..16`
    /// (`fixtures/packs/probe`): no animal is born there, and no herd comes back.
    #[test]
    fn no_animal_is_born_nor_comes_back_where_a_pack_lowered_the_surface() {
        use crate::mods::{testing::fixture, ModLimits, Runtime, WorldgenMods};
        let runtime = Runtime::new().unwrap();
        let packs = [("probe".to_string(), fixture("probe", "worldgen.wasm"))];
        let lowered = |at: Vec3| (0.0..16.0).contains(&at.x) && (0.0..16.0).contains(&at.z);
        // a seed whose engine has animals born in the lowered chunk column
        let (seed, chunk) = (0..500)
            .find_map(|seed| {
                let plain = WorldGenerator::new(seed);
                (0..8)
                    .map(|y| IVec3::new(0, y, 0))
                    .find(|&chunk| {
                        plain
                            .chunk_animals(chunk)
                            .iter()
                            .any(|m| lowered(m.position))
                    })
                    .map(|chunk| (seed, chunk))
            })
            .expect("a seed with animals at the origin");
        let plain = WorldGenerator::new(seed);
        let (mods, notices) = WorldgenMods::load(
            &runtime,
            &packs,
            plain.terrain().clone(),
            seed,
            plain.underground().bottom(),
            Vec::new(),
            &ModLimits::default(),
        );
        assert!(notices.is_empty(), "{notices:?}");
        assert_eq!(mods.surface_at(4, 12), Some(-100));
        let modded = WorldGenerator::new(seed).with_mods(mods);

        let born = modded.chunk_animals(chunk);
        assert!(!born.iter().any(|m| lowered(m.position)), "{born:?}");
        let first = plain.chunk_animals(chunk);
        let animal = first.iter().find(|m| lowered(m.position)).unwrap();
        let animal = animal.position.floor().as_ivec3();
        assert!(!plain.wild_herds_at(animal.x, animal.z).is_empty());
        assert!(modded.wild_herds_at(animal.x, animal.z).is_empty());
        assert!(modded.wild_herds_at(4, 12).is_empty());
        let beside = (
            plain.wild_herds_at(40, 12).len(),
            modded.wild_herds_at(40, 12).len(),
        );
        assert_eq!(beside.0, beside.1);
    }

    #[test]
    fn terrain_is_pinned_for_a_fixed_seed() {
        // One column of each biome, recorded when the biomes became a registry chosen by six
        // climate parameters
        let expected = [
            ((-424, 440), (68, vanilla::PLAINS, BlockId::Grass)),
            ((868, -796), (72, vanilla::FOREST, BlockId::Grass)),
            ((-376, 584), (84, vanilla::MEDIUM_MOUNTAIN, BlockId::Grass)),
            (
                (-712, -160),
                (104, vanilla::HIGH_MOUNTAIN_GRASS, BlockId::Grass),
            ),
            (
                (1152, -580),
                (142, vanilla::HIGH_MOUNTAIN_GRASS, BlockId::Snow),
            ),
            ((680, 80), (67, vanilla::DESERT, BlockId::Sand)),
            ((928, -936), (74, vanilla::SAVANNA, BlockId::Grass)),
            ((-384, 392), (66, vanilla::ICE_PLAIN, BlockId::Snow)),
            ((256, 672), (66, vanilla::FLOWER_PLAINS, BlockId::Grass)),
            ((-328, 248), (57, vanilla::SHALLOW_OCEAN, BlockId::Stone)),
            ((-288, 224), (45, vanilla::OCEAN, BlockId::Gravel)),
            ((0, 0), (34, vanilla::DEEP_OCEAN, BlockId::Stone)),
            ((712, -704), (69, vanilla::JUNGLE, BlockId::Grass)),
            ((680, -680), (68, vanilla::JUNGLE_EDGE, BlockId::Grass)),
            ((-520, 288), (69, vanilla::FOREST_CLEARING, BlockId::Grass)),
            ((-448, 432), (66, vanilla::GROVE, BlockId::Grass)),
            ((-288, 520), (71, vanilla::ICE_SPIKES, BlockId::Snow)),
            ((-448, 448), (60, vanilla::RIVER, BlockId::Sand)),
        ];
        for ((x, z), want) in expected {
            assert_eq!(probe(42, x, z), want, "column ({x}, {z})");
        }
    }

    fn ground_of(
        height: i32,
        biome_type: BiomeId,
        drop: i32,
        bed_patch: f64,
    ) -> (BlockId, BlockId) {
        let biomes = Biomes::classic();
        let ground = Ground {
            height,
            cover: &biomes.get(biome_type).ground,
            drop,
            bed_patch,
        };
        let blocks = ground_blocks(&ground, &random(1, [0, 0]));
        (blocks.surface, blocks.sub_surface)
    }

    #[test]
    fn the_shores_are_sand_except_frozen_ones() {
        let ground = |height, biome| ground_of(height, biome, 0, 0.0);
        let sand = (BlockId::Sand, BlockId::Sand);
        let plains = vanilla::PLAINS;
        let ice = vanilla::ICE_PLAIN;
        assert_eq!(
            ground(SEA_LEVEL + 2, plains),
            (BlockId::Grass, BlockId::Dirt)
        );
        assert_eq!(ground(SEA_LEVEL + 1, plains), sand);
        assert_eq!(ground(SEA_LEVEL, plains), sand);
        assert_eq!(ground(SEA_LEVEL + 1, ice), (BlockId::Snow, BlockId::Ice));
        assert_eq!(ground(SEA_LEVEL - 1, ice), sand);
    }

    #[test]
    fn the_bed_turns_from_sand_to_gravel_and_stone_as_the_water_deepens_or_steepens() {
        let bed = |depth, drop, patch| ground_of(SEA_LEVEL - depth, vanilla::OCEAN, drop, patch).0;
        assert_eq!(bed(1, 0, 0.0), BlockId::Sand);
        assert_eq!(bed(1, 0, -0.3), BlockId::Gravel);
        assert_eq!(bed(1, 0, -0.6), BlockId::Stone);
        // the same patch, under more and more water
        assert_eq!(bed(2, 0, 0.1), BlockId::Sand);
        assert_eq!(bed(10, 0, 0.1), BlockId::Gravel);
        assert_eq!(bed(20, 0, 0.1), BlockId::Stone);
        // a steep bed is bare whatever the patch
        assert_eq!(bed(2, BED_STEEP + 1, 0.5), BlockId::Stone);
        assert_eq!(bed(2, BED_STEEP, 0.5), BlockId::Clay);
        assert_eq!(bed(2, BED_STEEP, 0.3), BlockId::Sand);
    }

    #[test]
    fn high_ground_is_bare_stone_then_snow_and_rock_faces_stay_bare() {
        let stone = (BlockId::Stone, BlockId::Stone);
        let snow = (BlockId::Snow, BlockId::Stone);
        let high = vanilla::HIGH_MOUNTAIN_GRASS;
        for x in 0..50 {
            let random = random(1, [x, 0]);
            let ground = |height, drop| {
                let biomes = Biomes::classic();
                let ground = Ground {
                    height,
                    cover: &biomes.get(high).ground,
                    drop,
                    bed_patch: 0.0,
                };
                let blocks = ground_blocks(&ground, &random);
                (blocks.surface, blocks.sub_surface)
            };
            let jitter = ROCK_LINE_JITTER as i32;
            assert_eq!(ground(STONE_LINE - jitter - 1, 0).0, BlockId::Grass);
            assert_eq!(ground(STONE_LINE + jitter, 0), stone);
            assert_eq!(ground(SNOW_LINE + jitter, 0), snow);
            assert_eq!(ground(SNOW_LINE + jitter, ROCK_FACE + 1), stone);
            assert_eq!(ground(MOUNTAIN_FROM, ROCK_FACE + 1), stone);
            assert_eq!(
                ground(MOUNTAIN_FROM, ROCK_FACE),
                (BlockId::Grass, BlockId::Dirt)
            );
        }
    }

    #[test]
    fn no_structure_grows_higher_than_its_bound() {
        let seed = 42;
        let generator = WorldGenerator::new(seed);
        let mut highest = 0;
        // the land west of the origin, its ice spikes, and the deep jungle of `giants_of_seed_42`
        let windows = [(-600..-260, 300..600), (-1280..-1110, -128..12)];
        for (xs, zs) in windows {
            for (x, z) in xs.flat_map(|x| zs.clone().map(move |z| (x, z))) {
                let column = generator.column(x, z);
                let random = random_of(seed, &column);
                let root = IVec3::new(x, column.height + 1, z);
                for decoration in column_decorations(&column, &random) {
                    assert!(decoration.height() <= STRUCTURE_HEIGHT, "{decoration:?}");
                    let mut blocks = Vec::new();
                    decoration_blocks(decoration, column.def(), root, &random, &mut blocks);
                    for (pos, ..) in blocks {
                        assert!(
                            pos.y - column.height <= decoration.height(),
                            "{decoration:?}: {pos} over {}",
                            column.height
                        );
                        highest = highest.max(pos.y - column.height);
                    }
                }
            }
        }
        assert_eq!(
            highest, STRUCTURE_HEIGHT,
            "the jungle has a jungle tree as tall as can be"
        );
    }

    #[test]
    fn a_chunk_column_knows_the_highest_block_rooted_on_it() {
        let seed = 42;
        let generator = WorldGenerator::new(seed);
        let (giant, ring) = (giant_chunk(), ring_giant().1);
        // plains, a forest with big trees, a jungle, a giant tree and one rooted in the ring
        for (cx, cz) in [
            (-27, 27),
            (54, -50),
            (55, -49),
            (-77, -5),
            (-75, -3),
            (giant.x, giant.z),
            (ring.x, ring.z),
        ] {
            let columns = generator.compute_chunk_columns(IVec2::new(cx, cz));
            let mut reached = i32::MIN;
            for column in &columns.columns {
                reached = reached.max(column.height);
                for (pos, ..) in column_blocks(seed, column) {
                    reached = reached.max(pos.y);
                }
            }
            // the giants rooted further, whose crowns may reach the chunk
            let origin = IVec2::new(cx, cz) * CHUNK_SIZE;
            for dx in -GIANT_MARGIN..CHUNK_SIZE + GIANT_MARGIN {
                for dz in -GIANT_MARGIN..CHUNK_SIZE + GIANT_MARGIN {
                    let (x, z) = (origin.x + dx, origin.y + dz);
                    if generator.giant_roots(x, z) {
                        for (pos, ..) in column_blocks(seed, &generator.column(x, z)) {
                            reached = reached.max(pos.y);
                        }
                    }
                }
            }
            assert!(
                columns.highest >= reached,
                "({cx}, {cz}): {} under {reached}",
                columns.highest
            );
            assert!(columns.highest < reached + STRUCTURE_HEIGHT);
        }
    }

    #[test]
    fn chunks_without_noise_are_the_ones_the_noise_makes() {
        let generator = WorldGenerator::new(42);
        let giant = giant_chunk();
        // plains, a deep sea, a mountain range and its peaks, a lake, a jungle, a giant tree
        for (cx, cz) in [
            (-27, 27),
            (0, 0),
            (72, -36),
            (72, -37),
            (-31, 16),
            (-77, -5),
            (-75, -3),
            (giant.x, giant.z),
        ] {
            for cy in -2..=13 {
                let chunk_pos = IVec3::new(cx, cy, cz);
                assert!(
                    generator.generate_chunk(chunk_pos)
                        == generator.generate_chunk_from_noise(chunk_pos),
                    "chunk {chunk_pos}"
                );
            }
        }
    }

    #[test]
    fn the_shapes_around_a_column_of_chunks_are_the_noise_s_whatever_is_kept() {
        let ring = STRUCTURE_MARGIN + 1;
        let side = CHUNK_SIZE + 2 * ring;
        // the plains, and the jungle
        for chunk_column in [IVec2::new(-27, 27), IVec2::new(-77, -5)] {
            let terrain = &WorldGenerator::new(42).terrain;
            let origin = chunk_column * CHUNK_SIZE;
            let expected = terrain.column_shapes((origin.x - ring, origin.y - ring), side, side);
            for (i, shape) in expected.iter().enumerate() {
                let (dx, dz) = (i as i32 % side - ring, i as i32 / side - ring);
                assert_eq!(*shape, terrain.column_shape(origin.x + dx, origin.y + dz));
            }
            // the neighbours kept, by `(dx + 1) + 3 * (dz + 1)`
            let kept: [&[usize]; 8] = [
                &[],
                &[4],
                &[3],
                &[0],
                &[3, 5],
                &[0, 1, 2],
                &[0, 1, 2, 3, 5, 6, 7, 8],
                &[0, 1, 2, 3, 4, 5, 6, 7, 8],
            ];
            for kept in kept {
                let generator = WorldGenerator::new(42);
                let offset = |i: usize| IVec2::new(i as i32 % 3 - 1, i as i32 / 3 - 1);
                for &i in kept {
                    generator.shapes_around(chunk_column + offset(i), ring);
                }
                let (shapes, tiles) = generator.shapes_around(chunk_column, ring);
                assert!(shapes == expected, "{chunk_column} keeping {kept:?}");
                for (i, tile) in tiles.iter().enumerate() {
                    assert_eq!(tile.is_some(), i == 4 || kept.contains(&i));
                    if let Some(tile) = tile {
                        let tile_origin = (chunk_column + offset(i)) * CHUNK_SIZE;
                        let noise = terrain.column_shapes(
                            (tile_origin.x, tile_origin.y),
                            CHUNK_SIZE,
                            CHUNK_SIZE,
                        );
                        assert!(**tile == *noise, "{chunk_column} tile {i}");
                    }
                }
            }
        }
    }

    /// Chunks around the surface (heights 32 to 127) on the land west of the origin, the last
    /// ones in a jungle, then around the root of a giant tree.
    fn sample_chunks() -> Vec<IVec3> {
        let giant = giant_chunk().xz();
        let mut chunks = Vec::new();
        for (cx, cz) in [
            (-26, 26),
            (-27, 25),
            (-24, 23),
            (-31, 30),
            (-19, 33),
            (-77, -5),
            (giant.x, giant.y),
        ] {
            for cy in 2..=7 {
                chunks.push(IVec3::new(cx, cy, cz));
            }
        }
        chunks
    }

    /// The roots of the giant trees in a window of a deep jungle of the seed 42, west of the
    /// origin.
    fn giants_of_seed_42() -> Vec<Column> {
        let generator = WorldGenerator::new(42);
        let mut giants = Vec::new();
        for x in -1280..-1110 {
            for z in -128..12 {
                if generator.giant_roots(x, z) {
                    giants.push(generator.column(x, z));
                }
            }
        }
        giants
    }

    /// The chunk of the root of the first giant tree of `giants_of_seed_42`.
    fn giant_chunk() -> IVec3 {
        let giant = &giants_of_seed_42()[0];
        IVec3::new(giant.x, giant.height + 1, giant.z).div_euclid(IVec3::splat(CHUNK_SIZE))
    }

    #[test]
    fn nothing_is_written_outside_the_chunk() {
        // `Chunk` trips a debug assertion on an out-of-range write: generating must not.
        for chunk_pos in sample_chunks() {
            generate_chunk(chunk_pos, 42);
        }
        let origin = IVec3::new(32, 64, -16);
        let mut chunk = Chunk::new();
        for outside in [
            origin - IVec3::X,
            origin - IVec3::Y,
            origin - IVec3::Z,
            origin + IVec3::splat(CHUNK_SIZE),
            origin + IVec3::new(CHUNK_SIZE, 0, 0),
            origin + IVec3::new(0, 0, CHUNK_SIZE),
        ] {
            place(
                chunk.cells_mut(),
                origin,
                outside,
                BlockId::Stone,
                BlockDirection::Front,
            );
        }
        assert!(chunk.is_empty());
    }

    fn blocks(chunk: &Chunk) -> Vec<(IVec3, BlockId)> {
        chunk.iter().map(|(p, b)| (p, b.id)).collect()
    }

    #[test]
    fn same_inputs_give_the_same_chunk() {
        for chunk_pos in sample_chunks() {
            let first = generate_chunk(chunk_pos, 42);
            let second = generate_chunk(chunk_pos, 42);
            assert_eq!(blocks(&first), blocks(&second), "chunk {chunk_pos}");
        }
    }

    #[test]
    fn another_seed_gives_another_chunk() {
        // a single chunk can be solid stone under a mountain for both seeds
        let column = |seed| -> Vec<_> {
            (2..10)
                .flat_map(|cy| blocks(&generate_chunk(IVec3::new(0, cy, 0), seed)))
                .collect()
        };
        assert_ne!(column(42), column(43));
    }

    #[test]
    fn the_largest_seed_does_not_panic() {
        for chunk_pos in sample_chunks() {
            generate_chunk(chunk_pos, u32::MAX);
        }
    }

    /// Finds, in a window of columns, the first one carrying a tree whose blocks satisfy `wanted`.
    fn find_tree(
        seed: u32,
        xs: Range<i32>,
        zs: Range<i32>,
        wanted: impl Fn(&Blocks) -> bool,
    ) -> Column {
        let generator = WorldGenerator::new(seed);
        let xs_window = xs.clone();
        for x in xs {
            for z in zs.clone() {
                let column = generator.column(x, z);
                let has_tree = column_decorations(&column, &random_of(seed, &column))
                    .iter()
                    .any(|d| {
                        matches!(
                            d,
                            Decoration::Tree | Decoration::BigTree | Decoration::JungleTree
                        )
                    });
                if has_tree && wanted(&column_blocks(seed, &column)) {
                    return column;
                }
            }
        }
        panic!("no matching tree in x {xs_window:?}, z {zs:?}: widen the window");
    }

    fn touched_chunks(blocks: &Blocks) -> Vec<IVec3> {
        let mut chunks: Vec<IVec3> = blocks
            .iter()
            .map(|(pos, ..)| pos.div_euclid(IVec3::splat(CHUNK_SIZE)))
            .collect();
        chunks.sort_by_key(|c| (c.x, c.y, c.z));
        chunks.dedup();
        chunks
    }

    /// Generates every chunk the tree rooted on `column` touches, and
    /// checks that the union holds all of its blocks.
    fn assert_tree_is_complete(seed: u32, column: &Column) {
        let blocks = column_blocks(seed, column);
        let touched = touched_chunks(&blocks);
        assert!(touched.len() >= 2, "the tree must straddle a border");
        let chunks: HashMap<IVec3, Chunk> = touched
            .iter()
            .map(|&c| (c, generate_chunk(c, seed)))
            .collect();

        let mut exact_per_chunk: HashMap<IVec3, usize> = HashMap::new();
        for (pos, block, _) in &blocks {
            let chunk_pos = pos.div_euclid(IVec3::splat(CHUNK_SIZE));
            let local = pos.rem_euclid(IVec3::splat(CHUNK_SIZE));
            let actual = chunks[&chunk_pos].get(local).map(|b| b.id);
            // a block of another structure or of the terrain may outrank a leaf, never the reverse
            let actual = actual.unwrap_or_else(|| panic!("{pos} ({block:?}) is missing"));
            assert!(
                precedence(actual) >= precedence(*block),
                "{pos}: {actual:?} instead of {block:?}"
            );
            if actual == *block {
                *exact_per_chunk.entry(chunk_pos).or_default() += 1;
            }
            let log = matches!(*block, BlockId::OakLog | BlockId::JungleLog);
            if log && pos.x == column.x && pos.z == column.z {
                assert_eq!(actual, *block, "trunk block at {pos}");
            }
        }
        for chunk_pos in touched {
            assert!(
                exact_per_chunk.get(&chunk_pos).copied().unwrap_or(0) > 0,
                "nothing of the tree in {chunk_pos}"
            );
        }
    }

    fn spans_two_chunks(blocks: &Blocks, axis: usize) -> bool {
        let coords: Vec<i32> = blocks
            .iter()
            .map(|(p, ..)| p[axis].div_euclid(CHUNK_SIZE))
            .collect();
        coords.iter().min() != coords.iter().max()
    }

    #[test]
    fn a_tree_across_a_horizontal_border_is_complete() {
        for axis in [0, 2] {
            // a forest of the seed 42
            let column = find_tree(42, 768..968, -896..-696, |b| spans_two_chunks(b, axis));
            assert_tree_is_complete(42, &column);
        }
    }

    #[test]
    fn a_jungle_tree_across_a_horizontal_border_is_complete() {
        // the deep jungle of `giants_of_seed_42`
        for axis in [0, 2] {
            let column = find_tree(42, -1280..-1120, -128..2, |b| {
                b.iter().any(|(_, block, _)| *block == BlockId::JungleLog)
                    && spans_two_chunks(b, axis)
            });
            assert_tree_is_complete(42, &column);
        }
    }

    #[test]
    fn a_tree_across_a_vertical_border_is_complete() {
        // Such trees are rare (only high ground puts a root near a chunk plane): search wide,
        // over the land and hills west of the origin.
        let column = find_tree(42, -800..-200, 200..800, |b| spans_two_chunks(b, 1));
        assert_tree_is_complete(42, &column);
    }

    #[test]
    fn a_new_player_spawns_on_open_dry_ground_near_the_origin() {
        let generator = WorldGenerator::new(42);
        let spawn = generator.spawn_position();
        let (x, z) = (spawn.x.floor() as i32, spawn.z.floor() as i32);
        let column = generator.column(x, z);
        assert!(column.height > SEA_LEVEL && column.height < MOUNTAIN_FROM);
        assert_eq!(spawn, standing_on(x, column.height, z));
        assert!(x.abs().max(z.abs()) <= SPAWN_SEARCH_RADIUS);
        // nothing stands where the player appears, nor right above
        let feet = IVec3::new(x, column.height + 1, z);
        for pos in [feet, feet + IVec3::Y] {
            let chunk = generate_chunk(pos.div_euclid(IVec3::splat(CHUNK_SIZE)), 42);
            assert_eq!(
                chunk.get(pos.rem_euclid(IVec3::splat(CHUNK_SIZE))),
                None,
                "{pos}"
            );
        }
        assert_eq!(generator.spawn_position(), spawn);
    }

    #[test]
    fn no_player_spawns_in_lava_as_every_surface_lies_above_it() {
        // the spawn stands on a surface, and animals too (`animals::may_stand_on`)
        const {
            assert!(
                LOWEST_SURFACE > depths::SHALLOW_LAVA_LEVEL + 1
                    && LOWEST_SURFACE > depths::LAVA_LEVEL + 1
            )
        };
        for seed in [1, 42, 1234] {
            let generator = WorldGenerator::new(seed);
            let spawn = generator.spawn_position().floor().as_ivec3();
            for pos in [spawn + IVec3::NEG_Y * 2, spawn + IVec3::NEG_Y, spawn] {
                let chunk = generate_chunk(pos.div_euclid(IVec3::splat(CHUNK_SIZE)), seed);
                let block = chunk.get(pos.rem_euclid(IVec3::splat(CHUNK_SIZE)));
                assert!(
                    block.is_none_or(|block| block.id != BlockId::Lava),
                    "seed {seed}: lava at {pos}"
                );
            }
        }
    }

    #[test]
    fn caves_are_flooded_with_lava_sources_up_to_the_lava_level() {
        // a shallow world at its bottom, a deep one at its own
        for (deep, layers) in [(false, 0..2), (true, -4..-2)] {
            caves_are_flooded_in(deep, layers);
        }
    }

    fn caves_are_flooded_in(deep: bool, layers: Range<i32>) {
        // Dungeons and the lair build into the caves
        let settings = WorldGenSettings {
            dungeons: false,
            deep,
            ..Default::default()
        };
        let generator = WorldGenerator::with(42, &settings, Biomes::classic());
        let underground = generator.underground();
        let lava_level = underground.lava_level();
        let (mut lava, mut air) = (0, 0);
        // every column of chunks spread over the land west of the origin
        for cx in (-48..-16).step_by(8) {
            for cz in (16..48).step_by(8) {
                let columns = generator.chunk_columns(IVec2::new(cx, cz));
                for cy in layers.clone() {
                    let chunk_pos = IVec3::new(cx, cy, cz);
                    let chunk = generator.generate_chunk(chunk_pos);
                    let caves = generator.caves.carve(chunk_pos * CHUNK_SIZE);
                    for index in 0..CHUNK_SIZE.pow(3) {
                        let local = IVec3::new(
                            index / CHUNK_SIZE.pow(2),
                            index / CHUNK_SIZE % CHUNK_SIZE,
                            index % CHUNK_SIZE,
                        );
                        let column = columns.at(local.x, local.z);
                        let (x, y, z) = (column.x, cy * CHUNK_SIZE + local.y, column.z);
                        let block = chunk.get(local);
                        if y <= lava_level {
                            assert!(block.is_some(), "air at ({x}, {y}, {z})");
                        }
                        let carved = y <= column.cave_ceiling && caves.contains(local);
                        if !carved {
                            continue;
                        }
                        if y <= lava_level {
                            assert_eq!(
                                block.copied(),
                                carved_block(y, underground),
                                "({x}, {y}, {z})"
                            );
                            assert_eq!(block.unwrap().level, 0, "a source");
                            lava += 1;
                        } else {
                            // the biomes of the deep caves hang vines and grow crystals there
                            let grown = block.is_some_and(|b| {
                                matches!(b.id, BlockId::CaveVine | BlockId::CrystalCluster)
                            });
                            if !grown {
                                assert_eq!(block, None, "({x}, {y}, {z})");
                            }
                            air += 1;
                        }
                    }
                }
            }
        }
        assert!(lava > 20 && air > 20, "{lava} lava, {air} air");
    }

    #[test]
    fn rivers_and_lakes_hold_water_inland() {
        let generator = classic_generator(42);
        let (mut inland, mut wet) = (0, 0);
        for x in (-1024..1024).step_by(4) {
            for z in (-1024..1024).step_by(4) {
                let shape = generator.terrain.column_shape(x, z);
                let ocean = matches!(
                    shape.biome,
                    vanilla::SHALLOW_OCEAN | vanilla::OCEAN | vanilla::DEEP_OCEAN
                );
                if !ocean {
                    inland += 1;
                    if shape.height < SEA_LEVEL {
                        wet += 1;
                    }
                }
            }
        }
        // about one land column in ten
        let share = wet as f64 / inland as f64;
        assert!((0.04..0.2).contains(&share), "{wet} of {inland}");
    }

    #[test]
    fn water_stays_at_the_sea_level_and_freezes_in_the_ice_plains() {
        // north-west of the origin of the seed 42: an ice plain, its frozen lakes, and liquid ones
        let generator = WorldGenerator::new(42);
        let (mut water, mut ice) = (0, 0);
        for cx in -40..-28 {
            for cz in -72..-60 {
                for cy in 3..5 {
                    let chunk_pos = IVec3::new(cx, cy, cz);
                    let chunk = generator.generate_chunk(chunk_pos);
                    for (local, block) in chunk.iter() {
                        let pos = chunk_pos * CHUNK_SIZE + local;
                        match block.id {
                            BlockId::Water => {
                                water += 1;
                                assert!(pos.y <= SEA_LEVEL, "water at {pos}");
                                // nothing for it to flow into: no cave beside it or under it
                                for side in
                                    [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::NEG_Y]
                                {
                                    let next = local + side;
                                    if Chunk::contains(next) {
                                        assert!(chunk.get(next).is_some(), "air at {}", pos + side);
                                    }
                                }
                            }
                            // the ground of the ice plains is snow over ice, and spikes of
                            // ice rise from the snow of the ice spikes
                            BlockId::Ice if pos.y > generator.column(pos.x, pos.z).height => {
                                let column = generator.column(pos.x, pos.z);
                                let random = random_of(generator.seed, &column);
                                let spike = column_decorations(&column, &random)
                                    .contains(&Decoration::IceSpike);
                                if !spike {
                                    ice += 1;
                                    assert_eq!(pos.y, SEA_LEVEL, "ice at {pos}");
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        assert!(water > 0 && ice > 0, "{water} water, {ice} ice");
    }

    #[test]
    fn caves_open_underground_and_at_the_surface_but_leave_the_bottom_whole() {
        let generator = WorldGenerator::new(42);
        let (mut underground, mut openings) = (0, 0);
        // every column of chunks spread over the land west of the origin
        for cx in (-48..-16).step_by(8) {
            for cz in (16..48).step_by(8) {
                let columns = generator.chunk_columns(IVec2::new(cx, cz));
                let top = (0..CHUNK_SIZE * CHUNK_SIZE)
                    .map(|i| columns.at(i % CHUNK_SIZE, i / CHUNK_SIZE).height)
                    .max()
                    .unwrap();
                for cy in -5..=top.div_euclid(CHUNK_SIZE) {
                    let chunk = generator.generate_chunk(IVec3::new(cx, cy, cz));
                    for index in 0..CHUNK_SIZE.pow(3) {
                        let local = IVec3::new(
                            index / CHUNK_SIZE.pow(2),
                            index / CHUNK_SIZE % CHUNK_SIZE,
                            index % CHUNK_SIZE,
                        );
                        let column = columns.at(local.x, local.z);
                        let (x, y, z) = (column.x, cy * CHUNK_SIZE + local.y, column.z);
                        if y > column.height || chunk.get(local).is_some() {
                            continue;
                        }
                        let floor = generator.underground().cave_floor();
                        assert!(y >= floor, "a cave at ({x}, {y}, {z})");
                        underground += 1;
                        if y == column.height {
                            openings += 1;
                        }
                    }
                }
            }
        }
        assert!(
            underground > 200 && openings > 0,
            "{underground} cells, {openings} openings"
        );
    }

    #[test]
    fn plants_and_trunks_stand_on_something() {
        let generator = WorldGenerator::new(42);
        for chunk_pos in sample_chunks() {
            let chunk = generator.generate_chunk(chunk_pos);
            for (local, block) in chunk.iter() {
                let rooted = matches!(
                    block.id,
                    BlockId::Dandelion
                        | BlockId::Poppy
                        | BlockId::TallGrass
                        | BlockId::Fern
                        | BlockId::OakLog
                        | BlockId::JungleLog
                        | BlockId::Cactus
                );
                // the branch of a giant leans on the log before it, beside or diagonally below
                let leans = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
                    .iter()
                    .flat_map(|side| [*side, *side - IVec3::Y])
                    .any(|offset| {
                        let next = local + offset;
                        !Chunk::contains(next)
                            || chunk.get(next).is_some_and(|b| b.id == BlockId::JungleLog)
                    });
                let below = local - IVec3::Y;
                if rooted && Chunk::contains(below) {
                    assert!(
                        chunk.get(below).is_some() || (block.id == BlockId::JungleLog && leans),
                        "{:?} over air at {local} in {chunk_pos}",
                        block.id
                    );
                }
            }
        }
    }

    #[test]
    fn nothing_grows_above_the_stone_line() {
        // a window over a mountain chain of the seed 42
        let seed = 42;
        let generator = WorldGenerator::new(seed);
        let mut mountain_columns = 0;
        for x in (1152..1472).step_by(2) {
            for z in (-640..-420).step_by(2) {
                let column = generator.column(x, z);
                let decorations = column_decorations(&column, &random_of(seed, &column));
                if column.height >= MOUNTAIN_FROM {
                    mountain_columns += 1;
                }
                if column.height >= STONE_LINE + ROCK_LINE_JITTER as i32 {
                    assert_eq!(decorations, [], "({x}, {z}) at {}", column.height);
                }
            }
        }
        assert!(
            mountain_columns > 1000,
            "{mountain_columns} mountain columns"
        );
    }

    #[test]
    fn a_tree_rooted_on_the_top_layer_of_a_chunk_belongs_to_the_chunk_above() {
        let seed = 42;
        let generator = WorldGenerator::new(seed);
        let mut found = None;
        'scan: for x in (-1000..1000).step_by(7) {
            for z in (-1000..1000).step_by(7) {
                let column = generator.column(x, z);
                let has_tree = column_decorations(&column, &random_of(seed, &column))
                    .iter()
                    .any(|d| matches!(d, Decoration::Tree | Decoration::BigTree));
                if has_tree && column.height.rem_euclid(CHUNK_SIZE) == CHUNK_SIZE - 1 {
                    found = Some(column);
                    break 'scan;
                }
            }
        }
        let column = found.expect("a tree on a surface at the top of a chunk");
        let root = IVec3::new(column.x, column.height + 1, column.z);
        let chunk_of_root = root.div_euclid(IVec3::splat(CHUNK_SIZE));
        let local = root.rem_euclid(IVec3::splat(CHUNK_SIZE));
        assert_eq!(local.y, 0);

        let above = generate_chunk(chunk_of_root, seed);
        assert_eq!(above.get(local).map(|b| b.id), Some(BlockId::OakLog));
        let below = generate_chunk(chunk_of_root - IVec3::Y, seed);
        // the trunk's column, in the chunk below, is ground up to the top
        for y in 0..CHUNK_SIZE {
            let block = below.get(local.with_y(y)).map(|b| b.id);
            assert_ne!(block, Some(BlockId::OakLog), "at y {y}");
        }
        assert_eq!(
            below.get(local.with_y(CHUNK_SIZE - 1)).map(|b| b.id),
            Some(column.surface)
        );
    }

    #[test]
    fn no_structure_reaches_further_than_the_margin() {
        let seed = 7;
        let mut widest = 0;
        for x in 0..150 {
            for z in 0..150 {
                let shape = ColumnShape {
                    height: 70,
                    biome: vanilla::FOREST,
                    depth_in_biome: 0.0,
                };
                let column = Column::new(seed, x, z, shape, &Biomes::classic(), 0, 0.0, None);
                for (pos, ..) in column_blocks(seed, &column) {
                    // the vertical culling in generate_chunk relies on this
                    assert!(pos.y > column.height, "block below its root at {pos}");
                    widest = widest.max((pos.x - x).abs()).max((pos.z - z).abs());
                }
            }
        }
        assert_eq!(widest, STRUCTURE_MARGIN);
    }

    #[test]
    fn decorations_never_replace_terrain() {
        let generator = WorldGenerator::new(42);
        for chunk_pos in sample_chunks() {
            let chunk = generator.generate_chunk(chunk_pos);
            let caves = generator.caves.carve(chunk_pos * CHUNK_SIZE);
            for dx in 0..CHUNK_SIZE {
                for dz in 0..CHUNK_SIZE {
                    let column = generator
                        .column(chunk_pos.x * CHUNK_SIZE + dx, chunk_pos.z * CHUNK_SIZE + dz);
                    for dy in 0..CHUNK_SIZE {
                        let y = chunk_pos.y * CHUNK_SIZE + dy;
                        let local = IVec3::new(dx, dy, dz);
                        if y <= column.height || y <= SEA_LEVEL {
                            let carved = y <= column.cave_ceiling && caves.contains(local);
                            let expected = if carved {
                                carved_block(y, generator.underground()).map(|block| block.id)
                            } else {
                                terrain_block(y, &column, 42, generator.underground())
                            };
                            // ores are scattered through the stone afterwards
                            let actual = chunk.get(local).map(|b| match b.id {
                                BlockId::CoalOre
                                | BlockId::IronOre
                                | BlockId::GoldOre
                                | BlockId::DiamondOre
                                | BlockId::CopperOre
                                | BlockId::TinOre
                                | BlockId::Slate
                                | BlockId::Limestone => BlockId::Stone,
                                id => id,
                            });
                            // the leaves of a bush may hang over the mouth of a cave beside it
                            let over_a_cave = carved && actual == Some(BlockId::JungleLeaves);
                            // the seas and the deep caves change their own cells
                            let pos = chunk_pos * CHUNK_SIZE + local;
                            let of_the_seas = [actual, expected].iter().any(|block| {
                                matches!(
                                    block,
                                    Some(
                                        BlockId::Kelp
                                            | BlockId::Seagrass
                                            | BlockId::AzureReef
                                            | BlockId::RoseReef
                                            | BlockId::AmberReef
                                            | BlockId::OakPlanks
                                            | BlockId::SprucePlanks
                                            | BlockId::SpruceLog
                                            | BlockId::Chest
                                    )
                                )
                            }) || actual == Some(BlockId::Water)
                                && column.height < SEA_LEVEL;
                            let of_the_caves = generator.caverns.biome_at(pos).is_some();
                            if !over_a_cave && !of_the_seas && !of_the_caves {
                                assert_eq!(
                                    actual, expected,
                                    "chunk {chunk_pos} local ({dx}, {dy}, {dz})"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// A column of a jungle `depth` deep at `(x, z)`, on flat land well above the sea.
    fn jungle_column(seed: u32, x: i32, z: i32, depth: f32) -> Column {
        let shape = ColumnShape {
            height: 70,
            biome: vanilla::JUNGLE,
            depth_in_biome: depth,
        };
        Column::new(seed, x, z, shape, &Biomes::classic(), 0, 0.0, None)
    }

    #[test]
    fn jungle_structures_stay_within_the_margin_and_under_their_height() {
        let mut reached: HashMap<&str, (i32, i32)> = HashMap::new();
        for seed in [0, 7, 42, 1234, u32::MAX] {
            for depth in [0.0, 0.5, 1.0] {
                for x in 0..60 {
                    for z in 0..60 {
                        let column = jungle_column(seed, x, z, depth);
                        let random = random_of(seed, &column);
                        let root = IVec3::new(x, column.height + 1, z);
                        for decoration in column_decorations(&column, &random) {
                            let mut blocks = Vec::new();
                            decoration_blocks(decoration, column.def(), root, &random, &mut blocks);
                            let kind = match decoration {
                                Decoration::JungleTree => "jungle tree",
                                Decoration::Bush => "bush",
                                Decoration::BounceMushroom => "bounce mushroom",
                                _ => "plant",
                            };
                            let (wide, high) = reached.entry(kind).or_default();
                            for (pos, ..) in blocks {
                                let (dx, dz) = ((pos.x - x).abs(), (pos.z - z).abs());
                                let dy = pos.y - column.height;
                                assert!(dx.max(dz) <= STRUCTURE_MARGIN, "{decoration:?}: {pos}");
                                assert!(
                                    dy > 0 && dy <= decoration.height(),
                                    "{decoration:?}: {pos}"
                                );
                                *wide = (*wide).max(dx.max(dz));
                                *high = (*high).max(dy);
                            }
                        }
                    }
                }
            }
        }
        // its vines hang outside its crown, 5 wide
        assert_eq!(
            reached["jungle tree"],
            (STRUCTURE_MARGIN, Decoration::JungleTree.height())
        );
        assert_eq!(reached["bush"], (2, Decoration::Bush.height()));
        assert_eq!(
            reached["bounce mushroom"],
            (2, Decoration::BounceMushroom.height())
        );
        assert_eq!(reached["plant"], (0, 1));
        assert_eq!(Decoration::GiantTree.height(), STRUCTURE_HEIGHT);
    }

    #[test]
    fn the_jungle_grows_denser_toward_its_heart() {
        let seed = 3;
        for depth in [0.0f32, 0.5, 1.0] {
            let mut counts: HashMap<&str, usize> = HashMap::new();
            let side = 200;
            for x in 0..side {
                for z in 0..side {
                    let column = jungle_column(seed, x, z, depth);
                    for decoration in column_decorations(&column, &random_of(seed, &column)) {
                        let kind = match decoration {
                            Decoration::JungleTree => "jungle tree",
                            Decoration::Bush => "bush",
                            Decoration::BounceMushroom => "bounce mushroom",
                            Decoration::Fern => "fern",
                            Decoration::TallGrass => "tall grass",
                            other => panic!("{other:?} in the jungle"),
                        };
                        *counts.entry(kind).or_default() += 1;
                    }
                }
            }
            let fern = 0.04 + 0.08 * depth;
            let expected = [
                ("jungle tree", 0.03 * depth),
                ("bush", (0.06 * depth).max(0.01)),
                ("bounce mushroom", 0.0015),
                ("fern", fern),
                // on the columns without a fern
                ("tall grass", (0.10 + 0.12 * depth) * (1.0 - fern)),
            ];
            for (kind, chance) in expected {
                let share = counts.get(kind).copied().unwrap_or(0) as f32 / (side * side) as f32;
                assert!(
                    (share - chance).abs() <= 0.1 * chance + 0.002,
                    "depth {depth}, {kind}: {share:.4} instead of {chance:.4}"
                );
            }
        }
    }

    #[test]
    fn a_jungle_chunk_generated_alone_equals_it_generated_amid_its_neighbours() {
        let seed = 42;
        let terrain = classic_generator(seed).terrain().clone();
        for (cx, cz) in [(-77, -5), (-75, -3), (-73, -6)] {
            let middle = terrain.column_shape(cx * CHUNK_SIZE + 8, cz * CHUNK_SIZE + 8);
            assert_eq!(middle.biome, vanilla::JUNGLE, "({cx}, {cz})");
            for cy in 3..=5 {
                let chunk_pos = IVec3::new(cx, cy, cz);
                let amid = classic_generator(seed);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            amid.generate_chunk(chunk_pos + IVec3::new(dx, dy, dz));
                        }
                    }
                }
                assert_eq!(
                    blocks(&classic_generator(seed).generate_chunk(chunk_pos)),
                    blocks(&amid.generate_chunk(chunk_pos)),
                    "chunk {chunk_pos}"
                );
            }
        }
    }

    #[test]
    fn a_chunk_shaped_by_reliefs_equals_it_generated_amid_its_neighbours() {
        use shared::world::{Dunes, Plateau, Relief, Spires};
        // dunes in the deserts, tables in the savannas, towers in the jungles, blending across
        // the borders of the chunks
        let reliefs = [
            (
                vanilla::DESERT,
                Relief {
                    dunes: Some(Dunes {
                        height: 14.0,
                        wavelength: 56.0,
                    }),
                    ..Relief::default()
                },
            ),
            (
                vanilla::SAVANNA,
                Relief {
                    plateau: Some(Plateau {
                        from: 70.0,
                        height: 88.0,
                    }),
                    ..Relief::default()
                },
            ),
            (
                vanilla::JUNGLE,
                Relief {
                    spires: Some(Spires {
                        chance: 0.5,
                        height: 38.0,
                        radius: 7.0,
                    }),
                    ..Relief::default()
                },
            ),
        ];
        let mut defs = vanilla::definitions();
        for (id, relief) in reliefs {
            defs[id.0 as usize].relief = relief;
        }
        let biomes = Arc::new(Biomes::from_defs(defs).unwrap());
        let settings = WorldGenSettings {
            biomes: shared::world::BiomeSet::Classic,
            ..Default::default()
        };
        let shaped = || WorldGenerator::with(42, &settings, biomes.clone());
        let heights = |generator: &WorldGenerator, cx: i32, cz: i32| -> Vec<i32> {
            generator
                .terrain()
                .column_shapes((cx * CHUNK_SIZE, cz * CHUNK_SIZE), CHUNK_SIZE, CHUNK_SIZE)
                .iter()
                .map(|shape| shape.height)
                .collect()
        };
        let (bare, probe) = (classic_generator(42), shaped());
        // the first chunk a relief shapes eastwards, from a desert's edge, a savanna, a jungle
        for (from, cz) in [(-181, -214), (57, -116), (460, 7)] {
            let cx = (from..from + 64)
                .find(|&cx| heights(&probe, cx, cz) != heights(&bare, cx, cz))
                .unwrap_or_else(|| panic!("no relief east of ({from}, {cz})"));
            for cy in 3..=6 {
                let chunk_pos = IVec3::new(cx, cy, cz);
                let amid = shaped();
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        amid.generate_chunk(chunk_pos + IVec3::new(dx, 0, dz));
                    }
                }
                assert_eq!(
                    blocks(&shaped().generate_chunk(chunk_pos)),
                    blocks(&amid.generate_chunk(chunk_pos)),
                    "chunk {chunk_pos}"
                );
            }
        }
    }

    #[test]
    fn giants_grow_in_the_jungle_of_the_seed_42_never_within_eight_columns() {
        let seed = 42;
        let generator = WorldGenerator::new(seed);
        let giants = giants_of_seed_42();
        // 170 x 140 columns, about half of them deep enough
        assert!((10..60).contains(&giants.len()), "{} giants", giants.len());
        for (i, giant) in giants.iter().enumerate() {
            assert_eq!(giant.giant, Some(GiantTrunk::Root));
            assert_eq!(giant.surface, BlockId::Grass);
            let decorations = column_decorations(giant, &random_of(seed, giant));
            assert_eq!(decorations, [Decoration::GiantTree]);
            for (dx, dz) in [(1, 0), (0, 1), (1, 1)] {
                let beside = generator.column(giant.x + dx, giant.z + dz);
                assert_eq!(beside.giant, Some(GiantTrunk::Beside));
                assert_eq!(column_decorations(&beside, &random_of(seed, &beside)), []);
            }
            for other in &giants[i + 1..] {
                let distance = (other.x - giant.x).abs().max((other.z - giant.z).abs());
                assert!(
                    distance > 8,
                    "({}, {}) and ({}, {})",
                    giant.x,
                    giant.z,
                    other.x,
                    other.z
                );
            }
        }
    }

    #[test]
    fn the_giant_takes_the_front_of_the_tree_roll() {
        let seed = 3;
        let mut candidates = 0;
        for x in 0..300 {
            for z in 0..300 {
                let column = jungle_column(seed, x, z, 1.0);
                let random = random_of(seed, &column);
                if random.unit(SALT_TREE_ROLL) < jungle::GIANT_CHANCE {
                    candidates += 1;
                    // no giant was decided on this column: nothing grows in its place
                    let decorations = column_decorations(&column, &random);
                    assert!(
                        !decorations.contains(&Decoration::JungleTree)
                            && !decorations.contains(&Decoration::Bush),
                        "({x}, {z}): {decorations:?}"
                    );
                }
                let shape = ColumnShape {
                    height: 70,
                    biome: vanilla::JUNGLE,
                    depth_in_biome: 1.0,
                };
                let trunk =
                    |part| Column::new(seed, x, z, shape, &Biomes::classic(), 0, 0.0, Some(part));
                let root = trunk(GiantTrunk::Root);
                assert_eq!(column_decorations(&root, &random), [Decoration::GiantTree]);
                assert_eq!(column_decorations(&trunk(GiantTrunk::Beside), &random), []);
            }
        }
        assert!(candidates > 200, "{candidates}");
    }

    /// Generates the chunks holding `positions` with `generator`, once each.
    fn blocks_at(
        generator: &WorldGenerator,
        positions: &[IVec3],
    ) -> HashMap<IVec3, Option<BlockId>> {
        let mut chunks: HashMap<IVec3, Chunk> = HashMap::new();
        positions
            .iter()
            .map(|&pos| {
                let chunk_pos = pos.div_euclid(IVec3::splat(CHUNK_SIZE));
                let chunk = chunks
                    .entry(chunk_pos)
                    .or_insert_with(|| generator.generate_chunk(chunk_pos));
                let block = chunk.get(pos.rem_euclid(IVec3::splat(CHUNK_SIZE)));
                (pos, block.map(|b| b.id))
            })
            .collect()
    }

    #[test]
    fn a_giants_trunk_keeps_its_ground_and_fills_the_gaps_above_it() {
        let seed = 42;
        let generator = WorldGenerator::new(seed);
        let (mut gaps, mut gaps_in_a_lower_chunk) = (0, 0);
        // with a giant of the same jungle whose trunk fills a gap in the chunk under the chunk of
        // its root
        let mut giants = giants_of_seed_42();
        giants.push(generator.column(-1573, -294));
        for giant in giants {
            assert_eq!(giant.giant, Some(GiantTrunk::Root));
            let blocks = column_blocks(seed, &giant);
            let top = blocks
                .iter()
                .filter(|(pos, block, _)| {
                    *block == BlockId::JungleLog && pos.xz() == giant_xz(&giant)
                })
                .map(|(pos, ..)| pos.y)
                .max()
                .unwrap();
            let root_chunk = (giant.height + 1).div_euclid(CHUNK_SIZE);
            for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let column = generator.column(giant.x + dx, giant.z + dz);
                assert!(
                    column.cave_ceiling < giant.height - 2,
                    "caves under the trunk"
                );
                let cells: Vec<IVec3> = (giant.height - 2..=top)
                    .map(|y| IVec3::new(column.x, y, column.z))
                    .collect();
                let found = blocks_at(&generator, &cells);
                for pos in cells {
                    let block = found[&pos];
                    if pos.y <= column.height {
                        let ground = terrain_block(pos.y, &column, 42, generator.underground());
                        assert_eq!(block, ground, "{pos}: the ground");
                    } else {
                        assert_eq!(block, Some(BlockId::JungleLog), "{pos}: the trunk");
                        if pos.y <= giant.height {
                            gaps += 1;
                            if pos.y.div_euclid(CHUNK_SIZE) < root_chunk {
                                gaps_in_a_lower_chunk += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(
            gaps > 0 && gaps_in_a_lower_chunk > 0,
            "{gaps}, {gaps_in_a_lower_chunk}"
        );
    }

    fn giant_xz(column: &Column) -> IVec2 {
        IVec2::new(column.x, column.z)
    }

    /// A giant tree of the seed 42 rooted in the ring of a chunk it reaches, 4 to `GIANT_MARGIN`
    /// columns away from it, and that chunk.
    fn ring_giant() -> (Column, IVec3) {
        for giant in giants_of_seed_42() {
            for (pos, ..) in column_blocks(42, &giant) {
                let chunk = pos.div_euclid(IVec3::splat(CHUNK_SIZE));
                let start = chunk.xz() * CHUNK_SIZE;
                let away =
                    |root: i32, start: i32| (start - root).max(root - (start + CHUNK_SIZE - 1));
                let distance = away(giant.x, start.x).max(away(giant.z, start.y));
                if distance > STRUCTURE_MARGIN {
                    return (giant, chunk);
                }
            }
        }
        panic!("no giant reaches a chunk from its ring");
    }

    #[test]
    fn a_giant_rooted_in_the_ring_of_a_chunk_reaches_into_it() {
        let seed = 42;
        let (giant, chunk_pos) = ring_giant();
        let root = IVec3::new(giant.x, giant.height + 1, giant.z);
        let columns = WorldGenerator::new(seed).compute_chunk_columns(chunk_pos.xz());
        assert!(columns.ring_giants.contains(&root), "{root} in {chunk_pos}");

        let alone = generate_chunk(chunk_pos, seed);
        let amid = WorldGenerator::new(seed);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    amid.generate_chunk(chunk_pos + IVec3::new(dx, dy, dz));
                }
            }
        }
        assert_eq!(blocks(&alone), blocks(&amid.generate_chunk(chunk_pos)));
        let root_chunk = root.div_euclid(IVec3::splat(CHUNK_SIZE));
        assert_eq!(
            blocks(&generate_chunk(root_chunk, seed)),
            blocks(&amid.generate_chunk(root_chunk)),
            "the chunk of the root"
        );

        let mut inside = 0;
        for (pos, block, _) in column_blocks(seed, &giant) {
            if pos.div_euclid(IVec3::splat(CHUNK_SIZE)) != chunk_pos {
                continue;
            }
            inside += 1;
            let actual = alone.get(pos.rem_euclid(IVec3::splat(CHUNK_SIZE)));
            let actual = actual.unwrap_or_else(|| panic!("{pos} ({block:?}) is missing"));
            assert!(
                precedence(actual.id) >= precedence(block),
                "{pos}: {:?}",
                actual.id
            );
        }
        assert!(inside > 0);
    }

    #[test]
    fn jungle_blocks_rank_with_their_oak_and_grass_siblings() {
        assert_eq!(precedence(BlockId::Fern), precedence(BlockId::TallGrass));
        assert_eq!(precedence(BlockId::Vine), precedence(BlockId::TallGrass));
        assert_eq!(
            precedence(BlockId::JungleLeaves),
            precedence(BlockId::OakLeaves)
        );
        assert_eq!(precedence(BlockId::JungleLog), precedence(BlockId::OakLog));
        // over the leaves, but under the logs: never in the trunk of another tree
        assert!(precedence(BlockId::JungleLeaves) < precedence(BlockId::Cocoa));
        assert!(precedence(BlockId::Cocoa) < precedence(BlockId::JungleLog));
    }

    #[test]
    fn pods_hang_on_jungle_logs_in_the_jungle() {
        let generator = WorldGenerator::new(42);
        let chunks = std::cell::RefCell::new(HashMap::new());
        let block_at = |pos: IVec3| {
            let chunk_pos = pos.div_euclid(IVec3::splat(CHUNK_SIZE));
            let mut chunks = chunks.borrow_mut();
            let chunk = chunks
                .entry(chunk_pos)
                .or_insert_with(|| generator.generate_chunk(chunk_pos));
            chunk
                .get(pos - chunk_pos * CHUNK_SIZE)
                .map(|block| block.id)
        };
        let mut pods = 0;
        // the deep jungle of `giants_of_seed_42`
        for cx in -79..=-68 {
            for cz in -7..=-3 {
                for cy in 3..=5 {
                    let chunk_pos = IVec3::new(cx, cy, cz);
                    let chunk = generator.generate_chunk(chunk_pos);
                    for (local, block) in chunk.iter() {
                        if block.id != BlockId::Cocoa {
                            continue;
                        }
                        pods += 1;
                        let pos = chunk_pos * CHUNK_SIZE + local;
                        let support = pos + block.direction.offset();
                        assert_eq!(block_at(support), Some(BlockId::JungleLog), "{pos}");
                        // not in the trunk of another tree
                        let in_a_trunk = [IVec3::Y, IVec3::NEG_Y]
                            .iter()
                            .all(|step| block_at(pos + *step) == Some(BlockId::JungleLog));
                        assert!(!in_a_trunk, "a pod in a trunk at {pos}");
                    }
                }
            }
        }
        assert!(pods > 20, "{pods} pods");
    }

    #[test]
    fn a_vine_is_never_placed_at_or_below_the_surface_of_its_column() {
        let generator = WorldGenerator::new(42);
        let chunk_pos = giant_chunk();
        let columns = generator.compute_chunk_columns(chunk_pos.xz());
        let origin = chunk_pos * CHUNK_SIZE;
        let mut placed = 0;
        for column in &columns.columns {
            let (x, z) = (column.x - origin.x, column.z - origin.z);
            if !(0..CHUNK_SIZE).contains(&x) || !(0..CHUNK_SIZE).contains(&z) {
                continue;
            }
            for y in column.height - 1..=column.height + 1 {
                let mut chunk = Chunk::new();
                let pos = IVec3::new(column.x, y, column.z);
                let vine = (pos, BlockId::Vine, BlockDirection::Left);
                place_structure_block(chunk.cells_mut(), origin, &columns, vine);
                let local = pos - origin;
                if !Chunk::contains(local) {
                    continue;
                }
                let expected = (y > column.height).then_some(BlockId::Vine);
                assert_eq!(chunk.get(local).map(|b| b.id), expected, "{pos}");
                placed += usize::from(expected.is_some());
            }
        }
        assert!(placed > 0);
    }

    #[test]
    fn vines_hang_from_something_and_never_into_the_ground() {
        let generator = WorldGenerator::new(42);
        let chunks = std::cell::RefCell::new(HashMap::new());
        let block_at = |pos: IVec3| {
            let chunk_pos = pos.div_euclid(IVec3::splat(CHUNK_SIZE));
            let mut chunks = chunks.borrow_mut();
            let chunk = chunks
                .entry(chunk_pos)
                .or_insert_with(|| generator.generate_chunk(chunk_pos));
            chunk.get(pos - chunk_pos * CHUNK_SIZE).copied()
        };
        let giant = giant_chunk();
        let around_the_giant = (-1..=1).flat_map(|dx| {
            (-1..=1).flat_map(move |dz| (0..=2).map(move |dy| giant + IVec3::new(dx, dy, dz)))
        });
        let mut vines = 0;
        for chunk_pos in sample_chunks().into_iter().chain(around_the_giant) {
            let chunk = generator.generate_chunk(chunk_pos);
            for (local, block) in chunk.iter() {
                if block.id != BlockId::Vine {
                    continue;
                }
                vines += 1;
                let pos = chunk_pos * CHUNK_SIZE + local;
                let column = generator.column(pos.x, pos.z);
                assert!(pos.y > column.height, "a vine in the ground at {pos}");
                let holds = |pos: IVec3, blocks: &[BlockId]| {
                    block_at(pos).is_some_and(|b| blocks.contains(&b.id))
                };
                let wood = [BlockId::JungleLeaves, BlockId::JungleLog];
                let hangs = holds(pos + IVec3::Y, &[BlockId::Vine, wood[0], wood[1]])
                    || holds(pos + block.direction.offset(), &wood);
                assert!(hangs, "a vine hangs from nothing at {pos}");
            }
        }
        assert!(vines > 50, "{vines} vines");
    }

    #[test]
    fn a_higher_rank_wins_whatever_the_order() {
        let ranked = [
            BlockId::Dandelion,
            BlockId::TallGrass,
            BlockId::OakLeaves,
            BlockId::OakLog,
            BlockId::Stone,
        ];
        let cell = IVec3::new(3, 4, 5);
        for (i, low) in ranked.iter().enumerate() {
            for high in &ranked[i + 1..] {
                for order in [[low, high], [high, low]] {
                    let mut chunk = Chunk::new();
                    for block in order {
                        place(
                            chunk.cells_mut(),
                            IVec3::ZERO,
                            cell,
                            *block,
                            BlockDirection::Front,
                        );
                    }
                    assert_eq!(
                        chunk.get(cell).unwrap().id,
                        *high,
                        "{low:?} against {high:?}"
                    );
                }
            }
        }
    }

    /// Times the chunks within 6 of the spawn, the largest render distance a server granted by
    /// default when this was written. Ignored: run it in release, with
    /// `cargo test -p server --release generation_time -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn generation_time_of_a_render_distance() {
        let radius = 6;
        let spawn_chunk = IVec3::new(0, SEA_LEVEL / CHUNK_SIZE, 0);
        let start = std::time::Instant::now();
        let generator = WorldGenerator::new(42);
        let mut count = 0;
        for x in -radius..=radius {
            for y in -radius..=radius {
                for z in -radius..=radius {
                    let chunk_pos = spawn_chunk + IVec3::new(x, y, z);
                    std::hint::black_box(generator.generate_chunk(chunk_pos));
                    count += 1;
                }
            }
        }
        let elapsed = start.elapsed();
        println!(
            "{count} chunks in {elapsed:?}, {:?} per chunk",
            elapsed / count
        );
    }

    fn random<const N: usize>(seed: u32, coords: [i32; N]) -> PositionRandom<N> {
        PositionRandom { seed, coords }
    }

    #[test]
    fn column_random_is_pinned() {
        // The flora of every generated world depends on these: they must not move.
        let pinned = [
            (42, [0, 0], SALT_TREE_ROLL, 0xE83E_6035_A495_EFC6),
            (42, [-1500, 1056], SALT_LEAF + 3, 0x72C8_8AC5_F55C_BD3C),
            (u32::MAX, [7, -7], SALT_FLOWER_ROLL, 0x255C_0451_9D29_2354),
        ];
        for (seed, coords, salt, want) in pinned {
            assert_eq!(random(seed, coords).bits(salt), want, "{coords:?}");
        }
    }

    /// Checks that the hash of `coords` changes with the seed, the salt and each coordinate,
    /// and that reordering the coordinates or stepping diagonally does not collide.
    fn assert_depends_on_every_input<const N: usize>(coords: [i32; N]) {
        let base = random(1, coords).bits(3);
        assert_eq!(base, random(1, coords).bits(3));
        assert_ne!(base, random(1, coords).bits(4));
        assert_ne!(base, random(2, coords).bits(3));
        for axis in 0..N {
            let mut stepped = coords;
            stepped[axis] += 1;
            assert_ne!(base, random(1, stepped).bits(3), "axis {axis}");
            let mut negated = coords;
            negated[axis] = -negated[axis];
            assert_ne!(base, random(1, negated).bits(3), "axis {axis}");
        }
        let mut reversed = coords;
        reversed.reverse();
        assert_ne!(base, random(1, reversed).bits(3));
        let diagonal = coords.map(|c| c + 1);
        assert_ne!(base, random(1, diagonal).bits(3));
    }

    #[test]
    fn position_random_depends_on_every_input_and_nothing_else() {
        assert_depends_on_every_input([5, -7]);
        assert_depends_on_every_input([5, 64, -7]);
    }

    #[test]
    fn position_random_is_roughly_uniform() {
        let mut below_tenth = 0;
        for x in -50..50 {
            for z in -50..50 {
                let column = random(9, [x, z]);
                let cell = random(9, [x, z, x - z]);
                for value in [column.unit(SALT_TREE_ROLL), cell.unit(SALT_TREE_ROLL)] {
                    assert!((0.0..1.0).contains(&value));
                    below_tenth += (value < 0.1) as i32;
                }
                assert!((0..3).contains(&column.below(SALT_TRUNK_HEIGHT, 3)));
            }
        }
        assert!(
            (1800..2200).contains(&below_tenth),
            "{below_tenth} of 20000"
        );
    }

    #[test]
    fn no_one_spawns_beside_a_giant() {
        let generator = WorldGenerator::new(42);
        for giant in giants_of_seed_42() {
            for dx in -1..=2 {
                for dz in -1..=2 {
                    let (x, z) = (giant.x + dx, giant.z + dz);
                    assert_eq!(generator.spawn_height(x, z), None, "({x}, {z})");
                }
            }
        }
    }

    #[test]
    fn no_sky_islet_hangs_over_the_spawn() {
        for seed in [0, 1, 69, 1234, 987_654, 31_337] {
            let generator = WorldGenerator::new(seed);
            let spawn = generator.spawn_position();
            let bodies = generator.bodies();
            for y in spawn.y as i32..400 {
                let point = spawn.with_y(y as f32);
                assert_eq!(bodies.reaching(point), None, "seed {seed}: over {spawn}");
            }
        }
    }

    /// The first sky islet of the world of `generator` in the regions around the origin.
    fn first_islet(generator: &WorldGenerator) -> shared::world::Islet {
        let islets = generator.bodies().islets().expect("a world with islets");
        (-4..4)
            .flat_map(|x| (-4..4).map(move |z| IVec2::new(x, z)))
            .find_map(|region| islets.islet(region))
            .expect("an islet near the origin")
    }

    #[test]
    fn a_sky_islet_is_generated_above_the_heights_of_the_ground_with_its_crystal_at_heart() {
        let generator = WorldGenerator::new(42);
        let islet = first_islet(&generator);
        let body = islet.body;
        let chunk_of = |cell: IVec3| cell.div_euclid(IVec3::splat(CHUNK_SIZE));
        let block_at = |cell: IVec3| {
            let chunk = generator.generate_chunk(chunk_of(cell));
            chunk
                .get(cell.rem_euclid(IVec3::splat(CHUNK_SIZE)))
                .copied()
        };
        // its top, over the heights the ground's chunks stop at
        let top = (body.centre.y..)
            .map(|y| body.centre.with_y(y))
            .take_while(|cell| body.holds_cell(*cell))
            .last()
            .unwrap();
        assert!(top.y > (HIGHEST_SURFACE + STRUCTURE_HEIGHT).max(SEA_LEVEL));
        assert!(block_at(top).is_some(), "{top}");
        // every cell of a line through it is built, and none beyond it below
        for y in body.centre.y - body.half as i32..=top.y {
            let cell = body.centre.with_y(y);
            if body.holds_cell(cell) && (cell - body.centre).abs().max_element() > 1 {
                assert!(block_at(cell).is_some(), "{cell}");
            }
        }
        let under = body
            .centre
            .with_y(body.lowest_cell(body.centre.x, body.centre.z).unwrap() - 1);
        assert!(block_at(under).is_none_or(|block| block.id.get_hitbox() == BlockHitbox::None));
        // the native crystal at its heart, lit, pulling down
        let heart = block_at(body.centre).expect("its heart");
        assert_eq!(
            shared::world::crystals::Crystal::of_block(body.centre, &heart)
                .map(|c| (c.pull, c.lit)),
            Some((shared::gravity::Gravity::Down, true))
        );
        // the ore of the sky in it
        let ore = BlockId::from_name("meteoric_iron_ore").unwrap();
        let (low, high) = body.cell_bounds();
        let mut chunks = HashSet::new();
        for x in (low.x..=high.x).step_by(CHUNK_SIZE as usize) {
            for y in (low.y..=high.y).step_by(CHUNK_SIZE as usize) {
                for z in (low.z..=high.z).step_by(CHUNK_SIZE as usize) {
                    chunks.insert(chunk_of(IVec3::new(x, y, z)));
                }
            }
        }
        chunks.insert(chunk_of(high));
        let ores = chunks
            .iter()
            .map(|pos| generator.generate_chunk(*pos))
            .map(|chunk| chunk.iter().filter(|(_, block)| block.id == ore).count())
            .sum::<usize>();
        assert!(ores > 0);
    }

    #[test]
    fn the_sky_away_from_the_islets_stays_empty() {
        // the corner of an islet's region, at its height: no islet comes near the borders
        let generator = WorldGenerator::new(42);
        let islet = first_islet(&generator);
        let centre = islet.body.centre;
        let region = bodies::region_of(centre.x, centre.z);
        let corner = (region * bodies::REGION + 4).extend(centre.y).xzy();
        let chunk = generator.generate_chunk(corner.div_euclid(IVec3::splat(CHUNK_SIZE)));
        assert!(chunk.is_empty());
    }

    #[test]
    fn the_spawn_stands_on_the_ground_and_not_on_a_tree() {
        use shared::players::{collision::check_player_collision, Player};

        for seed in [0, 1, 69, 1234, 987_654, 31_337] {
            let spawn = spawn_position(seed, &WorldGeneration::default());
            let column = spawn.floor().as_ivec3().with_y(0);
            assert!(
                column.x.abs().max(column.z.abs()) <= SPAWN_SEARCH_RADIUS,
                "seed {seed}: {spawn}"
            );
            // One generator for all the chunks: a new one would lay out the villages again
            let generator = WorldGenerator::new(seed);
            let mut world = ChunkMap::default();
            let spawn_chunk = column.div_euclid(IVec3::splat(CHUNK_SIZE));
            for y in 0..12 {
                for x in -1..=1 {
                    for z in -1..=1 {
                        let pos = spawn_chunk + IVec3::new(x, y, z);
                        world.insert_chunk(pos, generator.generate_chunk(pos));
                    }
                }
            }
            let player = Player::new(0, "p".into(), spawn, Transform::default());
            assert!(
                !check_player_collision(&spawn, &player, &world),
                "seed {seed}: the spawn {spawn} is in a block"
            );
            let below = (spawn - Vec3::Y * (PLAYER_HEIGHT / 2.0 + 0.5))
                .floor()
                .as_ivec3();
            let ground = world.get_block(below).map(|block| block.id);
            assert!(
                ground
                    .is_some_and(|id| id == BlockId::Water
                        || matches!(id.get_hitbox(), BlockHitbox::FullBlock)),
                "seed {seed}: nothing to stand on under {spawn}: {ground:?}"
            );
            assert!(
                !matches!(
                    ground,
                    Some(
                        BlockId::OakLeaves
                            | BlockId::OakLog
                            | BlockId::JungleLeaves
                            | BlockId::JungleLog
                            | BlockId::Cactus
                    )
                ),
                "seed {seed}: spawned on {ground:?}"
            );
            // Nothing above it to stand on: it is the top of the column
            for y in below.y + 1..=(HIGHEST_SURFACE + STRUCTURE_HEIGHT).max(SEA_LEVEL) {
                let block = world.get_block(below.with_y(y)).map(|block| block.id);
                assert!(
                    block
                        .is_none_or(|id| matches!(id.get_hitbox(), BlockHitbox::None)
                            && id != BlockId::Water),
                    "seed {seed}: {block:?} at {y}, above the spawn"
                );
            }
            assert_eq!(
                spawn_position(seed, &WorldGeneration::default()),
                spawn,
                "the spawn depends on the seed only"
            );
        }
    }

    /// A ground of grass over dirt with the options `change` gives it.
    fn ground_with(change: impl FnOnce(&mut shared::world::Ground)) -> shared::world::Ground {
        let mut ground = shared::world::Ground::of(BlockId::Grass, BlockId::Dirt);
        change(&mut ground);
        ground
    }

    /// The biomes of a world of one biome standing everywhere, of `ground`.
    fn biomes_of(ground: shared::world::Ground) -> Arc<Biomes> {
        let def = BiomeDef {
            climate: vec![ClimateBox::default()],
            ground,
            ..BiomeDef::new("test:ground", "Ground")
        };
        Arc::new(Biomes::from_defs(vec![def]).unwrap())
    }

    /// The column `(x, z)` of the biome of `biomes` at `height`, standing `drop` above its
    /// lowest neighbour.
    fn column_of(biomes: &Arc<Biomes>, x: i32, z: i32, height: i32, drop: i32) -> Column {
        let shape = ColumnShape {
            height,
            biome: BiomeId(0),
            depth_in_biome: 1.0,
        };
        Column::new(7, x, z, shape, biomes, drop, 0.0, None)
    }

    /// A ground left out of `column_decorations` is a bare land whose biome asks for a forest.
    #[test]
    fn a_tree_roots_on_every_ground_a_sapling_is_planted_on_in_the_wild() {
        let grounds: Vec<BlockId> = BlockId::all().filter(BlockId::roots_plants).collect();
        assert!(grounds.contains(&BlockId::Grass) && !grounds.contains(&BlockId::Sand));
        for ground in grounds {
            let mut def = BiomeDef::new("test:forest", "Forest");
            def.climate = vec![ClimateBox::default()];
            def.ground = shared::world::Ground::of(ground, BlockId::Dirt);
            def.flora.trees = vec![(Tree::Oak, Chance::flat(1.0))];
            let biomes = Arc::new(Biomes::from_defs(vec![def]).unwrap());
            let column = column_of(&biomes, 5, 9, SEA_LEVEL + 10, 0);
            assert_eq!(column.surface, ground);
            let decorations = column_decorations(&column, &random_of(7, &column));
            assert!(decorations.contains(&Decoration::Tree), "{ground:?}");
        }
    }

    /// A tree or a plant whose biome has no ground for it, or that the others leave no chance, is
    /// written in the files and never seen.
    #[test]
    fn every_tree_and_plant_of_an_atlas_biome_grows_in_it() {
        for def in Biomes::atlas().defs() {
            let flora = &def.flora;
            let biomes = Arc::new(
                Biomes::from_defs(vec![BiomeDef {
                    climate: vec![ClimateBox::default()],
                    altitude_variants: Vec::new(),
                    sub_biomes: Vec::new(),
                    border: None,
                    ..def.clone()
                }])
                .unwrap(),
            );
            let mut trees: HashSet<u8> = (0..flora.trees.len() as u8)
                .filter(|&tree| matches!(flora.trees[usize::from(tree)].0, Tree::Shape(_)))
                .collect();
            let mut plants: HashSet<BlockId> = flora.plants.iter().map(|p| p.block).collect();
            for i in 0..160_000 {
                if trees.is_empty() && plants.is_empty() {
                    break;
                }
                let column = column_of(&biomes, i % 400, i / 400, SEA_LEVEL + 10, 0);
                for decoration in column_decorations(&column, &random_of(7, &column)) {
                    match decoration {
                        Decoration::Shape { tree, .. } => _ = trees.remove(&tree),
                        Decoration::Flower(plant) => _ = plants.remove(&plant),
                        _ => {}
                    }
                }
            }
            assert!(
                trees.is_empty() && plants.is_empty(),
                "{}: trees {trees:?}, {plants:?}",
                def.key
            );
        }
    }

    /// The blocks of the column `column` from `from` to its surface, from the top down.
    fn ground_down(column: &Column, from: i32) -> Vec<BlockId> {
        (from..=column.height)
            .rev()
            .map(|y| terrain_block(y, column, 7, Underground::Shallow).unwrap())
            .collect()
    }

    #[test]
    fn a_ground_whose_options_do_nothing_is_the_ground_of_before() {
        let seed = 42;
        let classic = classic_generator(seed);
        let mut defs = vanilla::definitions();
        for def in &mut defs {
            def.ground.patches.push(shared::world::Patch {
                surface: BlockId::Gravel,
                sub_surface: None,
                share: 0.0,
            });
            def.ground.depth = SUB_SURFACE_DEPTH;
        }
        let settings = WorldGenSettings {
            biomes: BiomeSet::Classic,
            ..Default::default()
        };
        let neutral =
            WorldGenerator::with(seed, &settings, Arc::new(Biomes::from_defs(defs).unwrap()));
        for chunk_pos in sample_chunks() {
            assert_eq!(
                blocks(&neutral.generate_chunk(chunk_pos)),
                blocks(&classic.generate_chunk(chunk_pos)),
                "{chunk_pos}"
            );
        }
    }

    #[test]
    fn patches_of_ground_take_about_their_share_in_patches() {
        let ground = ground_with(|ground| {
            ground.patches = vec![
                shared::world::Patch {
                    surface: BlockId::Gravel,
                    sub_surface: None,
                    share: 0.3,
                },
                shared::world::Patch {
                    surface: BlockId::Cobblestone,
                    sub_surface: Some(BlockId::Stone),
                    share: 0.15,
                },
            ];
        });
        let biomes = biomes_of(ground.clone());
        let side = 320;
        let mut counts: HashMap<(BlockId, BlockId), usize> = HashMap::new();
        let (mut pairs, mut alike) = (0, 0);
        for z in 0..side {
            let mut before = None;
            for x in 0..side {
                let column = column_of(&biomes, x, z, 70, 0);
                let blocks = (column.surface, column.sub_surface);
                *counts.entry(blocks).or_default() += 1;
                if let Some(before) = before {
                    pairs += 1;
                    alike += usize::from(before == blocks);
                }
                before = Some(blocks);
            }
        }
        let total = (side * side) as f32;
        let share_of = |blocks| counts.get(&blocks).copied().unwrap_or(0) as f32 / total;
        let rest = 1.0 - ground.patches.iter().map(|patch| patch.share).sum::<f32>();
        let mut wanted: Vec<((BlockId, BlockId), f32)> = ground
            .patches
            .iter()
            .map(|patch| {
                let sub = patch.sub_surface.unwrap_or(ground.sub_surface);
                ((patch.surface, sub), patch.share)
            })
            .collect();
        wanted.push(((ground.surface, ground.sub_surface), rest));
        for (blocks, share) in wanted {
            let found = share_of(blocks);
            assert!(
                (found - share).abs() < 0.06,
                "{blocks:?}: {found} for {share}"
            );
        }
        assert_eq!(counts.len(), ground.patches.len() + 1, "{counts:?}");
        // in patches, not scattered: most neighbours are alike
        assert!(alike as f32 > 0.75 * pairs as f32, "{alike} of {pairs}");
    }

    #[test]
    fn the_slope_covers_the_steep_faces_only() {
        let slope = BlockId::Gravel;
        let ground = ground_with(|ground| ground.slope = Some(slope));
        let biomes = biomes_of(ground.clone());
        for x in 0..40 {
            let steep = column_of(&biomes, x, 0, 70, ROCK_FACE + 1);
            assert_eq!((steep.surface, steep.sub_surface), (slope, slope));
            let gentle = column_of(&biomes, x, 0, 70, ROCK_FACE);
            assert_eq!(
                (gentle.surface, gentle.sub_surface),
                (ground.surface, ground.sub_surface)
            );
            // nor the beds or the shores
            let bed = column_of(&biomes, x, 0, SEA_LEVEL - 3, ROCK_FACE + 1);
            assert_ne!(bed.surface, slope);
            let shore = column_of(&biomes, x, 0, SEA_LEVEL + 1, ROCK_FACE + 1);
            assert_eq!(shore.surface, BlockId::Sand);
        }
    }

    #[test]
    fn strata_lie_under_the_sub_surface_and_over_the_rock() {
        let ground = ground_with(|ground| {
            ground.surface = BlockId::Sand;
            ground.sub_surface = BlockId::Sand;
            ground.depth = 2;
            ground.strata = vec![
                shared::world::Stratum {
                    block: BlockId::Gravel,
                    depth: 3,
                },
                shared::world::Stratum {
                    block: BlockId::Cobblestone,
                    depth: 1,
                },
            ];
        });
        let biomes = biomes_of(ground.clone());
        let column = column_of(&biomes, 3, 5, 70, 0);
        let mut wanted = vec![ground.surface];
        wanted.extend(std::iter::repeat_n(
            ground.sub_surface,
            ground.depth as usize,
        ));
        for stratum in &ground.strata {
            wanted.extend(std::iter::repeat_n(stratum.block, stratum.depth as usize));
        }
        wanted.extend([BlockId::Stone; 3]);
        let from = column.height + 1 - wanted.len() as i32;
        assert_eq!(ground_down(&column, from), wanted);
        // on the beach, the ground of before
        let shore = column_of(&biomes, 3, 5, SEA_LEVEL, 0);
        let mut before = vec![BlockId::Sand; 1 + SUB_SURFACE_DEPTH as usize];
        before.push(BlockId::Stone);
        let from = shore.height + 1 - before.len() as i32;
        assert_eq!(ground_down(&shore, from), before);
    }

    #[test]
    fn bands_follow_the_height_under_flat_tops_and_on_steep_faces() {
        // blocks the ground of before has nowhere
        let bands = shared::world::Bands {
            from: 66,
            blocks: vec![BlockId::Cobblestone, BlockId::OakPlanks, BlockId::Glass],
        };
        let ground = ground_with(|ground| ground.bands = Some(bands.clone()));
        let biomes = biomes_of(ground.clone());
        for (drop, top_banded) in [(0, false), (ROCK_FACE + 1, true)] {
            let column = column_of(&biomes, 0, 0, 80, drop);
            for y in bands.from - 6..=column.height {
                let block = terrain_block(y, &column, 7, Underground::Shallow).unwrap();
                let banded = y >= bands.from && (y < column.height || top_banded);
                if banded {
                    assert_eq!(Some(block), bands.at(y), "{drop}: {y}");
                } else if y == column.height {
                    assert_eq!(block, column.surface, "{drop}: {y}");
                } else {
                    assert!(!bands.blocks.contains(&block), "{drop}: {y}: {block:?}");
                }
            }
        }
        // a band repeats, one layer each
        let period = bands.blocks.len() as i32;
        for y in bands.from..bands.from + 3 * period {
            assert_eq!(bands.at(y), bands.at(y + period));
        }
        assert_eq!(bands.at(bands.from - 1), None);
        // nothing under the water
        let low = shared::world::Bands {
            from: LOWEST_SURFACE,
            ..bands.clone()
        };
        let biomes = biomes_of(ground_with(|ground| ground.bands = Some(low.clone())));
        let bed = column_of(&biomes, 0, 0, SEA_LEVEL - 2, 0);
        for y in low.from..=SEA_LEVEL {
            let block = terrain_block(y, &bed, 7, Underground::Shallow).unwrap();
            assert!(!low.blocks.contains(&block), "{y}: {block:?}");
        }
    }
}
