//! Dungeons: a ruin with its cellar on the surface, a crypt off the caves, a sanctuary by the
//! lava of the bottom of the world.
//!
//! As the villages, the world is cut into regions, of `REGION` blocks, each holding at most one
//! dungeon of each kind: its place is drawn from the seed and the region and read from the
//! noises alone (`placement`), its plan is laid out whole from layers of characters
//! (`blueprints`), and each chunk it touches places the blocks that fall in it, after the ores.
//! Its hostiles are not born with the chunks, which are loaded well beyond where a hostile
//! despawns: they appear at its `guards` while players are near (`mob::guards`).
//!
//! The lair of the Ember Mother (`lair`), unique, is at the bottom of the world: its region is
//! kept clear of the crypts and the sanctuaries.

use std::collections::HashSet;

use bevy::prelude::*;
use shared::world::depths::Underground;
use shared::world::{
    BlockData, BlockDirection, BlockId, Chunk, Container, MobKind, TerrainNoises, SEA_LEVEL,
};

use super::structure::{fill_container, rotate, rotate_direction, StructureBlocks};
use super::PositionRandom;
use crate::world::caves::Caves;

mod blueprints;
mod great;
mod lair;
mod loot;
mod placement;

use blueprints::{Blueprint, Cell};
pub use lair::Lair;
pub use placement::{region_of, site, REGION};

/// The kinds of dungeons, the three common ones then the great structures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DungeonKind {
    Ruin,
    Crypt,
    Sanctuary,
    /// The great structures (`great`): rare and large, each with a puzzle before its vault.
    /// A temple buried in the sands of the desert.
    Temple,
    /// A fortress fallen to ruin on the mountains, on several floors.
    Fortress,
    /// A city sunk on the sea floor, around a dome that keeps its air.
    SunkenCity,
}

impl DungeonKind {
    pub const ALL: [DungeonKind; 6] = [
        Self::Ruin,
        Self::Crypt,
        Self::Sanctuary,
        Self::Temple,
        Self::Fortress,
        Self::SunkenCity,
    ];
    /// The common dungeons, of which a region that holds a great structure has none.
    pub const COMMON: [DungeonKind; 3] = [Self::Ruin, Self::Crypt, Self::Sanctuary];
    /// The great structures.
    pub const GREAT: [DungeonKind; 3] = [Self::Temple, Self::Fortress, Self::SunkenCity];
    /// Those under the ground, which change no column of the surface.
    pub const UNDERGROUND: [DungeonKind; 2] = [Self::Crypt, Self::Sanctuary];
    /// Those built on the ground, from the columns of the surface or of the sea floor: nothing
    /// grows on them.
    pub const SURFACE: [DungeonKind; 4] =
        [Self::Ruin, Self::Temple, Self::Fortress, Self::SunkenCity];

    /// Its name, as `/locate` takes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ruin => "ruin",
            Self::Crypt => "crypt",
            Self::Sanctuary => "sanctuary",
            Self::Temple => "temple",
            Self::Fortress => "fortress",
            Self::SunkenCity => "sunken_city",
        }
    }

    /// Its name in a sentence: "sunken city".
    pub fn spoken(self) -> String {
        self.name().replace('_', " ")
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether it is one of the great structures.
    pub fn is_great(self) -> bool {
        Self::GREAT.contains(&self)
    }

    /// Whether a chunk whose lowest layer is at `y` may hold a block of such a dungeon, in a
    /// world of `underground`.
    pub fn heights_meet(self, y: i32, underground: Underground) -> bool {
        let heights = placement::heights(self, underground);
        y <= *heights.end() && y + shared::CHUNK_SIZE > *heights.start()
    }
}

/// What the place of a dungeon is read from.
pub struct World<'a> {
    pub seed: u32,
    pub terrain: &'a TerrainNoises,
    pub caves: &'a Caves,
    /// Whether the world has villages, which the ruins keep away from.
    pub villages: bool,
    /// The column of the centre of the lair, if the world has one.
    pub lair: Option<IVec2>,
    /// How deep the world goes.
    pub underground: Underground,
}

