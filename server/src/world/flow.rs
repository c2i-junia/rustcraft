//! The flow of the liquids, simulated by the server only: the cells it changes reach the
//! clients as block updates, and are saved, like the blocks changed by the players.

use bevy::platform::collections::{HashMap, HashSet};

use bevy::prelude::*;
use shared::world::{
    global_block_to_chunk_pos,
    liquid::{flow_step, FlowChange, Liquid, LAVA, WATER},
    BlockId, ChunkMap, SIX_OFFSETS,
};

use super::data::ServerWorldMap;

/// Most cells one step of a liquid updates. The others wait for the next step, so that a breach
/// in an ocean does not stall a tick.
const MAX_CELLS_PER_STEP: usize = 4096;

/// The cells whose liquid may change at the next step of each liquid, water and lava, which
/// step every `Liquid::ticks_per_step` ticks.
///
/// They are not saved: a liquid at rest is stable, and a flow that a stop of the server cut
/// short resumes when a block next to it changes. A generated chunk changes no cell, so the
/// lava lakes of the caves are never scheduled until something touches them.
#[derive(Resource)]
pub struct LiquidFlow {
    water: Schedule,
    lava: Schedule,
}

impl Default for LiquidFlow {
    fn default() -> Self {
        Self {
            water: Schedule::new(WATER),
            lava: Schedule::new(LAVA),
        }
    }
}

/// The cells one liquid may change at its next step.
struct Schedule {
    liquid: Liquid,
    scheduled: HashSet<IVec3>,
    ticks_to_next_step: u32,
}

/// Runs a step of each liquid when its time comes.
pub fn liquid_flow_system(mut flow: ResMut<LiquidFlow>, mut world_map: ResMut<ServerWorldMap>) {
    flow.step(&mut world_map.chunks);
}

/// Schedules the cells that every block changed since the last world tick may make flow
/// (`LiquidFlow::wake`). Runs once nothing more changes a block in the tick, right before the
/// broadcast empties the log of the changes: the blasts, the power, the mods and others change
/// blocks after `liquid_flow_system`.
pub fn wake_liquids_system(mut flow: ResMut<LiquidFlow>, world_map: Res<ServerWorldMap>) {
    flow.wake(&world_map.chunks);
}

impl LiquidFlow {
    /// One tick of `liquid_flow_system` and `wake_liquids_system` on `chunks`: the tests of the
    /// packs run the flow by hand (Skyblock's stone generator).
    pub fn tick(&mut self, chunks: &mut ChunkMap) {
        self.step(chunks);
        self.wake(chunks);
    }

    fn step(&mut self, chunks: &mut ChunkMap) {
        self.water.tick(chunks);
        self.lava.tick(chunks);
    }

    /// Schedules every changed cell and its six neighbours, for both liquids: water may harden
    /// lava, and either may flow into the cell. And under a liquid, the cells beside that liquid:
    /// it spreads to them or not by what it lies on (`flow_step`). Not for a liquid none of them
    /// is near (`liquids_near`): a fill or a blast far from any does not keep the flow busy for
    /// minutes. The changed blocks are read, not taken: whoever broadcasts them takes them after.
    fn wake(&mut self, chunks: &ChunkMap) {
        let mut held = HashMap::new();
        for pos in chunks.changed_blocks() {
            let (water, lava) = liquids_near(chunks, &mut held, pos);
            if !water && !lava {
                continue;
            }
            let above = pos + IVec3::Y;
            let bears_liquid = chunks
                .get_block(above)
                .is_some_and(|block| Liquid::of(block.id).is_some());
            // Water hardens lava and the powders whichever liquid steps (`harden`)
            for (schedule, near) in [(&mut self.water, water), (&mut self.lava, lava || water)] {
                if near {
                    schedule.scheduled.insert(pos);
                    schedule
                        .scheduled
                        .extend(SIX_OFFSETS.iter().map(|offset| pos + *offset));
                    if bears_liquid {
                        schedule.scheduled.extend(
                            [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
                                .map(|offset| above + offset),
                        );
                    }
                }
            }
        }
    }
}

/// Whether there may be water, and lava, within two cells of `pos`: whether a chunk that box
/// touches may hold some (`Chunk::may_hold`), or is not loaded. A step of a liquid on a cell
/// reads its neighbours, and the cells under them (`flow_step`), so the cells a change at `pos`
/// schedules read none past that box: with no liquid in it, none of them changes. Should one
/// come next to a cell later, that change schedules it. `held` keeps what each chunk may hold
/// for the tick: a chunk of varied cells is read whole.
fn liquids_near(
    chunks: &ChunkMap,
    held: &mut HashMap<IVec3, (bool, bool)>,
    pos: IVec3,
) -> (bool, bool) {
    let low = global_block_to_chunk_pos(&(pos - IVec3::splat(2)));
    let high = global_block_to_chunk_pos(&(pos + IVec3::splat(2)));
    let (mut water, mut lava) = (false, false);
    for x in low.x..=high.x {
        for y in low.y..=high.y {
            for z in low.z..=high.z {
                let chunk_pos = IVec3::new(x, y, z);
                let (has_water, has_lava) = *held.entry(chunk_pos).or_insert_with(|| {
                    let Some(chunk) = chunks.chunk(chunk_pos) else {
                        return (true, true);
                    };
                    let may_hold = |liquid: Liquid| {
                        chunk.may_hold(|cell| cell.is_some_and(|b| b.id == liquid.block))
                    };
                    (may_hold(WATER), may_hold(LAVA))
                });
                water |= has_water;
                lava |= has_lava;
            }
        }
    }
    (water, lava)
}

impl Schedule {
    fn new(liquid: Liquid) -> Self {
        Self {
            liquid,
            scheduled: HashSet::new(),
            ticks_to_next_step: 0,
        }
    }

