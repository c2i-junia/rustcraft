//! Random block ticks, and the fires' own ticks, simulated by the server only: the cells they
//! change reach the clients as block updates, and are saved, like the blocks changed by the
//! players. What a block does on its tick is shared (`shared::world::ticks::random_tick`): fire,
//! lava, crops, berries, cisterns and campfires in the rain; the server only shapes the tree a
//! sapling grows into, from its generator. The cells drawn whose block a mod registered are
//! also queued for the mods (`ServerWorldMap::mod_ticks`, `mods::tick_system`).

use bevy::platform::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

use bevy::prelude::*;
use rand::Rng;
use shared::{
    messages::PlayerId,
    players::Player,
    world::{
        growth::{is_sapling, next_stage, SAPLING_ODDS},
        render_distance_offsets,
        ticks::random_tick,
        ticks::BlockChange,
        ticks::TickContext,
        ticks::RANDOM_TICKS_PER_SECTION,
        world_position_to_chunk_position, BlockData, BlockId, ChunkMap, ToolKind, WeatherKind,
        WorldRules,
    },
    CHUNK_SIZE,
};

use super::data::ServerWorldMap;
use super::generation::{sapling_trees, Blocks};
use super::rooms::Rooms;
use super::weather::ServerWeather;
use crate::mods::Mods;

/// How far from a player, in chunks, the blocks get random ticks: a cube of 9 chunks a side
/// around its chunk, or its render distance when lower.
pub const SIMULATION_DISTANCE: i32 = 4;
/// Most fires that tick in one tick of the server. The others wait for the next, so that a
/// forest on fire does not stall a tick.
pub const MAX_FIRE_UPDATES: usize = 64;
/// The ticks between two ticks of a fire, as Minecraft's: a random tick, which a cell gets once
/// in 1365 ticks on average, would leave it still for a minute.
const FIRE_TICK_INTERVAL: RangeInclusive<u32> = 30..=40;

/// The fires the server knows, and the ticks each has left before its next tick.
///
/// They are not saved: a fire loaded with its chunk waits for a random tick to land on it, a
/// minute on average, before it is scheduled again.
#[derive(Resource, Default)]
pub struct BlockTicks {
    fires: HashMap<IVec3, u32>,
}

/// Gives the blocks near the players their random ticks, and the fires their own: the one
/// system of the blocks that change by themselves. The cells drawn whose block a mod registered
/// are queued for the mods, before the game's rule runs on them.
pub fn block_ticks_system(
    mut ticks: ResMut<BlockTicks>,
    mut world_map: ResMut<ServerWorldMap>,
    weather: Res<ServerWeather>,
    mods: Option<Res<Mods>>,
    (rules, rooms): (Option<Res<WorldRules>>, Option<Res<Rooms>>),
) {
    let vacuum = super::rules::rules_of(rules.as_deref()).vacuum;
    let rooms = rooms.as_deref();
    let breathes = |chunks: &ChunkMap, pos: IVec3| {
        super::rooms::breathable_at(chunks, vacuum, rooms, pos.as_vec3() + Vec3::splat(0.5))
    };
    let context = TickContext {
        raining: weather.kind != WeatherKind::Clear,
    };
    let ServerWorldMap {
        chunks,
        players,
        render_distances,
        dropped_items,
        mod_ticks,
        ..
    } = &mut *world_map;
    let radius = |id| render_distances.get(id).min(SIMULATION_DISTANCE);
    let scripted = |id| mods.as_ref().is_some_and(|mods| mods.ticks_block(id));
    let fallen = ticks.tick(
        chunks,
        players,
        radius,
        breathes,
        (&context, (scripted, mod_ticks)),
        &mut rand::thread_rng(),
    );
    for pos in fallen {
        let apple = shared::world::ItemStack {
            item_id: shared::world::ItemId::Apple,
            item_type: shared::world::ItemId::Apple.get_default_type(),
            nb: 1,
        };
        dropped_items.spawn(shared::world::DroppedItem::new(
            apple,
            pos.as_vec3() + Vec3::new(0.5, -0.3, 0.5),
            Vec3::ZERO,
        ));
    }
}