/// Where a dungeon stands, before it is laid out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Site {
    /// The floor under its door.
    pub door: IVec3,
    /// The quarter turns from a door facing `-Z`, front toward right.
    pub turns: usize,
}

/// A dungeon as it is built.
pub struct DungeonPlan {
    /// The corners of its cells, inclusive.
    pub min: IVec3,
    pub max: IVec3,
    /// Where its hostiles appear: the cell of their feet, and their kind.
    pub guards: Vec<(IVec3, MobKind)>,
    /// Where its guardian appears, the cell of its feet in its main hall (`mob::guardians`).
    pub guardian: Option<IVec3>,
    blocks: StructureBlocks,
    /// The columns where nothing grows.
    footprint: HashSet<IVec2>,
}

impl DungeonPlan {
    /// Whether nothing grows on the column `(x, z)`.
    pub fn covers(&self, x: i32, z: i32) -> bool {
        self.footprint.contains(&IVec2::new(x, z))
    }

    /// Whether the dungeon has cells between `min` and `max`.
    pub fn touches(&self, min: IVec3, max: IVec3) -> bool {
        self.min.cmple(max).all() && self.max.cmpge(min).all()
    }

    /// Places its blocks that fall in the chunk at `chunk_pos`.
    pub fn place_blocks(&self, chunk: &mut Chunk, chunk_pos: IVec3) {
        self.blocks.place(chunk, chunk_pos);
    }

    /// What its containers in the chunk at `chunk_pos` hold, by their position in the chunk.
    pub fn chunk_containers(
        &self,
        chunk_pos: IVec3,
    ) -> impl Iterator<Item = (IVec3, Container)> + '_ {
        self.blocks.chunk_containers(chunk_pos)
    }
}

/// The dungeon of `kind` laid out at `site`.
pub fn plan_at(world: &World, kind: DungeonKind, site: Site) -> DungeonPlan {
    layout(world, kind, site)
}

/// Air is kept this high above the floor of a ruin, and its foundations go down this far.
const RUIN_CLEAR: i32 = 8;
const RUIN_FOUNDATION: i32 = 6;

/// The salts of the draws of the cells.
const SALT_STONE: u64 = 0x3000;
const SALT_DECAY: u64 = 0x3001;
const SALT_GROUND: u64 = 0x3002;

/// The salt of the draws of the arrows of an ejector.
const SALT_ARROWS: u64 = 0x3003;