    fn tick(&mut self, chunks: &mut ChunkMap) {
        if self.ticks_to_next_step == 0 {
            self.ticks_to_next_step = self.liquid.ticks_per_step;
            self.step(chunks);
        }
        self.ticks_to_next_step -= 1;
    }

    /// Moves the liquid of up to `MAX_CELLS_PER_STEP` scheduled cells. Every cell is computed
    /// from the map as it was before the step, so the order of the cells does not matter.
    fn step(&mut self, chunks: &mut ChunkMap) {
        let cells: Vec<IVec3> = self
            .scheduled
            .iter()
            .take(MAX_CELLS_PER_STEP)
            .copied()
            .collect();
        for pos in &cells {
            self.scheduled.remove(pos);
        }
        // The liquid a disaster holds stays as it leaves it (`ActiveDisasters::holds_water`,
        // `holds_lava`)
        let held = |pos: &IVec3| {
            !chunks.disasters.is_empty()
                && match self.liquid.block {
                    BlockId::Water => chunks.disasters.holds_water(pos.x, pos.z),
                    BlockId::Lava => chunks.disasters.holds_lava(pos.x, pos.z),
                    _ => false,
                }
        };

        let changes: Vec<(IVec3, FlowChange)> = cells
            .into_iter()
            .filter(|pos| !held(pos))
            .filter_map(|pos| Some((pos, flow_step(chunks, pos, self.liquid)?)))
            .collect();
        for (pos, change) in changes {
            match change {
                FlowChange::Set(block) => chunks.set_block(pos, block),
                FlowChange::Remove => {
                    chunks.remove_block(pos);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{
        liquid::{FALLING_LEVEL, MAX_FLOW_LEVEL},
        BlockData, BlockDirection, BlockId,
    };

    const TICKS_PER_FLOW_STEP: u32 = WATER.ticks_per_step;

    /// A stone floor whose top is at y = 4, from x and z = -16 to 31.
    fn floor() -> ChunkMap {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(-16, 0, -16), IVec3::splat(31));
        world.fill_box(
            IVec3::new(-16, 0, -16),
            IVec3::new(31, 3, 31),
            BlockId::Stone,
        );
        world.take_changed_blocks();
        world
    }

    const ON_FLOOR: IVec3 = IVec3::new(8, 4, 8);

    fn source() -> BlockData {
        BlockData::new(BlockId::Water, BlockDirection::Front)
    }

    /// Runs `ticks` ticks of the server, each followed by the broadcast that empties the log.
    fn run(flow: &mut LiquidFlow, world: &mut ChunkMap, ticks: u32) {
        for _ in 0..ticks {
            flow.tick(world);
            world.take_changed_blocks();
        }
    }

    fn water_level(world: &ChunkMap, pos: IVec3) -> Option<u8> {
        world
            .get_block(pos)
            .filter(|block| block.id == BlockId::Water)
            .map(|block| block.level)
    }

    #[test]
    fn a_source_spreads_seven_blocks_around_it_one_block_per_step() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.set_block(ON_FLOOR, source());

        // The first step comes at once, then one every five ticks
        run(&mut flow, &mut world, 1 + TICKS_PER_FLOW_STEP);
        assert_eq!(water_level(&world, ON_FLOOR + IVec3::X), Some(1));
        assert_eq!(water_level(&world, ON_FLOOR + IVec3::X * 2), None);

        run(&mut flow, &mut world, 20 * TICKS_PER_FLOW_STEP);
        for distance in 1..=7 {
            let level = Some(distance as u8);
            assert_eq!(water_level(&world, ON_FLOOR - IVec3::Z * distance), level);
            assert_eq!(
                water_level(&world, ON_FLOOR + IVec3::new(distance - 1, 0, 1)),
                level
            );
        }
        assert_eq!(water_level(&world, ON_FLOOR + IVec3::X * 8), None);
        assert_eq!(water_level(&world, ON_FLOOR + IVec3::Y), None);
        assert!(flow.water.scheduled.is_empty(), "the flow settled");
    }

    /// What a worldgen mod's waterfall is: a column of sources in the air, which a worldgen
    /// writes without a flow scheduled. A block placed beside it wakes the whole column: the
    /// cells around it take falling water, which spreads no further over water, and the flow
    /// settles. The side of the column away from the block takes none, as no cell beside it
    /// changes; only the water that lands on the block itself spills farther, under it.
    #[test]
    fn a_column_of_sources_in_the_air_wets_three_sides_and_no_more() {
        let mut world =
            ChunkMap::with_loaded_region(IVec3::new(-16, 0, -16), IVec3::new(31, 79, 31));
        world.fill_box(
            IVec3::new(-16, 0, -16),
            IVec3::new(31, 3, 31),
            BlockId::Stone,
        );
        for y in 1..=70 {
            world.set_block(ON_FLOOR + IVec3::Y * y, source());
        }
        world.take_changed_blocks();
        let mut flow = LiquidFlow::default();
        let placed = ON_FLOOR.with_y(40) + IVec3::X;
        world.set_block(
            placed,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        run(&mut flow, &mut world, 400 * TICKS_PER_FLOW_STEP);

        assert!(flow.water.scheduled.is_empty(), "the flow settled");
        let wet = |pos: IVec3| water_level(&world, pos).is_some();
        let around = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z];
        for y in 12..=60 {
            let at = ON_FLOOR.with_y(y);
            assert!(wet(at), "y = {y}");
            let near: Vec<bool> = around.iter().map(|&d| wet(at + d)).collect();
            let expected = [at + IVec3::X != placed, false, true, true];
            assert_eq!(near, expected, "y = {y}");
            if y > placed.y + 1 {
                for d in around {
                    assert!(!wet(at + d * 2), "y = {y}, {d}");
                }
            }
        }
        let cells = (-16..32)
            .flat_map(|x| (0..80).flat_map(move |y| (-16..32).map(move |z| IVec3::new(x, y, z))))
            .filter(|&pos| wet(pos))
            .count();
        assert!(cells < 70 * 5 + 400, "{cells} cells of water");
    }

    #[test]
    fn a_flow_drains_once_its_source_is_gone() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.set_block(ON_FLOOR, source());
        run(&mut flow, &mut world, 20 * TICKS_PER_FLOW_STEP);

        world.remove_block(ON_FLOOR);
        run(&mut flow, &mut world, 40 * TICKS_PER_FLOW_STEP);

        let water = (-16..32)
            .flat_map(|x| (-16..32).map(move |z| IVec3::new(x, 4, z)))
            .filter(|&pos| water_level(&world, pos).is_some())
            .count();
        assert_eq!(water, 0);
    }

    #[test]
    fn water_poured_from_above_falls_to_the_floor_and_spreads_there() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        let high = ON_FLOOR + IVec3::Y * 6;
        world.set_block(high, source());
        run(&mut flow, &mut world, 30 * TICKS_PER_FLOW_STEP);

        for y in 4..10 {
            assert!(water_level(&world, ON_FLOOR.with_y(y)).is_some(), "y = {y}");
        }
        assert_eq!(
            water_level(&world, ON_FLOOR + IVec3::X * MAX_FLOW_LEVEL as i32),
            Some(MAX_FLOW_LEVEL)
        );
        assert_eq!(water_level(&world, high + IVec3::NEG_Y + IVec3::X), None);
    }

