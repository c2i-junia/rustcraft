//! The tsunami on the server: the sea drawn back, the wave simulated over the real land, the
//! flood, and the sea put back.
//!
//! The water is the shared simulation (`shared::world::disasters::tsunami`), stepped here at each
//! world tick: it is the truth that pushes and drowns the players (`CurrentField`), and the
//! clients run their own from the same ground, pulled toward the depths sent twice a second.
//! The voxel world follows it where it shows: the sea laid bare by the drawdown loses its water
//! blocks (and its flow is frozen, `flow.rs`), the wave tears what it hits on the land, and when
//! it is over the sea is refilled, hollows keep lagoons, and sand silts the land it covered.

use std::sync::Arc;

use bevy::math::{IVec2, IVec3, Vec2, Vec3};
use bevy::platform::collections::HashSet;
use rand::Rng;
use shared::world::disasters::debris::{DebrisLaunch, DebrisMode};
use shared::world::disasters::net::{pack_bed, pack_depths, DisasterMsg};
use shared::world::disasters::tsunami::{
    forcing, index, Domain, ShallowWater, CELL, DOMAIN_BLOCKS, GRID,
};
use shared::world::disasters::{tearing_speed, DisasterSpec, Phase, TruncateY, STEP};
use shared::world::terrain::TerrainNoises;
use shared::world::{global_block_to_chunk_pos, BlockId, BlockTransparency, ChunkMap};

use super::edits::{Edit, EditStream, Patch};
use super::eruption::{is_leaves, is_plant, is_tree, random_spin};
use super::tornado::natural_ground;
use crate::world::data::ServerWorldMap;

/// The open sea a tsunami needs ahead of its issuer: this deep, in blocks...
const OPEN_SEA_DEPTH: i32 = 6;
/// ...over this many blocks along the way.
const OPEN_SEA_STRETCH: i32 = 32;
/// How far ahead the sea is looked for, in blocks.
const SEARCH: f32 = 300.0;
/// How far from the issuer the search starts without a distance given, in blocks.
const SEARCH_START: f32 = 16.0;
/// The most steps of the water in a world tick: a tsunami begun some seconds in catches up a
/// few steps at a time.
const MOST_STEPS: usize = 6;
/// The real-time ticks between two keyframes of the water: twice a second.
const KEYFRAME_TICKS: u64 = 30;
/// The real-time ticks at least between two sendings of a changed ground.
const BED_TICKS: u64 = 120;
/// The most blocks the wave tears in a world tick.
const MOST_TORN: usize = 900;
/// How much harder the water tears as it is deeper, per block of depth (up to 10): a wall of
/// water ten blocks high running at 5 blocks per second breaks planks, a sheet a block deep
/// must run as fast as the backwash does.
const DEPTH_WEIGHT: f32 = 0.8;
/// The share of the wood torn that floats away, the rest broken.
const FLOATING: f64 = 0.3;

/// Where a tsunami strikes for a player at `feet` looking along `facing`: the far end of the
/// first stretch of open sea ahead, from `distance` blocks on (or a few), and the way back
/// toward the player. Without one ahead, the sea nearest to that way round; `None` without any
/// within reach.
pub fn place(
    world: &ChunkMap,
    feet: Vec3,
    facing: Vec2,
    distance: Option<f32>,
) -> Option<(IVec3, Vec2)> {
    let facing = facing.normalize_or(Vec2::X);
    let turns = std::iter::once(0).chain((1..=8).flat_map(|turn| [turn, -turn]));
    turns
        .map(|turn| facing.rotate(Vec2::from_angle(turn as f32 * std::f32::consts::PI / 8.0)))
        .find_map(|way| sea_ahead(world, feet, way, distance))
}

/// The far end of the first stretch of open sea along `way` from `feet`, and the way back.
fn sea_ahead(
    world: &ChunkMap,
    feet: Vec3,
    way: Vec2,
    distance: Option<f32>,
) -> Option<(IVec3, Vec2)> {
    let start = distance.unwrap_or(SEARCH_START).max(4.0);
    let around = feet.y.floor() as i32;
    let mut stretch = 0;
    let mut along = start;
    while along <= start + SEARCH {
        let at = feet.truncate_y() + way * along;
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        match sea_column(world, x, z, around) {
            Some((surface, depth)) if depth >= OPEN_SEA_DEPTH => {
                stretch += 2;
                if stretch >= OPEN_SEA_STRETCH {
                    return Some((IVec3::new(x, surface, z), -way));
                }
            }
            _ => stretch = 0,
        }
        along += 2.0;
    }
    None
}