fn layout(world: &World, kind: DungeonKind, site: Site) -> DungeonPlan {
    let blueprint = Blueprint::of(kind);
    let seed = world.seed;
    let column_of =
        |x: i32, z: i32| site.door.xz() + rotate(IVec2::new(x - blueprint.door, z), site.turns);
    let block = |id| Some(BlockData::new(id, BlockDirection::Front));
    let (width, depth) = blueprint.size();
    let mut blocks = Vec::new();
    let mut footprint = HashSet::new();
    let corners = [column_of(0, 0), column_of(width - 1, depth - 1)];
    let (low, high) = (corners[0].min(corners[1]), corners[0].max(corners[1]));
    let mut bottom = site.door.y + blueprint.lowest;
    let mut top = bottom + blueprint.layers.len() as i32 - 1;

    if kind == DungeonKind::Ruin {
        for x in low.x..=high.x {
            for z in low.y..=high.y {
                footprint.insert(IVec2::new(x, z));
                for y in site.door.y + 1..=site.door.y + RUIN_CLEAR {
                    blocks.push((IVec3::new(x, y, z), None));
                }
                // down to the ground where it lies lower
                let ground = world.terrain.column_shape(x, z).height;
                for y in (ground + 1).max(site.door.y - RUIN_FOUNDATION)..=site.door.y {
                    blocks.push((IVec3::new(x, y, z), block(BlockId::Cobblestone)));
                }
            }
        }
        bottom = bottom.min(site.door.y - RUIN_FOUNDATION);
        top = top.max(site.door.y + RUIN_CLEAR);
    }

    if let Some(ground) = great::Ground::of(kind) {
        let water_from = top + 1;
        for x in low.x..=high.x {
            for z in low.y..=high.y {
                footprint.insert(IVec2::new(x, z));
                // down to the ground where it lies lower
                let height = world.terrain.column_shape(x, z).height;
                for y in (height + 1).max(site.door.y - ground.depth)..site.door.y {
                    blocks.push((IVec3::new(x, y, z), block(ground.fill)));
                }
                // the sea over a city is clear up to its surface
                if ground.under_water {
                    for y in water_from..=SEA_LEVEL {
                        blocks.push((IVec3::new(x, y, z), block(BlockId::Water)));
                    }
                }
            }
        }
        bottom = bottom.min(site.door.y - ground.depth);
        if ground.under_water {
            top = top.max(SEA_LEVEL);
        }
    }

    let mut containers = Vec::new();
    let mut guards = Vec::new();
    let mut guardian = None;
    for (local, cell) in blueprint.cells() {
        let column = column_of(local.x, local.z);
        let pos = IVec3::new(column.x, site.door.y + blueprint.lowest + local.y, column.y);
        let random = PositionRandom {
            seed,
            coords: [pos.x, pos.y, pos.z],
        };
        // how much of the walls and pillars of a ruin still stands, the same up a column
        let stands = |above: i32| {
            let column = PositionRandom {
                seed,
                coords: [pos.x, pos.z],
            };
            let near = PositionRandom {
                seed,
                coords: [pos.x.div_euclid(3), pos.z.div_euclid(3)],
            };
            above <= 1 + near.below(SALT_DECAY, 4) + column.below(SALT_DECAY, 2)
        };
        let placed = match cell {
            Cell::Leave => continue,
            Cell::Air => None,
            Cell::Guard(mob) => {
                guards.push((pos, mob));
                None
            }
            Cell::Guardian => {
                guardian = Some(pos);
                None
            }
            Cell::Masonry => block(masonry(&random)),
            Cell::Ruined => {
                if !stands(pos.y - site.door.y) {
                    continue;
                }
                block(masonry(&random))
            }
            Cell::Paving => match random.below(SALT_GROUND, 5) {
                0 => block(BlockId::Gravel),
                // the ground shows through
                1 | 2 => continue,
                _ => block(masonry(&random)),
            },
            Cell::Block(id, direction) => {
                Some(BlockData::new(id, rotate_direction(direction, site.turns)))
            }
            Cell::Signal(id, direction, level) => Some(BlockData {
                level,
                ..BlockData::new(id, rotate_direction(direction, site.turns))
            }),
            Cell::Ejector(direction, arming) => {
                containers.push((pos, arming.fill(&random, SALT_ARROWS)));
                let facing = rotate_direction(direction, site.turns);
                blocks.push((pos, Some(BlockData::new(BlockId::Ejector, facing))));
                continue;
            }
            Cell::Vault => {
                containers.push((pos, fill_container(seed, pos, loot::vault(kind))));
                blocks.push((pos, block(BlockId::Chest)));
                continue;
            }
        };
        if placed.is_some_and(|block| block.id.is_container()) {
            containers.push((pos, fill_container(seed, pos, loot::table(kind))));
        }
        blocks.push((pos, placed));
    }
    DungeonPlan {
        min: IVec3::new(low.x, bottom, low.y),
        max: IVec3::new(high.x, top, high.y),
        guards,
        guardian,
        blocks: StructureBlocks::new(blocks, containers),
        footprint,
    }
}

/// The stone of a wall, worn unevenly.
fn masonry(random: &PositionRandom<3>) -> BlockId {
    match random.below(SALT_STONE, 10) {
        0..=3 => BlockId::Cobblestone,
        4 => BlockId::Slate,
        _ => BlockId::HewnStone,
    }
}

#[cfg(test)]
mod tests {
    use super::super::WorldGenerator;
    use super::*;
    use shared::world::ChunkMap;
    use shared::CHUNK_SIZE;
    use std::collections::HashMap;