    #[test]
    fn a_trench_dug_from_a_lake_fills_with_water() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        // A lake of sources from z = 0 to 4, in a stone bank one block high
        world.fill_box(
            IVec3::new(-16, 4, -16),
            IVec3::new(31, 4, 31),
            BlockId::Stone,
        );
        for x in 0..8 {
            for z in 0..5 {
                world.set_block(IVec3::new(x, 4, z), source());
            }
        }
        world.take_changed_blocks();
        run(&mut flow, &mut world, 10 * TICKS_PER_FLOW_STEP);
        assert!(
            flow.water.scheduled.is_empty(),
            "a lake at rest does nothing"
        );

        // A trench three blocks long from the lake toward +Z
        for z in 5..8 {
            world.remove_block(IVec3::new(3, 4, z));
        }
        run(&mut flow, &mut world, 10 * TICKS_PER_FLOW_STEP);
        for (z, level) in [(5, 1), (6, 2), (7, 3)] {
            assert_eq!(water_level(&world, IVec3::new(3, 4, z)), Some(level));
        }

        // Blocking the trench at its mouth drains what is behind
        world.set_block(
            IVec3::new(3, 4, 5),
            BlockData::new(BlockId::Dirt, BlockDirection::Front),
        );
        run(&mut flow, &mut world, 20 * TICKS_PER_FLOW_STEP);
        assert_eq!(water_level(&world, IVec3::new(3, 4, 6)), None);
        assert_eq!(water_level(&world, IVec3::new(3, 4, 7)), None);
    }