/// One random tick in this many on the leaves of an apple tree with air under them lets an
/// apple fall.
pub const APPLE_ODDS: u32 = 24;

/// The chunks near the players, where the world is simulated: the loaded chunks within
/// `radius` of a player (a cube, see `render_distance_offsets`), each once, but the chunks of
/// air only.
pub fn chunks_near_players(
    chunks: &ChunkMap,
    players: &HashMap<PlayerId, Player>,
    radius: impl Fn(PlayerId) -> i32,
) -> HashSet<IVec3> {
    let mut around = HashSet::new();
    for (&id, player) in players {
        let centre = world_position_to_chunk_position(player.position);
        around.extend(
            render_distance_offsets(radius(id))
                .iter()
                .map(|offset| centre + *offset)
                .filter(|&chunk_pos| {
                    chunks
                        .chunk(chunk_pos)
                        .is_some_and(|chunk| chunk.uniform() != Some(None))
                }),
        );
    }
    around
}

/// The cells that get a random tick in this tick: `RANDOM_TICKS_PER_SECTION` drawn in each
/// chunk near the players. `BlockTicks::tick` draws them as it goes, but not in the chunks that
/// hold no block a random tick acts on.
#[cfg(test)]
fn random_tick_cells(
    chunks: &ChunkMap,
    players: &HashMap<PlayerId, Player>,
    radius: impl Fn(PlayerId) -> i32,
    rng: &mut impl Rng,
) -> Vec<IVec3> {
    let mut cells = Vec::new();
    for chunk_pos in chunks_near_players(chunks, players, radius) {
        for _ in 0..RANDOM_TICKS_PER_SECTION {
            cells.push(chunk_pos * CHUNK_SIZE + random_local(rng));
        }
    }
    cells
}

/// A cell of a chunk drawn at random, from its corner.
fn random_local(rng: &mut impl Rng) -> IVec3 {
    IVec3::new(
        rng.gen_range(0..CHUNK_SIZE),
        rng.gen_range(0..CHUNK_SIZE),
        rng.gen_range(0..CHUNK_SIZE),
    )
}

/// Whether a random tick does something to a block `id`, by the rules of the game: those of
/// `shared::world::ticks::random_tick` (fire, lava, the crops, the berries, the cisterns and the
/// campfires, `growth::growth_tick`) and those of the server (the saplings, the leaves of the
/// apple trees). Any other block, and air, a random tick leaves alone: a rule for a new block
/// must be added here, or its chunks get no random tick. The blocks of the mods are told apart
/// by `Mods::ticks_block`.
fn acts_on_random_tick(id: BlockId) -> bool {
    matches!(
        id,
        BlockId::Fire
            | BlockId::Lava
            | BlockId::BerryBush
            | BlockId::RainCistern
            | BlockId::Campfire
            | BlockId::AppleLeaves
    ) || is_sapling(id)
        || next_stage(id).is_some()
}

/// Whether a random tick grows the plant `id`: a crop, a berry bush or a sapling.
fn grows(id: BlockId) -> bool {
    id == BlockId::BerryBush || is_sapling(id) || next_stage(id).is_some()
}

/// Grows the first of the trees of the sapling at `pos` (`sapling_trees`) whose trunk has room,
/// if any. It takes no block but the sapling: a trunk that starts under the ground, so as to
/// stand on a slope, grows there only where there is none.
pub(crate) fn grow_tree(chunks: &mut ChunkMap, pos: IVec3, sapling: BlockId, seed: u32) {
    let is_log = |id: BlockId| id.is_mined_faster_by(ToolKind::Axe);
    let has_room = |tree: &Blocks| {
        tree.iter().all(|(at, id, _)| {
            !is_log(*id) || *at == pos || at.y < pos.y || chunks.get_block(*at).is_none()
        })
    };
    let trees = sapling_trees(sapling, pos, seed);
    let Some(tree) = trees.into_iter().find(has_room) else {
        return;
    };
    chunks.remove_block(pos);
    for (at, id, direction) in tree {
        if chunks.get_block(at).is_none() {
            chunks.set_block(at, BlockData::new(id, direction));
        }
    }
}