    /// The plans of `kind` in the regions around the origin of the world of `generator`.
    fn plans(generator: &WorldGenerator, kind: DungeonKind) -> Vec<std::sync::Arc<DungeonPlan>> {
        (-6..6)
            .flat_map(|x| (-6..6).map(move |z| IVec2::new(x, z)))
            .filter_map(|region| generator.dungeon(kind, region))
            .collect()
    }

    /// The positions of the chunks `plan` touches.
    fn chunks_of(plan: &DungeonPlan) -> Vec<IVec3> {
        let side = IVec3::splat(CHUNK_SIZE);
        let (first, last) = (plan.min.div_euclid(side), plan.max.div_euclid(side));
        let mut positions = Vec::new();
        for x in first.x..=last.x {
            for y in first.y..=last.y {
                for z in first.z..=last.z {
                    positions.push(IVec3::new(x, y, z));
                }
            }
        }
        positions
    }

    /// Checks that `plan`, a dungeon of `kind` in the world of `generator`, is built whole
    /// whatever the order of its chunks, its guards and its guardian with room, its containers
    /// filled; returns its chunks.
    fn built_whole(
        generator: &WorldGenerator,
        backwards: &WorldGenerator,
        kind: DungeonKind,
        plan: &DungeonPlan,
    ) -> HashMap<IVec3, Chunk> {
        let side = IVec3::splat(CHUNK_SIZE);
        let positions = chunks_of(plan);
        let made: HashMap<IVec3, Chunk> = positions
            .iter()
            .rev()
            .map(|&pos| (pos, backwards.generate_chunk(pos)))
            .collect();
        for (pos, chunk) in &made {
            assert!(generator.generate_chunk(*pos) == *chunk, "{kind:?} {pos}");
        }
        // the last block of a cell wins
        let mut wanted = HashMap::new();
        wanted.extend(plan.blocks.all());
        for (pos, block) in wanted {
            let chunk = &made[&pos.div_euclid(side)];
            assert_eq!(
                chunk.get(pos.rem_euclid(side)),
                block.as_ref(),
                "{kind:?} {pos}"
            );
        }
        // its guards have a floor, and room
        assert!(!plan.guards.is_empty());
        let at = |pos: IVec3| made[&pos.div_euclid(side)].get(pos.rem_euclid(side));
        for (feet, _) in &plan.guards {
            assert!(at(*feet - IVec3::Y).is_some(), "{kind:?} {feet}");
            assert!(at(*feet).is_none() && at(*feet + IVec3::Y).is_none());
        }
        // its guardian too, three cells tall, and a floor it may stand on
        let feet = plan.guardian.expect("a guardian");
        assert!(at(feet - IVec3::Y).is_some(), "{kind:?} {feet}");
        for up in 0..3 {
            assert!(at(feet + IVec3::Y * up).is_none(), "{kind:?} {feet} +{up}");
        }
        // its containers are filled, the same ones again
        let mut filled = 0;
        for &pos in &positions {
            let contents = generator.chunk_containers(pos);
            assert_eq!(contents, backwards.chunk_containers(pos));
            for (local, container) in contents {
                assert!(made[&pos].get(local).unwrap().id.is_container());
                filled += usize::from(!container.is_empty());
            }
        }
        assert!(filled >= 2, "{kind:?}: {filled} containers hold something");
        made
    }

    #[test]
    fn a_dungeon_is_built_whole_whatever_the_order_of_its_chunks() {
        for kind in DungeonKind::COMMON {
            let generator = WorldGenerator::new(42);
            let found = plans(&generator, kind);
            assert!(found.len() >= 10, "{kind:?}: {} in 144", found.len());
            built_whole(&generator, &WorldGenerator::new(42), kind, &found[0]);
        }
    }

    /// The great structure of `kind` nearest to the origin of the world of `generator`, within
    /// `rings` regions, and its region.
    fn great_plan(
        generator: &WorldGenerator,
        kind: DungeonKind,
        rings: i32,
    ) -> Option<(IVec2, std::sync::Arc<DungeonPlan>)> {
        (0..=rings).find_map(|ring| {
            (-ring..=ring)
                .flat_map(|x| (-ring..=ring).map(move |z| IVec2::new(x, z)))
                .filter(|region| region.abs().max_element() == ring)
                .find_map(|region| Some((region, generator.dungeon(kind, region)?)))
        })
    }