/// The sea at the column (x, z) near the height `around`: the height of its surface (the top of
/// its highest water block) and its depth in blocks; `None` if the column is not open water.
fn sea_column(world: &ChunkMap, x: i32, z: i32, around: i32) -> Option<(i32, i32)> {
    let top = ((around - 64)..=(around + 40)).rev().find_map(|y| {
        world
            .get_block(IVec3::new(x, y, z))
            .map(|block| (y, block.id))
    })?;
    if top.1 != BlockId::Water {
        return None;
    }
    let depth = (0..64)
        .take_while(|down| {
            world
                .get_block(IVec3::new(x, top.0 - down, z))
                .is_some_and(|block| block.id == BlockId::Water)
        })
        .count() as i32;
    Some((top.0 + 1, depth))
}

/// The ground the water flows over in the column (x, z) of a sea at `sea_level`: the top of its
/// highest solid block that is not a tree. `None` where its chunk is not loaded.
fn column_bed(world: &ChunkMap, x: i32, z: i32, sea_level: i32) -> Option<f32> {
    if !world.is_chunk_loaded(global_block_to_chunk_pos(&IVec3::new(x, sea_level, z))) {
        return None;
    }
    let low = sea_level - 80;
    let top = (low..=sea_level + 40).rev().find(|&y| {
        world.get_block(IVec3::new(x, y, z)).is_some_and(|block| {
            block.id.get_visibility() == BlockTransparency::Solid
                && !is_tree(block.id)
                && !is_leaves(block.id)
        })
    });
    Some(top.map_or(low as f32, |y| (y + 1) as f32))
}

/// What a tsunami remembers.
#[derive(Debug)]
pub struct TsunamiState {
    water: ShallowWater,
    /// The seconds the water was stepped to.
    stepped: f32,
    /// The cells of the sea whose voxel water was drained: refilled when it settles.
    drained: Vec<bool>,
    /// The deepest the water stood on each cell of the land.
    reached: Vec<f32>,
    /// The cells whose ground the wave changed: looked at again (`resample`).
    torn_ground: HashSet<usize>,
    /// Whether the ground changed since it was last sent, and when it was.
    bed_changed: bool,
    bed_sent: u64,
    last_keyframe: Option<u64>,
    /// Which quarter of the cells the wave tears this tick.
    pass: usize,
    /// Whether the land has been left as the wave leaves it: lagoons and sand.
    silted: bool,
}

impl TsunamiState {
    /// The tsunami of `spec` over `world`, the ground of its domain read from the loaded chunks
    /// and, where none is loaded, from `terrain` (else a wall the water never passes).
    pub fn new(spec: &DisasterSpec, world: &ChunkMap, terrain: Option<&TerrainNoises>) -> Self {
        let domain = Domain::of(spec);
        let sea_level = spec.origin.y;
        let generated = terrain.map(|terrain| {
            terrain.column_shapes(
                (domain.corner.x, domain.corner.y),
                DOMAIN_BLOCKS,
                DOMAIN_BLOCKS,
            )
        });
        let mut bed = Vec::with_capacity(GRID * GRID);
        for j in 0..GRID {
            for i in 0..GRID {
                let block = domain.block_of(i, j);
                let ground = column_bed(world, block.x, block.y, sea_level).unwrap_or_else(|| {
                    let offset = block - domain.corner;
                    generated
                        .as_ref()
                        .map_or(sea_level as f32 + 40.0, |shapes| {
                            let shape = &shapes[(offset.y * DOMAIN_BLOCKS + offset.x) as usize];
                            (shape.height + 1) as f32
                        })
                });
                bed.push(ground);
            }
        }
        let water = ShallowWater::new(domain, bed, sea_level as f32);
        Self {
            water,
            stepped: 0.0,
            drained: vec![false; GRID * GRID],
            reached: vec![0.0; GRID * GRID],
            torn_ground: HashSet::new(),
            bed_changed: false,
            bed_sent: 0,
            last_keyframe: None,
            pass: 0,
            silted: false,
        }
    }

    /// The water, as last stepped.
    #[cfg(test)]
    pub fn water(&self) -> &ShallowWater {
        &self.water
    }