fn is_fire(chunks: &ChunkMap, pos: IVec3) -> bool {
    chunks
        .get_block(pos)
        .is_some_and(|block| block.id == BlockId::Fire)
}

impl BlockTicks {
    /// One tick: schedules the fires lit since the last one, gives the random ticks, then ticks
    /// up to `MAX_FIRE_UPDATES` of the fires whose time has come. A plant grows only where it
    /// `breathes` (`rooms`). The cells of the random ticks whose block is `scripted` go to
    /// `queued` with their block. Returns the leaves of the apple trees an apple falls from.
    fn tick(
        &mut self,
        chunks: &mut ChunkMap,
        players: &HashMap<PlayerId, Player>,
        radius: impl Fn(PlayerId) -> i32,
        breathes: impl Fn(&ChunkMap, IVec3) -> bool,
        (context, (scripted, queued)): (
            &TickContext,
            (impl Fn(BlockId) -> bool, &mut Vec<(IVec3, BlockId)>),
        ),
        rng: &mut impl Rng,
    ) -> Vec<IVec3> {
        let mut fallen = Vec::new();
        // Lit by a player during this tick
        let lit: Vec<IVec3> = chunks
            .changed_blocks()
            .filter(|&pos| is_fire(chunks, pos))
            .collect();
        for pos in lit {
            self.schedule(pos, rng);
        }

        // A chunk that holds no block a random tick acts on, the most of them (stone, dirt,
        // water), is passed over without drawing its cells: looked at as it comes, after the
        // changes of the chunks before it
        let acts = |block: Option<&BlockData>| {
            block.is_some_and(|block| acts_on_random_tick(block.id) || scripted(block.id))
        };
        for chunk_pos in chunks_near_players(chunks, players, radius) {
            if !chunks
                .chunk(chunk_pos)
                .is_some_and(|chunk| chunk.may_hold(acts))
            {
                continue;
            }
            for _ in 0..RANDOM_TICKS_PER_SECTION {
                let local = random_local(rng);
                let pos = chunk_pos * CHUNK_SIZE + local;
                // Air does nothing
                let Some(block) = chunks
                    .chunk(chunk_pos)
                    .and_then(|chunk| chunk.get(local))
                    .copied()
                else {
                    continue;
                };
                if scripted(block.id) {
                    queued.push((pos, block.id));
                }
                // a crop, a berry bush or a sapling grows only where the air can be breathed
                if grows(block.id) && !breathes(chunks, pos) {
                    continue;
                }
                if block.id == BlockId::Fire {
                    // a fire found here is ticked on its schedule, never twice
                    self.schedule(pos, rng);
                    continue;
                }
                if is_sapling(block.id) {
                    if rng.gen_ratio(1, SAPLING_ODDS) {
                        grow_tree(chunks, pos, block.id, rng.gen());
                    }
                    continue;
                }
                if block.id == BlockId::AppleLeaves {
                    if chunks.get_block(pos - IVec3::Y).is_none() && rng.gen_ratio(1, APPLE_ODDS) {
                        fallen.push(pos);
                    }
                    continue;
                }
                for change in random_tick(chunks, pos, context, rng) {
                    self.apply(chunks, change, rng);
                }
            }
        }

        let mut due = Vec::new();
        for (&pos, ticks_left) in &mut self.fires {
            *ticks_left = ticks_left.saturating_sub(1);
            if *ticks_left == 0 && due.len() < MAX_FIRE_UPDATES {
                due.push(pos);
            }
        }
        for pos in due {
            self.fires.remove(&pos);
            if !is_fire(chunks, pos) {
                continue;
            }
            for change in random_tick(chunks, pos, context, rng) {
                self.apply(chunks, change, rng);
            }
        }
        fallen
    }