    /// What the signal does in `world` in `ticks`, its chunks loaded, with `feet` standing.
    fn signal(
        world: &mut ChunkMap,
        chunks: &[IVec3],
        changed: &[IVec3],
        feet: Vec<Vec3>,
        ticks: u32,
    ) -> shared::world::signal::SignalEffects {
        use shared::world::signal::{SignalContext, SignalSim};
        let mut sim = SignalSim::default();
        for &chunk in chunks {
            sim.load_chunk(world, chunk);
        }
        for &pos in changed {
            sim.notify(world, pos);
        }
        let context = SignalContext { feet, daylight: 0 };
        let mut all = shared::world::signal::SignalEffects::default();
        for _ in 0..ticks {
            all.ejected.extend(sim.step(world, &context).ejected);
        }
        all
    }

    #[test]
    fn each_great_structure_is_built_whole_and_its_puzzle_opens_its_vault() {
        let named = |name: &str| BlockId::from_name(name).unwrap();
        let (shut, open) = (named("vault_door"), named("open_vault_door"));
        for kind in DungeonKind::GREAT {
            let generator = WorldGenerator::new(42);
            let (region, plan) = great_plan(&generator, kind, 24).expect("one within 24 regions");
            // no common dungeon shares its region
            for common in DungeonKind::COMMON {
                assert!(generator.dungeon(common, region).is_none(), "{kind:?}");
            }
            let made = built_whole(&generator, &WorldGenerator::new(42), kind, &plan);
            let positions: Vec<IVec3> = made.keys().copied().collect();
            let mut world = ChunkMap::default();
            for (pos, chunk) in made {
                world.insert_chunk(pos, chunk);
            }
            for &pos in &positions {
                for (local, container) in generator.chunk_containers(pos) {
                    world.insert_container(pos * CHUNK_SIZE + local, container);
                }
            }
            let find = |id: BlockId| {
                let mut found = Vec::new();
                for x in plan.min.x..=plan.max.x {
                    for y in plan.min.y..=plan.max.y {
                        for z in plan.min.z..=plan.max.z {
                            let pos = IVec3::new(x, y, z);
                            if world.get_block(pos).is_some_and(|block| block.id == id) {
                                found.push(pos);
                            }
                        }
                    }
                }
                found
            };
            let door = find(shut);
            assert_eq!(door.len(), 1, "{kind:?}");
            let door = door[0];
            let levers = find(BlockId::Lever);
            let plates = find(BlockId::PressurePlate);
            // left alone, the door stays shut
            let mut still = world.clone();
            signal(&mut still, &positions, &[], Vec::new(), 40);
            assert_eq!(still.get_block(door).map(|b| b.id), Some(shut), "{kind:?}");
            // each lever alone: which open the door, and what the others do
            let mut opening = 0;
            let mut traps = 0;
            for &lever in &levers {
                let mut tried = world.clone();
                let mut on = *tried.get_block(lever).unwrap();
                on.level |= shared::world::signal::state::ON;
                tried.set_block(lever, on);
                let effects = signal(&mut tried, &positions, &[lever], Vec::new(), 40);
                if tried.get_block(door).map(|b| b.id) == Some(open) {
                    opening += 1;
                } else {
                    let water = (-2..=2).any(|dx| {
                        (-2..=2).any(|dz| {
                            (-1..=1).any(|dy| {
                                let pos = lever + IVec3::new(dx, dy, dz);
                                tried.get_block(pos).is_some_and(|b| b.id == BlockId::Water)
                                    && world.get_block(pos).is_none()
                            })
                        })
                    });
                    let shot = effects.ejected.iter().any(|ejection| ejection.shot);
                    assert!(
                        shot || water,
                        "{kind:?}: the lever at {lever} sets off no trap"
                    );
                    traps += 1;
                }
            }
            match kind {
                // only the lever inside opens it; the plate of the niche, an item on it
                DungeonKind::Fortress => {
                    assert_eq!((opening, traps), (1, 0));
                    assert_eq!(plates.len(), 1);
                    let mut weighed = world.clone();
                    let item = plates[0].as_vec3() + Vec3::new(0.5, 0.1, 0.5);
                    signal(&mut weighed, &positions, &[], vec![item], 40);
                    let opened = weighed.get_block(door).map(|b| b.id);
                    assert_eq!(opened, Some(open), "an item on the plate opens it");
                }
                // the right lever and the one inside; the three others are traps
                _ => assert_eq!((opening, traps), (2, 3), "{kind:?}"),
            }
            // the plates of the temple's corridor shoot arrows
            if kind == DungeonKind::Temple {
                assert_eq!(plates.len(), 4);
                let mut stepped = world.clone();
                let feet = plates[0].as_vec3() + Vec3::new(0.5, 0.05, 0.5);
                let effects = signal(&mut stepped, &positions, &[], vec![feet], 10);
                assert!(effects.ejected.iter().any(|ejection| ejection.shot));
            }
            // its vault holds the scrolls and the diamonds
            let vault: usize = positions
                .iter()
                .flat_map(|&pos| generator.chunk_containers(pos))
                .filter(|(_, container)| {
                    container
                        .slots
                        .iter()
                        .flatten()
                        .any(|stack| stack.item_id == shared::world::ItemId::Diamond)
                })
                .count();
            assert!(vault >= 2, "{kind:?}: {vault} chests with diamonds");
        }
    }