    #[test]
    fn the_water_a_tsunami_holds_does_not_flow() {
        use shared::world::disasters::{DisasterId, DisasterKind, DisasterSpec};

        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.fill_box(
            IVec3::new(-16, 4, -16),
            IVec3::new(31, 4, 31),
            BlockId::Stone,
        );
        for x in 0..8 {
            for z in 0..5 {
                world.set_block(IVec3::new(x, 4, z), source());
            }
        }
        world.disasters.insert(DisasterSpec {
            id: DisasterId(1),
            kind: DisasterKind::Tsunami,
            seed: 0,
            origin: IVec3::new(0, 5, 0),
            heading: bevy::math::Vec2::Y,
            power: 1,
            start_tick: 0,
        });
        world.take_changed_blocks();
        // the sea it drained is not refilled under it
        for z in 5..8 {
            world.remove_block(IVec3::new(3, 4, z));
        }
        run(&mut flow, &mut world, 10 * TICKS_PER_FLOW_STEP);
        assert_eq!(water_level(&world, IVec3::new(3, 4, 5)), None);
        // gone, the water flows again where a block changes
        world.disasters.list.clear();
        world.set_block(
            IVec3::new(3, 4, 6),
            BlockData::new(BlockId::Dirt, BlockDirection::Front),
        );
        run(&mut flow, &mut world, 10 * TICKS_PER_FLOW_STEP);
        assert!(water_level(&world, IVec3::new(3, 4, 5)).is_some());
    }

    #[test]
    fn a_step_updates_a_bounded_number_of_cells_and_leaves_the_rest_for_later() {
        let mut world = floor();
        let mut flow = Schedule::new(WATER);
        flow.scheduled = (0..MAX_CELLS_PER_STEP as i32 + 10)
            .map(|i| IVec3::new(i, 100, 0))
            .collect();
        flow.step(&mut world);
        assert_eq!(flow.scheduled.len(), 10);
    }