    /// Makes the fire at `pos` tick in `FIRE_TICK_INTERVAL` ticks, unless it is scheduled.
    fn schedule(&mut self, pos: IVec3, rng: &mut impl Rng) {
        self.fires
            .entry(pos)
            .or_insert_with(|| rng.gen_range(FIRE_TICK_INTERVAL));
    }

    /// Applies `change`, and schedules the fire it lights or keeps.
    fn apply(&mut self, chunks: &mut ChunkMap, change: BlockChange, rng: &mut impl Rng) {
        match change.block {
            Some(block) => {
                chunks.set_block(change.pos, block);
                if block.id == BlockId::Fire {
                    self.schedule(change.pos, rng);
                }
            }
            None => {
                chunks.remove_block(change.pos);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, SeedableRng};
    use shared::world::{chunk_distance, global_block_to_chunk_pos, BlockData, BlockDirection};

    /// A stone floor whose top is at y = 0, over chunks x and z from -2 to 5.
    fn floor() -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::splat(95));
        world.fill_box(
            IVec3::new(-32, -16, -32),
            IVec3::new(95, 0, 95),
            BlockId::Stone,
        );
        world.take_changed_blocks();
        world
    }

    fn player_at(position: Vec3) -> HashMap<PlayerId, Player> {
        HashMap::from([(
            1,
            Player {
                id: 1,
                position,
                ..Default::default()
            },
        )])
    }

    fn fire(age: u8) -> BlockData {
        BlockData {
            level: age,
            ..BlockData::new(BlockId::Fire, BlockDirection::Front)
        }
    }

    fn age(world: &ChunkMap, pos: IVec3) -> Option<u8> {
        world
            .get_block(pos)
            .filter(|block| block.id == BlockId::Fire)
            .map(|block| block.level)
    }

    #[test]
    fn random_ticks_fall_in_the_chunks_near_a_player_four_per_chunk_but_air() {
        let world = floor();
        let players = player_at(Vec3::new(8.0, 4.0, 8.0));
        let cells = random_tick_cells(
            &world,
            &players,
            |_| SIMULATION_DISTANCE,
            &mut StdRng::seed_from_u64(1),
        );
        let mut per_chunk: HashMap<IVec3, usize> = HashMap::new();
        for cell in &cells {
            *per_chunk
                .entry(global_block_to_chunk_pos(cell))
                .or_default() += 1;
        }
        // Only the floor's chunks, y = -1 and 0, from x and z = -2 (the floor's edge) to 4
        assert_eq!(per_chunk.len(), 7 * 7 * 2);
        for (chunk, count) in per_chunk {
            assert!(
                chunk_distance(chunk, IVec3::ZERO) <= SIMULATION_DISTANCE,
                "{chunk}"
            );
            assert!(chunk.y == 0 || chunk.y == -1, "{chunk}: air");
            assert_eq!(count, RANDOM_TICKS_PER_SECTION);
        }
        // A lower render distance narrows them
        let near = random_tick_cells(&world, &players, |_| 1, &mut StdRng::seed_from_u64(1));
        assert_eq!(near.len(), 3 * 3 * 2 * RANDOM_TICKS_PER_SECTION);
    }

    #[test]
    fn the_blocks_of_the_mods_are_queued_in_chunks_that_hold_nothing_else_to_tick() {
        let mut world = floor();
        let players = player_at(Vec3::new(8.0, 4.0, 8.0));
        let mut ticks = BlockTicks::default();
        let mut rng = StdRng::seed_from_u64(2);
        let mut queued = Vec::new();
        // Stone only: no random tick does anything
        ticks.tick(
            &mut world,
            &players,
            |_| SIMULATION_DISTANCE,
            |_: &ChunkMap, _| true,
            (&TickContext::default(), (|_| false, &mut queued)),
            &mut rng,
        );
        assert!(queued.is_empty());
        assert!(world.take_changed_blocks().is_empty());
        // The stone of a mod: the cells drawn in each chunk of the floor
        ticks.tick(
            &mut world,
            &players,
            |_| SIMULATION_DISTANCE,
            |_: &ChunkMap, _| true,
            (
                &TickContext::default(),
                (|id| id == BlockId::Stone, &mut queued),
            ),
            &mut rng,
        );
        assert!(!queued.is_empty());
        assert!(queued.iter().all(|&(pos, id)| id == BlockId::Stone
            && world.get_block(pos).map(|block| block.id) == Some(BlockId::Stone)));
    }