    #[test]
    fn a_great_structure_keeps_away_from_the_regions_a_world_generated_before() {
        let generator = WorldGenerator::new(42);
        let (region, _) = great_plan(&generator, DungeonKind::Temple, 24).unwrap();
        let settings = shared::world::WorldGenSettings {
            great_structures: Some(vec![region.to_array()]),
            ..Default::default()
        };
        let kept = WorldGenerator::with(42, &settings, shared::world::Biomes::classic());
        assert!(kept.dungeon(DungeonKind::Temple, region).is_none());
        // a world not measured yet has none
        let settings = shared::world::WorldGenSettings {
            great_structures: None,
            ..Default::default()
        };
        let unmeasured = WorldGenerator::with(42, &settings, shared::world::Biomes::classic());
        for kind in DungeonKind::GREAT {
            assert!(great_plan(&unmeasured, kind, 8).is_none(), "{kind:?}");
        }
        // the common dungeons are as they were, where none is
        for x in -4..4 {
            for z in -4..4 {
                let region = IVec2::new(x, z);
                let great = DungeonKind::GREAT
                    .iter()
                    .any(|&great| generator.dungeon_site(great, region).is_some());
                for kind in DungeonKind::COMMON {
                    let door = |g: &WorldGenerator| g.dungeon_site(kind, region).map(|s| s.door);
                    if !great {
                        assert_eq!(door(&generator), door(&unmeasured), "{kind:?} {region}");
                    }
                }
            }
        }
    }

    #[test]
    fn each_kind_lies_at_its_depth_and_a_world_saved_before_has_none() {
        let generator = WorldGenerator::new(7);
        for kind in DungeonKind::ALL {
            let heights = placement::heights(kind, generator.underground());
            let great = great_plan(&generator, kind, 16).filter(|_| kind.is_great());
            for plan in plans(&generator, kind)
                .into_iter()
                .chain(great.map(|(_, plan)| plan))
            {
                assert!(heights.contains(&plan.min.y), "{kind:?} {}", plan.min);
                assert!(heights.contains(&plan.max.y), "{kind:?} {}", plan.max);
                let inside = IVec2::splat(super::super::STRUCTURE_MARGIN);
                assert_eq!(
                    region_of(plan.min.x - inside.x, plan.min.z - inside.y),
                    region_of(plan.max.x + inside.x, plan.max.z + inside.y)
                );
            }
        }
        let settings = shared::world::WorldGenSettings::legacy();
        let before = WorldGenerator::with(7, &settings, shared::world::Biomes::classic());
        for kind in DungeonKind::ALL {
            assert!(plans(&before, kind).is_empty());
        }
    }
}