    #[test]
    fn the_first_step_after_a_change_is_at_most_five_ticks_away() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        run(&mut flow, &mut world, 3);
        world.set_block(ON_FLOOR, source());
        run(&mut flow, &mut world, TICKS_PER_FLOW_STEP);
        assert_eq!(water_level(&world, ON_FLOOR + IVec3::X), Some(1));
    }

    fn lava_level(world: &ChunkMap, pos: IVec3) -> Option<u8> {
        world
            .get_block(pos)
            .filter(|block| block.id == BlockId::Lava)
            .map(|block| block.level)
    }

    fn id_at(world: &ChunkMap, pos: IVec3) -> Option<BlockId> {
        world.get_block(pos).map(|block| block.id)
    }

    #[test]
    fn a_lava_source_spreads_three_blocks_one_block_every_thirty_ticks() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.set_block(ON_FLOOR, LAVA.at(0));

        run(&mut flow, &mut world, 1 + LAVA.ticks_per_step - 1);
        assert_eq!(lava_level(&world, ON_FLOOR + IVec3::X), None, "not yet");
        run(&mut flow, &mut world, 1);
        assert_eq!(lava_level(&world, ON_FLOOR + IVec3::X), Some(2));

        run(&mut flow, &mut world, 10 * LAVA.ticks_per_step);
        for (distance, level) in [(1, 2), (2, 4), (3, 6)] {
            assert_eq!(
                lava_level(&world, ON_FLOOR - IVec3::Z * distance),
                Some(level)
            );
        }
        assert_eq!(lava_level(&world, ON_FLOOR + IVec3::X * 4), None);
        assert!(flow.lava.scheduled.is_empty(), "the flow settled");
    }

    #[test]
    fn water_poured_by_a_lava_lake_hardens_its_shore_within_a_water_step() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        // a lake of lava sources at rest
        for x in 0..4 {
            world.set_block(IVec3::new(x, 4, 0), LAVA.at(0));
        }
        world.take_changed_blocks();
        run(&mut flow, &mut world, 2 * LAVA.ticks_per_step);
        assert!(flow.water.scheduled.is_empty() && flow.lava.scheduled.is_empty());

        // water poured two cells away flows to the lake, which hardens where it touches
        world.set_block(IVec3::new(1, 4, 2), WATER.at(0));
        run(&mut flow, &mut world, 2 * TICKS_PER_FLOW_STEP + 1);
        assert_eq!(id_at(&world, IVec3::new(1, 4, 0)), Some(BlockId::Obsidian));
        assert_eq!(
            lava_level(&world, IVec3::new(3, 4, 0)),
            Some(0),
            "out of reach"
        );
    }

    #[test]
    fn flowing_lava_that_meets_water_turns_into_cobblestone() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.set_block(ON_FLOOR, LAVA.at(0));
        world.set_block(ON_FLOOR + IVec3::X * 3, WATER.at(0));
        // a channel along x, one block wide, closed at both ends
        for z in [-1, 1] {
            world.fill_box(
                ON_FLOOR + IVec3::new(-1, 0, z),
                ON_FLOOR + IVec3::new(4, 0, z),
                BlockId::Stone,
            );
        }
        for x in [-1, 4] {
            world.fill_box(
                ON_FLOOR + IVec3::X * x,
                ON_FLOOR + IVec3::X * x,
                BlockId::Stone,
            );
        }
        // stone between them until the lava has flowed
        let gap = ON_FLOOR + IVec3::X * 2;
        world.fill_box(gap, gap, BlockId::Stone);
        // just past a step of the lava
        run(&mut flow, &mut world, 2 * LAVA.ticks_per_step + 1);
        assert_eq!(lava_level(&world, ON_FLOOR + IVec3::X), Some(2));

        // water reaches the flowing lava, long before the lava would move on
        world.remove_block(gap);
        run(&mut flow, &mut world, 3 * TICKS_PER_FLOW_STEP);
        assert_eq!(
            id_at(&world, ON_FLOOR + IVec3::X),
            Some(BlockId::Cobblestone)
        );
        assert_eq!(lava_level(&world, ON_FLOOR), Some(0));
    }

    #[test]
    fn a_chunk_loaded_full_of_lava_schedules_nothing() {
        let mut world = ChunkMap::default();
        let mut flow = LiquidFlow::default();
        let mut chunk = shared::world::Chunk::filled(LAVA.at(0));
        chunk.remove(IVec3::new(3, 15, 3));
        world.insert_chunk(IVec3::ZERO, chunk);
        run(&mut flow, &mut world, 2);
        assert!(flow.water.scheduled.is_empty() && flow.lava.scheduled.is_empty());
    }

    #[test]
    fn a_fill_far_from_any_liquid_schedules_no_flow() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.fill_box(IVec3::new(0, 4, 0), IVec3::new(7, 7, 7), BlockId::Stone);
        flow.tick(&mut world);
        assert!(flow.water.scheduled.is_empty() && flow.lava.scheduled.is_empty());
    }

    #[test]
    fn a_wall_broken_beside_water_across_a_chunk_border_lets_it_flow() {
        // A source walled in on the west of x = 0, the chunk east of it dry: its wall at x = 0
        // is all that chunk holds of the pool
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.fill_box(IVec3::new(-2, 4, 3), IVec3::new(0, 4, 5), BlockId::Stone);
        world.set_block(IVec3::new(-1, 4, 4), source());
        run(&mut flow, &mut world, 4 * TICKS_PER_FLOW_STEP);
        world.remove_block(IVec3::new(0, 4, 4));
        run(&mut flow, &mut world, 4 * TICKS_PER_FLOW_STEP);
        assert!(water_level(&world, IVec3::new(0, 4, 4)).is_some());
        assert!(water_level(&world, IVec3::new(1, 4, 4)).is_some());
    }

    #[test]
    fn a_powder_set_beside_water_hardens_with_no_lava_around() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.set_block(ON_FLOOR, source());
        run(&mut flow, &mut world, 2 * TICKS_PER_FLOW_STEP);
        let powder = (0..shared::content::content().blocks.len() as u16)
            .map(BlockId::from_index)
            .find(|id| id.hardened().is_some())
            .expect("a block hardens in water");
        let beside = ON_FLOOR + IVec3::Y + IVec3::X;
        world.set_block(beside, BlockData::new(powder, BlockDirection::Front));
        run(&mut flow, &mut world, TICKS_PER_FLOW_STEP);
        assert_eq!(id_at(&world, beside), powder.hardened());
    }

    /// The TNT blows up after the flow ran in its tick (`SimulateStage::BlockChanges`).
    #[test]
    fn the_wall_of_a_lake_blown_up_by_a_tnt_lets_it_flow() {
        let mut chunks = floor();
        // a lake two blocks deep behind a wall of dirt, and a TNT at the foot of the wall
        chunks.fill_box(IVec3::new(-8, 4, -8), IVec3::new(8, 5, 2), BlockId::Dirt);
        chunks.fill_box(IVec3::new(-7, 4, -7), IVec3::new(7, 5, 1), BlockId::Water);
        chunks.take_changed_blocks();
        let mut map = ServerWorldMap {
            chunks,
            ..Default::default()
        };
        let wall = IVec3::new(0, 4, 2);
        map.tnt.prime(wall + IVec3::Z, 1, &mut rand::thread_rng());
        let mut app = crate::testing::tick_app(map, 1);
        for _ in 0..4 * TICKS_PER_FLOW_STEP {
            app.update();
        }
        let chunks = &app.world().resource::<ServerWorldMap>().chunks;
        assert_ne!(id_at(chunks, wall), Some(BlockId::Dirt), "the wall broke");
        assert!(water_level(chunks, wall).is_some(), "water in the breach");
        // past it, the blast dug the floor too
        let past = wall + IVec3::Z;
        assert!((0..=past.y).any(|y| water_level(chunks, past.with_y(y)).is_some()));
    }

    /// Whatever blocks change, in whatever order, no cell is forgotten: once nothing is scheduled
    /// any more, a step of the flow on any cell of the world changes nothing.
    #[test]
    fn a_flow_at_rest_has_no_cell_left_to_move() {
        use rand::{rngs::StdRng, Rng, SeedableRng};

        for seed in 0..20 {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut world = floor();
            let mut flow = LiquidFlow::default();
            for _ in 0..150 {
                for _ in 0..4 {
                    let pos = IVec3::new(
                        rng.gen_range(0..10),
                        rng.gen_range(2..12),
                        rng.gen_range(0..10),
                    );
                    match rng.gen_range(0..20) {
                        0 => world.set_block(pos, WATER.at(0)),
                        1 => world.set_block(pos, LAVA.at(0)),
                        2..=10 => world.fill_box(pos, pos, BlockId::Stone),
                        _ => {
                            world.remove_block(pos);
                        }
                    }
                }
                run(&mut flow, &mut world, rng.gen_range(1..40));
            }
            run(&mut flow, &mut world, 60 * LAVA.ticks_per_step);
            for liquid in [WATER, LAVA] {
                let left = (-15..31)
                    .flat_map(|x| (0..15).flat_map(move |y| (-15..31).map(move |z| (x, y, z))))
                    .map(IVec3::from)
                    .find_map(|pos| Some((pos, flow_step(&world, pos, liquid)?)));
                assert_eq!(left, None, "{:?}, seed {seed}", liquid.block);
            }
        }
    }

    /// A channel of one block in width along x on the floor, from a source at its west end.
    fn channel() -> (ChunkMap, LiquidFlow) {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        let ends = (IVec3::new(-1, 0, -1), IVec3::new(8, 0, 1));
        world.fill_box(ON_FLOOR + ends.0, ON_FLOOR + ends.1, BlockId::Stone);
        for x in 0..8 {
            world.remove_block(ON_FLOOR + IVec3::X * x);
        }
        world.set_block(ON_FLOOR, source());
        run(&mut flow, &mut world, 20 * TICKS_PER_FLOW_STEP);
        assert_eq!(water_level(&world, ON_FLOOR + IVec3::X * 6), Some(6));
        (world, flow)
    }

    #[test]
    fn a_hole_dug_under_a_stream_dries_it_past_the_hole_until_it_is_filled() {
        let (mut world, mut flow) = channel();
        let hole = ON_FLOOR + IVec3::X * 2 + IVec3::NEG_Y;
        world.remove_block(hole);
        run(&mut flow, &mut world, 20 * TICKS_PER_FLOW_STEP);
        assert_eq!(water_level(&world, hole), Some(FALLING_LEVEL));
        for x in 3..8 {
            assert_eq!(
                water_level(&world, ON_FLOOR + IVec3::X * x),
                None,
                "x = {x}"
            );
        }

        world.set_block(hole, BlockData::new(BlockId::Stone, BlockDirection::Front));
        run(&mut flow, &mut world, 20 * TICKS_PER_FLOW_STEP);
        for x in 3..8 {
            let level = Some(x as u8);
            assert_eq!(water_level(&world, ON_FLOOR + IVec3::X * x), level);
        }
    }

    #[test]
    fn a_block_placed_in_a_waterfall_makes_it_spill_around_the_block() {
        let mut world = floor();
        let mut flow = LiquidFlow::default();
        world.set_block(ON_FLOOR + IVec3::Y * 8, source());
        run(&mut flow, &mut world, 30 * TICKS_PER_FLOW_STEP);
        let placed = ON_FLOOR + IVec3::Y * 4;
        world.set_block(
            placed,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        run(&mut flow, &mut world, 30 * TICKS_PER_FLOW_STEP);
        for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            assert!(water_level(&world, placed + IVec3::Y + side).is_some());
            assert!(
                water_level(&world, placed + side).is_some(),
                "past its edge"
            );
        }
    }

    /// A dry fill of 32 768 blocks (`/fill`, a mod's `fill`, a chain of TNT) far from any liquid:
    /// the time the flow spends on the cells it scheduled, from the tick of the fill until both
    /// liquids have stepped over all of them, and in how many ticks. Run it in release:
    ///
    /// ```sh
    /// cargo test -p server --release --no-default-features bench_flow_dry_fill -- --ignored --nocapture
    /// ```
    #[test]
    #[ignore = "benchmark: run it in release with --ignored"]
    fn bench_flow_dry_fill() {
        use std::time::Instant;
        const SIDE: i32 = 32;
        let mut world = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(SIDE + 15));
        // A pond in a corner of the world, not near the fill
        world.fill_box(IVec3::splat(-16), IVec3::splat(-14), BlockId::Water);
        world.take_changed_blocks();
        let mut flow = LiquidFlow::default();
        world.fill_box(IVec3::ZERO, IVec3::splat(SIDE - 1), BlockId::Stone);
        let changed = world.changed_blocks().count();
        let (mut ticks, mut longest) = (0u32, 0f64);
        let start = Instant::now();
        loop {
            let tick = Instant::now();
            flow.tick(&mut world);
            world.take_changed_blocks();
            longest = longest.max(tick.elapsed().as_secs_f64() * 1e3);
            ticks += 1;
            if flow.water.scheduled.is_empty() && flow.lava.scheduled.is_empty() {
                break;
            }
        }
        println!(
            "flow of a dry fill of {changed} blocks: {:.2} ms over {ticks} ticks, longest tick \
             {longest:.2} ms",
            start.elapsed().as_secs_f64() * 1e3
        );
    }
}