    #[test]
    fn an_apple_falls_from_the_leaves_of_an_apple_tree_with_air_under_them() {
        let mut world = floor();
        let leaves = field(&mut world, BlockId::AppleLeaves, IVec3::new(32, 4, 32));
        let players = player_at(Vec3::new(40.0, 4.0, 40.0));
        let mut ticks = BlockTicks::default();
        let mut rng = StdRng::seed_from_u64(8);
        let mut fallen = Vec::new();
        for _ in 0..3000 {
            fallen.extend(ticks.tick(
                &mut world,
                &players,
                |_| SIMULATION_DISTANCE,
                |_: &ChunkMap, _| true,
                (&TickContext::default(), (|_| false, &mut Vec::new())),
                &mut rng,
            ));
        }
        assert!(!fallen.is_empty());
        assert!(fallen.iter().all(|pos| leaves.contains(pos)));
    }

    /// Runs `ticks` ticks with a player in the middle of the floor, each followed by the
    /// broadcast that empties the log.
    fn run(ticks: &mut BlockTicks, world: &mut ChunkMap, count: u32, rng: &mut StdRng) {
        let players = player_at(Vec3::new(40.0, 4.0, 40.0));
        for _ in 0..count {
            ticks.tick(
                world,
                &players,
                |_| SIMULATION_DISTANCE,
                |_: &ChunkMap, _| true,
                (&TickContext::default(), (|_| false, &mut Vec::new())),
                rng,
            );
            world.take_changed_blocks();
        }
    }

    #[test]
    fn a_fire_lit_by_a_player_ticks_within_two_seconds() {
        let mut world = floor();
        let mut ticks = BlockTicks::default();
        let mut rng = StdRng::seed_from_u64(3);
        let pos = IVec3::new(40, 1, 40);
        world.set_block(pos, fire(0));
        run(&mut ticks, &mut world, 1, &mut rng);
        assert_eq!(age(&world, pos), Some(0));
        run(&mut ticks, &mut world, *FIRE_TICK_INTERVAL.end(), &mut rng);
        assert_eq!(age(&world, pos), Some(1));
        // and again, until it goes out on the stone
        run(
            &mut ticks,
            &mut world,
            20 * FIRE_TICK_INTERVAL.end(),
            &mut rng,
        );
        assert_eq!(age(&world, pos), None);
        assert!(ticks.fires.is_empty());
    }

    #[test]
    fn at_most_64_fires_tick_in_a_tick_and_the_others_in_the_next() {
        let mut world = floor();
        let mut ticks = BlockTicks::default();
        let cells: Vec<IVec3> = (0..100)
            .map(|i| IVec3::new(i % 10 * 2, 1, i / 10 * 2))
            .collect();
        for &pos in &cells {
            world.set_block(pos, fire(0));
            ticks.fires.insert(pos, 1);
        }
        world.take_changed_blocks();
        let mut rng = StdRng::seed_from_u64(5);

        run(&mut ticks, &mut world, 1, &mut rng);
        let aged = || {
            cells
                .iter()
                .filter(|&&pos| age(&world, pos) == Some(1))
                .count()
        };
        assert_eq!(aged(), MAX_FIRE_UPDATES);
        run(&mut ticks, &mut world, 1, &mut rng);
        assert_eq!(
            cells
                .iter()
                .filter(|&&pos| age(&world, pos) == Some(1))
                .count(),
            100
        );
    }