    /// What must change for it to be settled now: the sea it drained refilled to its level.
    pub fn leftovers(&self) -> Vec<Patch> {
        let sea_level = self.water.sea_level as i32;
        let mut patches = Vec::new();
        for (cell, _) in self.drained.iter().enumerate().filter(|(_, &d)| d) {
            let bed = self.water.bed[cell] as i32;
            let (i, j) = (cell % GRID, cell / GRID);
            for column in columns(&self.water.domain, i, j) {
                patches.push(Patch {
                    base: IVec3::new(column.x, bed, column.y),
                    height: (sea_level - bed).max(0) as u16,
                    to: Some(BlockId::Water),
                    only_if: None,
                });
            }
        }
        patches
    }

    /// One world tick: the water stepped toward `seconds`, its current published for the
    /// pushes, the sea drained where it is bare, the land torn where the wave runs hard, and
    /// once it has passed, the sea refilled and the land silted.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        spec: &DisasterSpec,
        map: &mut ServerWorldMap,
        seconds: f32,
        now: u64,
        room: usize,
        edits: &mut EditStream,
        thrown: &mut Vec<DebrisLaunch>,
        launched: &mut u32,
        rng: &mut impl Rng,
    ) {
        let mut steps = 0;
        while self.stepped + STEP <= seconds + 1e-3 && steps < MOST_STEPS {
            let at = self.stepped;
            self.water.step(STEP, |delay| forcing(spec, at - delay));
            self.stepped += STEP;
            steps += 1;
        }
        if let Some(active) = map.chunks.disasters.get_mut(spec.id) {
            active.water = Some(Arc::new(self.water.current()));
        }
        let settling = matches!(spec.phase_at(seconds), Some((Phase::Scar, _)));
        if settling {
            if !self.silted {
                self.silt(&map.chunks, edits, rng);
                self.silted = true;
            }
            return;
        }
        self.drain(&map.chunks, edits);
        self.tear(spec, &map.chunks, now, room, edits, thrown, launched, rng);
        if now.is_multiple_of(20) {
            self.resample(&map.chunks);
        }
    }

    /// Drains the voxel water of the cells of the sea that the drawdown laid bare.
    fn drain(&mut self, world: &ChunkMap, edits: &mut EditStream) {
        let sea_level = self.water.sea_level as i32;
        for cell in 0..GRID * GRID {
            if self.drained[cell] || !self.water.exposed(cell) {
                continue;
            }
            self.drained[cell] = true;
            let bed = self.water.bed[cell] as i32;
            let (i, j) = (cell % GRID, cell / GRID);
            for column in columns(&self.water.domain, i, j) {
                for y in bed..sea_level {
                    let pos = IVec3::new(column.x, y, column.y);
                    if world
                        .get_block(pos)
                        .is_some_and(|block| block.id == BlockId::Water)
                    {
                        edits.push(
                            pos,
                            Edit::break_block(false)
                                .only_if(Some(BlockId::Water))
                                .forced(),
                        );
                    }
                }
            }
        }
    }

    /// Tears the blocks that the wave runs into on the land, a quarter of its cells a tick: what
    /// stands in the water of a cell, and the walls of the cell it runs toward.
    #[allow(clippy::too_many_arguments)]
    fn tear(
        &mut self,
        spec: &DisasterSpec,
        world: &ChunkMap,
        now: u64,
        room: usize,
        edits: &mut EditStream,
        thrown: &mut Vec<DebrisLaunch>,
        launched: &mut u32,
        rng: &mut impl Rng,
    ) {
        self.pass = (self.pass + 1) % 4;
        let mut torn = 0;
        let mut room = room;
        let weakest = tearing_speed(0.0);
        for j in 0..GRID {
            for i in 0..GRID {
                if (i & 1) | ((j & 1) << 1) != self.pass {
                    continue;
                }
                let cell = index(i, j);
                let depth = self.water.depth[cell];
                if self.water.sea[cell] || depth < 0.3 {
                    continue;
                }
                self.reached[cell] = self.reached[cell].max(depth);
                let flow = self.water.velocity(i, j);
                let force = flow.length() * (1.0 + DEPTH_WEIGHT * depth.min(10.0));
                if force < weakest {
                    continue;
                }
                let bed = self.water.bed[cell];
                let surface = bed + depth;
                let (low, high) = (bed.floor() as i32, surface.ceil() as i32);
                // what stands in its water, then the walls ahead
                let ahead = if flow.x.abs() > flow.y.abs() {
                    (i as i32 + flow.x.signum() as i32, j as i32)
                } else {
                    (i as i32, j as i32 + flow.y.signum() as i32)
                };
                let mut targets: Vec<(usize, IVec2)> = columns(&self.water.domain, i, j)
                    .into_iter()
                    .map(|column| (cell, column))
                    .collect();
                if (0..GRID as i32).contains(&ahead.0) && (0..GRID as i32).contains(&ahead.1) {
                    let (ai, aj) = (ahead.0 as usize, ahead.1 as usize);
                    let ahead_cell = index(ai, aj);
                    targets.extend(
                        columns(&self.water.domain, ai, aj)
                            .into_iter()
                            .map(|column| (ahead_cell, column)),
                    );
                }
                for (target, column) in targets {
                    for y in low..high {
                        let pos = IVec3::new(column.x, y, column.y);
                        let Some(block) = world.get_block(pos) else {
                            continue;
                        };
                        let id = block.id;
                        if natural_ground(id)
                            || id.get_visibility() == BlockTransparency::Liquid
                            || id == BlockId::Bedrock
                        {
                            continue;
                        }
                        let Some(resistance) = id.blast_resistance() else {
                            continue;
                        };
                        if force < tearing_speed(resistance) {
                            continue;
                        }
                        let wood = is_tree(id) || id.name().is_some_and(|n| n.ends_with("_planks"));
                        if wood && room > 0 && rng.gen_bool(FLOATING) {
                            room -= 1;
                            *launched += 1;
                            thrown.push(DebrisLaunch {
                                id: *launched,
                                disaster: spec.id,
                                block: id,
                                from: pos.as_vec3() + Vec3::splat(0.5),
                                velocity: Vec3::new(flow.x, 1.5, flow.y),
                                spin: random_spin(rng) * 0.3,
                                tick: now,
                                mode: DebrisMode::Floating,
                            });
                        }
                        edits.push(
                            pos,
                            Edit::break_block(!is_leaves(id) && !is_plant(id) && rng.gen_bool(0.1))
                                .only_if(Some(id)),
                        );
                        if y as f32 >= self.water.bed[target] - 1.0 {
                            self.torn_ground.insert(target);
                        }
                        torn += 1;
                        if torn >= MOST_TORN {
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Reads again the ground of the cells the wave tore: a house broken lets the water in.
    fn resample(&mut self, world: &ChunkMap) {
        let sea_level = self.water.sea_level as i32;
        for cell in std::mem::take(&mut self.torn_ground) {
            let (i, j) = (cell % GRID, cell / GRID);
            let block = self.water.domain.block_of(i, j);
            if let Some(ground) = column_bed(world, block.x, block.y, sea_level) {
                if ground < self.water.bed[cell] {
                    self.water.bed[cell] = ground;
                    self.bed_changed = true;
                }
            }
        }
    }

    /// Once the wave has passed: the sea refilled, the hollows of the land it flooded left as
    /// lagoons, and sand laid on the land it covered.
    fn silt(&mut self, world: &ChunkMap, edits: &mut EditStream, rng: &mut impl Rng) {
        for patch in self.leftovers() {
            for (pos, edit) in patch.edits() {
                edits.push(pos, edit);
            }
        }
        for cell in 0..GRID * GRID {
            if self.water.sea[cell] {
                continue;
            }
            let (i, j) = (cell % GRID, cell / GRID);
            let bed = self.water.bed[cell] as i32;
            let depth = self.water.depth[cell];
            if depth >= 1.0 {
                // a lagoon
                let top = bed + depth.floor() as i32;
                for column in columns(&self.water.domain, i, j) {
                    for y in bed..top {
                        edits.push(
                            IVec3::new(column.x, y, column.y),
                            Edit::put(BlockId::Water).only_if(None).forced(),
                        );
                    }
                }
            } else if self.reached[cell] >= 0.6 && rng.gen_bool(0.45) {
                for column in columns(&self.water.domain, i, j) {
                    let ground = IVec3::new(column.x, bed - 1, column.y);
                    let Some(block) = world.get_block(ground) else {
                        continue;
                    };
                    if matches!(block.id, BlockId::Grass | BlockId::Dirt) {
                        edits.push(ground, Edit::put(BlockId::Sand).only_if(Some(block.id)));
                        // what grew on it goes with the grass
                        let over = ground + IVec3::Y;
                        let plant = world
                            .get_block(over)
                            .map(|b| b.id)
                            .filter(|&id| is_plant(id));
                        if let Some(plant) = plant {
                            edits.push(over, Edit::break_block(false).only_if(Some(plant)));
                        }
                    }
                }
            }
        }
    }

    /// What a player who comes within reach must be told beyond the `Begin`: the ground and the
    /// water as they are.
    pub fn catch_up(&self, spec: &DisasterSpec) -> Vec<DisasterMsg> {
        vec![
            self.bed_message(spec),
            DisasterMsg::TsunamiKeyframe {
                id: spec.id,
                tick: spec.tick_at(self.stepped),
                depth: pack_depths(&self.water.depth),
            },
        ]
    }

    fn bed_message(&self, spec: &DisasterSpec) -> DisasterMsg {
        DisasterMsg::TsunamiBed {
            id: spec.id,
            sea_level: self.water.sea_level as i16,
            bed: pack_bed(&self.water.bed),
        }
    }

    /// What every player who knows of it must be told this tick: the water twice a second, the
    /// ground when the wave changed it.
    pub fn news(&mut self, spec: &DisasterSpec, now: u64) -> Vec<DisasterMsg> {
        let mut news = Vec::new();
        if self.bed_changed && now >= self.bed_sent + BED_TICKS {
            self.bed_changed = false;
            self.bed_sent = now;
            news.push(self.bed_message(spec));
        }
        if self
            .last_keyframe
            .is_none_or(|last| now >= last + KEYFRAME_TICKS)
        {
            self.last_keyframe = Some(now);
            news.push(DisasterMsg::TsunamiKeyframe {
                id: spec.id,
                tick: spec.tick_at(self.stepped),
                depth: pack_depths(&self.water.depth),
            });
        }
        news
    }
}

/// The block columns (x, z) of the cell (i, j).
fn columns(domain: &Domain, i: usize, j: usize) -> [IVec2; (CELL * CELL) as usize] {
    let corner = domain.block_of(i, j);
    [
        corner,
        corner + IVec2::X,
        corner + IVec2::Y,
        corner + IVec2::ONE,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::edits::BUDGET;
    use shared::world::disasters::{DisasterId, DisasterKind};
    use shared::world::WorldRules;

    const SEA: i32 = 62;
    /// The coast runs along z from -`HALF` to `HALF`; the sea is at x < 0, the beach rises to
    /// the plain at x = `PLAIN`.
    const HALF: i32 = 40;
    const PLAIN: i32 = 40;

    /// A strip of coast across the domain of `spec`: deep sea, a beach rising to a plain, and a
    /// plank hut on the plain. The rest of the domain is not loaded.
    fn coast() -> ServerWorldMap {
        let (min, max) = (IVec3::new(-150, 40, -HALF), IVec3::new(110, 80, HALF));
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(min, max),
            ..Default::default()
        };
        for x in min.x..=max.x {
            let ground = if x < 0 {
                SEA - 12
            } else if x < PLAIN {
                SEA - 12 + x * 14 / PLAIN
            } else {
                SEA + 2
            };
            let (low, high) = (IVec3::new(x, min.y, min.z), IVec3::new(x, ground, max.z));
            map.chunks.fill_box(low, high, BlockId::Sand);
            if ground < SEA - 1 {
                map.chunks.fill_box(
                    IVec3::new(x, ground + 1, min.z),
                    IVec3::new(x, SEA - 1, max.z),
                    BlockId::Water,
                );
            }
        }
        map.chunks.fill_box(
            IVec3::new(70, SEA + 3, -3),
            IVec3::new(74, SEA + 6, 3),
            BlockId::OakPlanks,
        );
        map.chunks.take_changed_blocks();
        map
    }

    fn spec(power: u8, world: &ChunkMap) -> DisasterSpec {
        let (origin, heading) = place(
            world,
            Vec3::new(PLAIN as f32, SEA as f32 + 3.0, 0.0),
            Vec2::NEG_X,
            None,
        )
        .expect("the sea ahead");
        DisasterSpec {
            id: DisasterId(1),
            kind: DisasterKind::Tsunami,
            seed: 3,
            origin,
            heading,
            power,
            start_tick: 0,
        }
    }

    /// Runs the tsunami from `from` to `to` seconds, its edits applied as the director does.
    fn run(
        state: &mut TsunamiState,
        spec: &DisasterSpec,
        map: &mut ServerWorldMap,
        edits: &mut EditStream,
        (from, to): (f32, f32),
    ) {
        let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(5);
        let rules = WorldRules::default();
        let (mut thrown, mut launched) = (Vec::new(), 0);
        let mut seconds = from;
        while seconds < to {
            let now = spec.tick_at(seconds);
            state.step(
                spec,
                map,
                seconds,
                now,
                0,
                edits,
                &mut thrown,
                &mut launched,
                &mut rng,
            );
            edits.apply(map, &rules, BUDGET * 4, &mut rng);
            seconds += STEP;
        }
    }

    fn top_water(map: &ServerWorldMap, x: i32) -> Option<i32> {
        (40..SEA + 8).rev().find(|&y| {
            map.chunks
                .get_block(IVec3::new(x, y, 0))
                .is_some_and(|b| b.id == BlockId::Water)
        })
    }

    #[test]
    fn a_tsunami_comes_from_the_open_sea_and_none_without_one() {
        let map = coast();
        let feet = Vec3::new(PLAIN as f32 + 10.0, SEA as f32 + 3.0, 0.0);
        // looking inland, the sea behind is found all the same
        for facing in [Vec2::NEG_X, Vec2::X] {
            let (origin, heading) = place(&map.chunks, feet, facing, None).unwrap();
            assert!(origin.x < 0 && origin.y == SEA, "{origin}");
            assert!(heading.x > 0.9, "toward the land: {heading}");
        }
        // inland, with no sea within reach
        let field = ChunkMap::with_loaded_region(IVec3::new(-40, 0, -40), IVec3::new(40, 8, 40));
        assert!(place(&field, Vec3::new(0.0, 5.0, 0.0), Vec2::X, None).is_none());
    }

    #[test]
    fn the_sea_drawn_back_is_laid_bare_then_refilled_to_its_level() {
        let mut map = coast();
        let spec = spec(3, &map.chunks);
        map.chunks.disasters.insert(spec);
        let mut state = TsunamiState::new(&spec, &map.chunks, None);
        let mut edits = EditStream::default();
        // the shallows by the beach hold water before
        let shallows = PLAIN / 3;
        assert!(top_water(&map, shallows).is_some());
        let trough = spec.durations()[Phase::Omen as usize];
        run(&mut state, &spec, &mut map, &mut edits, (0.0, trough));
        assert!(
            top_water(&map, shallows).is_none(),
            "the drawdown left the shallows under water"
        );
        // settled: the sea is back at its level
        let scar = spec.phase_start(Phase::Scar);
        run(&mut state, &spec, &mut map, &mut edits, (scar, scar + 2.0));
        assert_eq!(top_water(&map, shallows), Some(SEA - 1));
    }

    #[test]
    fn the_wave_tears_the_hut_it_reaches_and_leaves_the_ground() {
        let mut map = coast();
        let spec = spec(5, &map.chunks);
        map.chunks.disasters.insert(spec);
        let mut state = TsunamiState::new(&spec, &map.chunks, None);
        let mut edits = EditStream::default();
        let planks = |map: &ServerWorldMap| {
            let mut count = 0;
            for x in 70..=74 {
                for y in SEA + 3..=SEA + 6 {
                    for z in -3..=3 {
                        if map
                            .chunks
                            .get_block(IVec3::new(x, y, z))
                            .is_some_and(|b| b.id == BlockId::OakPlanks)
                        {
                            count += 1;
                        }
                    }
                }
            }
            count
        };
        let before = planks(&map);
        let peak = spec.phase_start(Phase::Peak);
        run(&mut state, &spec, &mut map, &mut edits, (0.0, peak));
        let reached =
            (0..GRID * GRID).any(|cell| !state.water().sea[cell] && state.reached[cell] > 1.0);
        assert!(reached, "the wave never came ashore");
        assert!(planks(&map) < before, "the hut stands whole");
        let ground = (PLAIN..=110).all(|x| {
            map.chunks
                .get_block(IVec3::new(x, SEA + 2, 0))
                .is_some_and(|block| block.id == BlockId::Sand)
        });
        assert!(ground, "the wave dug the plain");
    }
}