    /// What the blocks at `cells` are after `count` ticks with a player in chunk (0, 0, 2) of the
    /// floor, under `context`.
    fn grown(
        world: &mut ChunkMap,
        cells: &[IVec3],
        count: u32,
        context: TickContext,
    ) -> Vec<Option<BlockId>> {
        let players = player_at(Vec3::new(8.0, 4.0, 40.0));
        let mut ticks = BlockTicks::default();
        let mut rng = StdRng::seed_from_u64(21);
        for _ in 0..count {
            ticks.tick(
                world,
                &players,
                |_| SIMULATION_DISTANCE,
                |_: &ChunkMap, _| true,
                (&context, (|_| false, &mut Vec::new())),
                &mut rng,
            );
            world.take_changed_blocks();
        }
        cells
            .iter()
            .map(|&pos| world.get_block(pos).map(|block| block.id))
            .collect()
    }

    /// A field of `id` on the floor near the player (tilled soil under a crop), and its cells.
    fn field(world: &mut ChunkMap, id: BlockId, around: IVec3) -> Vec<IVec3> {
        let cells: Vec<IVec3> = (0..8)
            .flat_map(|x| (0..8).map(move |z| around + IVec3::new(x * 2, 1, z * 2)))
            .collect();
        for &pos in &cells {
            if id.soil() == Some(&[BlockId::TilledSoil]) {
                world.set_block(
                    pos - IVec3::Y,
                    BlockData::new(BlockId::TilledSoil, BlockDirection::Front),
                );
            }
            world.set_block(pos, BlockData::new(id, BlockDirection::Front));
        }
        world.take_changed_blocks();
        cells
    }

    #[test]
    fn the_random_ticks_grow_the_crops_and_the_berries_near_a_player_only() {
        // A cell gets 4 random ticks in 4096 a tick; a crop grows a stage one in 4: a stage
        // takes 4096 ticks on average, and the field of 64 grows some within 2000
        let mut world = floor();
        let rye = field(&mut world, BlockId::RyeSprout, IVec3::new(32, 0, 32));
        let carrots = field(&mut world, BlockId::CarrotSprout, IVec3::new(48, 0, 32));
        let berries = field(&mut world, BlockId::BerryBush, IVec3::new(32, 0, 48));
        // 5 chunks from the player's, beyond the simulation distance
        let far = field(&mut world, BlockId::PotatoSprout, IVec3::new(80, 0, 32));
        let cells = [rye, carrots, berries, far].concat();
        let after = grown(&mut world, &cells, 2000, TickContext::default());
        let count =
            |chunk: &[Option<BlockId>], id| chunk.iter().filter(|&&b| b == Some(id)).count();
        let rye_grown = 64 - count(&after[..64], BlockId::RyeSprout);
        assert!(count(&after[64..128], BlockId::YoungCarrots) > 5);
        assert_eq!(count(&after[192..], BlockId::PotatoSprout), 64);
        // As often as by main's growth: a stage each 4096 ticks on average, a bush each 5120,
        // so that 1 - e^(-2000 / 4096) of the rye and 1 - e^(-2000 / 5120) of the bushes grew
        let rate =
            |n: usize, per: f64| (n as f64 - 64.0 * (1.0 - (-2000.0 / per).exp())).abs() < 15.0;
        assert!(rate(rye_grown, 4096.0), "{rye_grown}");
        let ripe = count(&after[128..192], BlockId::RipeBerryBush);
        assert!(rate(ripe, 5120.0), "{ripe}");
    }

    #[test]
    fn the_rain_fills_the_cisterns_and_puts_the_campfires_out_near_a_player() {
        for raining in [false, true] {
            let mut world = floor();
            let cisterns = field(&mut world, BlockId::RainCistern, IVec3::new(32, 0, 32));
            let campfires = field(&mut world, BlockId::Campfire, IVec3::new(48, 0, 32));
            let cells = [cisterns, campfires].concat();
            let after = grown(&mut world, &cells, 3000, TickContext { raining });
            let changed =
                |part: &[Option<BlockId>], id| part.iter().filter(|&&b| b == Some(id)).count();
            let (full, out) = (
                changed(&after[..64], BlockId::FullRainCistern),
                changed(&after[64..], BlockId::UnlitCampfire),
            );
            if raining {
                // each one at its first random tick: 1 - e^(-3000 * 4 / 4096), 95 % of them
                assert!(full > 50 && out > 50, "{full} {out}");
            } else {
                assert_eq!((full, out), (0, 0));
            }
        }
    }

    #[test]
    fn a_sapling_near_a_player_grows_into_its_tree() {
        for (sapling, log) in [
            (BlockId::SpruceSapling, BlockId::SpruceLog),
            (BlockId::AcaciaSapling, BlockId::AcaciaLog),
            (BlockId::JungleSapling, BlockId::JungleLog),
        ] {
            let mut world = floor();
            let saplings = field(&mut world, sapling, IVec3::new(32, 0, 32));
            // Each tree takes the room of its neighbours: only the first saplings grow
            let after = grown(&mut world, &saplings, 1500, TickContext::default());
            assert!(after.contains(&Some(log)), "{sapling:?}: {after:?}");
            assert!(!after.contains(&Some(BlockId::OakLog)), "{sapling:?}");
        }
    }

    /// In a garden: a sapling with a low wall of blocks all around it.
    #[test]
    fn every_sapling_walled_in_grows_a_tree_whose_leaves_drop_it() {
        use shared::world::ItemType;
        for sapling in BlockId::ENGINE.into_iter().filter(|&id| is_sapling(id)) {
            let drops_it = |leaves: BlockId| {
                leaves
                    .sapling()
                    .is_some_and(|item| item.get_default_type() == ItemType::Block(sapling))
            };
            for seed in 0..20 {
                let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::new(31, 47, 31));
                let pos = IVec3::new(16, 1, 16);
                world.fill_box(
                    pos - IVec3::new(1, 0, 1),
                    pos + IVec3::new(1, 0, 1),
                    BlockId::Dirt,
                );
                world.set_block(pos, BlockData::new(sapling, BlockDirection::Front));
                grow_tree(&mut world, pos, sapling, seed);
                let trunk = world.get_block(pos).map(|block| block.id);
                assert!(
                    trunk.is_some_and(|id| id.is_mined_faster_by(ToolKind::Axe)),
                    "{sapling:?}, {seed}: {trunk:?}"
                );
                let reach = IVec3::new(4, 0, 4);
                let around = (pos - reach).x..=(pos + reach).x;
                let leaves = around
                    .flat_map(|x| (12..=20).map(move |z| (x, z)))
                    .flat_map(|(x, z)| (1..32).map(move |y| IVec3::new(x, y, z)))
                    .filter_map(|at| world.get_block(at))
                    .any(|block| drops_it(block.id));
                assert!(leaves, "{sapling:?}, {seed}: no leaves that drop it");
            }
        }
    }

    #[test]
    fn a_sapling_of_a_wide_tree_grows_its_four_logs_where_they_have_room() {
        let wide = shared::content::content()
            .trees
            .iter()
            .find(|shape| shape.wide && shape.key.ends_with("dark_oak"));
        let shape = wide.expect("a wide dark oak");
        let mut world = floor();
        let pos = IVec3::new(16, 1, 16);
        grow_tree(&mut world, pos, BlockId::DarkOakSapling, 3);
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let at = pos + IVec3::new(x, 0, z);
            assert_eq!(
                world.get_block(at).map(|block| block.id),
                Some(shape.log),
                "{at}"
            );
        }
    }

    #[test]
    fn a_fire_found_by_a_random_tick_is_scheduled() {
        // A layer of fires on stone, near the player, unknown to the schedule: random ticks
        // land on some of them
        let mut world = floor();
        let layer = || (32..48).flat_map(|x| (32..48).map(move |z| IVec3::new(x, 1, z)));
        for pos in layer() {
            world.set_block(pos, fire(0));
        }
        world.take_changed_blocks();
        let mut ticks = BlockTicks::default();
        run(&mut ticks, &mut world, 300, &mut StdRng::seed_from_u64(9));
        let aged = layer().filter(|&pos| age(&world, pos) != Some(0)).count();
        assert!(aged > 0);
    }

    #[test]
    fn every_engine_block_that_random_tick_acts_on_is_in_acts_on_random_tick() {
        // Guard against drift: if a future block gains a `random_tick` rule without being added
        // to `acts_on_random_tick`, chunks holding only that block would be skipped.
        let pos = IVec3::new(0, 1, 0);
        for id in BlockId::ENGINE {
            if acts_on_random_tick(id) {
                continue;
            }
            for raining in [false, true] {
                let mut world = ChunkMap::default();
                world.set_block(
                    pos - IVec3::Y,
                    BlockData::new(BlockId::Dirt, shared::world::BlockDirection::Front),
                );
                world.set_block(
                    pos,
                    BlockData::new(id, shared::world::BlockDirection::Front),
                );
                let mut rng = StdRng::seed_from_u64(42);
                let changes = random_tick(&world, pos, &TickContext { raining }, &mut rng);
                assert!(
                    changes.is_empty(),
                    "{id:?} changed on random_tick (raining={raining}) but is missing from acts_on_random_tick"
                );
            }
        }
    }

    #[test]
    fn rye_grows_in_a_pressurised_greenhouse_in_the_void_and_not_beside_it() {
        use crate::world::rooms::{breathable_at, tick_rooms};
        use shared::world::{Furnace, ItemId, ItemStack, Vault};
        // the whole floor up in the void: its open air cannot be breathed
        let mut world_map = ServerWorldMap {
            chunks: floor(),
            ..Default::default()
        };
        world_map.chunks.set_vault(Vault::new(-300, -100));
        let inside = field(
            &mut world_map.chunks,
            BlockId::RyeSprout,
            IVec3::new(32, 0, 32),
        );
        let outside = field(
            &mut world_map.chunks,
            BlockId::RyeSprout,
            IVec3::new(32, 0, 56),
        );
        // a greenhouse of glass over the first field, the stone floor under it, and an air
        // generator burning ice in it
        let (min, max) = (IVec3::new(31, 0, 31), IVec3::new(47, 3, 47));
        for x in min.x..=max.x {
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    let pos = IVec3::new(x, y, z);
                    let wall = x == min.x || x == max.x || z == min.z || z == max.z || y == max.y;
                    if wall {
                        world_map
                            .chunks
                            .set_block(pos, BlockData::new(BlockId::Glass, BlockDirection::Front));
                    }
                }
            }
        }
        let generator = IVec3::new(33, 1, 33);
        world_map.chunks.set_block(
            generator,
            BlockData::new(BlockId::AirGenerator, BlockDirection::Front),
        );
        world_map.chunks.insert_furnace(
            generator,
            Furnace {
                fuel: Some(ItemStack {
                    item_id: ItemId::Ice,
                    item_type: ItemId::Ice.get_default_type(),
                    nb: 16,
                }),
                ..Default::default()
            },
        );
        world_map.players = player_at(Vec3::new(40.0, 4.0, 52.0));
        world_map.chunks.take_changed_blocks();
        let mut rooms = Rooms::default();
        let mut ticks = BlockTicks::default();
        let mut rng = StdRng::seed_from_u64(5);
        for tick in 0..3000 {
            tick_rooms(&mut rooms, &mut world_map, tick % 20 == 0);
            let ServerWorldMap {
                chunks, players, ..
            } = &mut world_map;
            let breathes = |chunks: &ChunkMap, pos: IVec3| {
                breathable_at(chunks, true, Some(&rooms), pos.as_vec3() + Vec3::splat(0.5))
            };
            ticks.tick(
                chunks,
                players,
                |_| SIMULATION_DISTANCE,
                breathes,
                (&TickContext::default(), (|_| false, &mut Vec::new())),
                &mut rng,
            );
            chunks.take_changed_blocks();
        }
        assert!(rooms.pressurised_at(Vec3::new(40.5, 2.5, 40.5)));
        let grown = |cells: &[IVec3]| {
            cells
                .iter()
                .filter(|&&pos| {
                    world_map.chunks.get_block(pos).map(|b| b.id) != Some(BlockId::RyeSprout)
                })
                .count()
        };
        assert!(grown(&inside) > 0, "the rye of the greenhouse grows");
        assert_eq!(grown(&outside), 0, "the rye in the void does not");
    }
}
