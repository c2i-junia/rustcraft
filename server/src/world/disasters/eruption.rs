//! The eruption on the server: the cone that grows, the vent, the lava, the bombs, the surges
//! and the ash.
//!
//! Through the omen, cracks of magma run out from the vent. The rise opens with a blast that digs
//! the vent and throws its blocks, then the cone swells self-similarly (`eruption::Cone`): each
//! world tick lays the thin shell between its last profile and the new one, of cinder in strata of
//! basalt, magma round the vent, over whatever stood there; magma bombs fly from the crater. At
//! the peak a lava lake fills the crater, lava rivers run down the flanks along the steepest way
//! and crust into basalt behind their fronts, the pyroclastic flows roll down their sectors
//! burning what they cross, volcanic ash buries the land around and lightning strikes in the
//! column. What is still molten when it ends cools at once (`leftovers`).

use std::f32::consts::TAU;

use bevy::math::{IVec2, IVec3, Vec2, Vec3, Vec3Swizzles};
use bevy::platform::collections::HashMap;
use rand::Rng;
use shared::players::fire::LAVA_BURNING_TICKS;
use shared::players::game_mode::DamageSource;
use shared::world::disasters::debris::{DebrisLaunch, DebrisMode};
use shared::world::disasters::eruption::{self, Cone, Surge};
use shared::world::disasters::{DisasterSpec, Phase, STEP};
use shared::world::fire::flammability;
use shared::world::{global_block_to_chunk_pos, BlockId, BlockTransparency, ChunkMap};

use super::edits::{Edit, EditStream, Patch};
use super::tornado::{natural_ground, top_block};
use crate::world::data::ServerWorldMap;

/// A column whose ground was not looked at yet.
const UNSAMPLED: i16 = i16::MIN;
/// The cone looks at one of its columns in so many each world tick: it grows slowly.
const PASSES: i32 = 4;
/// The columns of the ash fall drawn each world tick, at its thickest.
const ASH_SAMPLES: usize = 160;
/// How long the edges and the core of a lava river stay molten, in seconds.
const EDGE_CRUST: (f32, f32) = (10.0, 18.0);
const CORE_CRUST: (f32, f32) = (28.0, 45.0);
/// How fast the front of a lava river runs, in blocks per second.
const RIVER_SPEED: (f32, f32) = (1.0, 2.0);
/// The most blocks the vent's blast throws.
const BLAST_THROWS: usize = 48;
/// How long mobs caught in a pyroclastic flow burn, in ticks.
const MOB_BURNING_TICKS: u16 = 200;
/// The cone lays no more while the edit stream holds this many edits: an eruption started some
/// seconds in grows its whole cone at once, which would push the farthest edits out.
const CONE_BACKLOG: usize = 30_000;
/// The longest a lava river waits for the cone to be laid ahead of it, in seconds.
const RIVER_PATIENCE: f32 = 20.0;

/// The blocks of an eruption that the content defines (`disasters.ron`), basalt if it does not.
#[derive(Debug, Clone, Copy)]
struct Blocks {
    cinder: BlockId,
    ash: BlockId,
    charred_log: BlockId,
}

impl Blocks {
    fn of_content() -> Self {
        let named = |name: &str| BlockId::from_name(name).unwrap_or(BlockId::Basalt);
        Self {
            cinder: named("cinder"),
            ash: named("volcanic_ash"),
            charred_log: named("charred_log"),
        }
    }
}

/// The front of a lava river.
#[derive(Debug, Clone)]
struct River {
    /// When it spills over the rim, in seconds.
    start: f32,
    at: Vec2,
    heading: Vec2,
    speed: f32,
    width: f32,
    travelled: f32,
    /// The last column it laid its lava across.
    cell: IVec2,
    /// The cells in a row it found no lower ground.
    flat: u32,
    /// How long it has waited for the cone ahead, in seconds.
    waited: f32,
    done: bool,
}

/// What an eruption remembers.
#[derive(Debug)]
pub struct EruptionState {
    cone: Cone,
    blocks: Blocks,
    /// The column of the vent.
    vent: IVec2,
    /// The top block of the ground the cone is born on, at the vent.
    base: i32,
    /// The half side of the square of columns the cone covers, around the vent.
    reach: i32,
    /// The top of the land of each column before the cone, `UNSAMPLED` until the cone nears.
    ground: Vec<i16>,
    /// The top of what the cone laid on each column, the ground until it reaches it.
    top: Vec<i16>,
    /// The share of the columns looked at this tick (`PASSES`).
    pass: i32,
    /// How far each crack of the omen has run, in blocks.
    cracks: Vec<f32>,
    blasted: bool,
    /// The world ticks of the peak so far: the lake fills once the cone's last pass is laid.
    peak_ticks: u32,
    lake: bool,
    rivers: Vec<River>,
    /// The lava it laid that has not crusted yet, and when it crusts, in seconds.
    molten: Vec<(IVec3, f32)>,
    /// The lava it laid whose crusting was asked: the edit stream may not have laid it yet.
    crusted: Vec<IVec3>,
    /// The layers of ash laid on each column.
    ashed: HashMap<IVec2, u8>,
    surges: Vec<Surge>,
    /// How far from the vent each surge has burnt.
    burnt: Vec<f32>,
    next_strike: f32,
}

impl EruptionState {
    pub fn new(spec: &DisasterSpec, _world: &ChunkMap) -> Self {
        let cone = Cone::of(spec);
        let reach = cone.base_radius.ceil() as i32 + 2;
        let side = (2 * reach + 1) as usize;
        let count = 2 + usize::from(spec.power >= 3) + usize::from(spec.power >= 5);
        let peak = spec.phase_start(Phase::Peak);
        let rivers = (0..count)
            .map(|index| {
                let salt = 200 + index as u64 * 5;
                let angle = TAU * (index as f32 + 0.7 * spec.unit(salt)) / count as f32;
                River {
                    start: peak - 10.0 + 9.0 * index as f32 + 6.0 * spec.unit(salt + 1),
                    at: Vec2::ZERO,
                    heading: Vec2::from_angle(angle),
                    speed: RIVER_SPEED.0 + (RIVER_SPEED.1 - RIVER_SPEED.0) * spec.unit(salt + 2),
                    width: 2.0 + 2.0 * spec.unit(salt + 3),
                    travelled: 0.0,
                    cell: IVec2::MAX,
                    flat: 0,
                    waited: 0.0,
                    done: false,
                }
            })
            .collect();
        let surges = eruption::surges(spec);
        Self {
            cone,
            blocks: Blocks::of_content(),
            vent: spec.origin.xz(),
            base: spec.origin.y - 1,
            reach,
            ground: vec![UNSAMPLED; side * side],
            top: vec![UNSAMPLED; side * side],
            pass: 0,
            cracks: vec![0.0; 5 + usize::from(spec.power)],
            blasted: false,
            peak_ticks: 0,
            lake: false,
            rivers,
            molten: Vec::new(),
            crusted: Vec::new(),
            ashed: HashMap::new(),
            burnt: vec![0.0; surges.len()],
            surges,
            next_strike: peak + 2.0,
        }
    }

    /// What must change for it to be settled now: the lava it laid cooled into basalt, that
    /// which crusted already too, in case its crusting has not been laid yet.
    pub fn leftovers(&self) -> Vec<Patch> {
        let molten = self.molten.iter().map(|&(pos, _)| pos);
        molten
            .chain(self.crusted.iter().copied())
            .map(|pos| Patch {
                base: pos,
                height: 1,
                to: Some(BlockId::Basalt),
                only_if: Some(BlockId::Lava),
            })
            .collect()
    }

    /// One world tick; the column a lightning strikes, if one does.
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
    ) -> Option<IVec3> {
        let (phase, progress) = spec.phase_at(seconds)?;
        if phase == Phase::Omen {
            self.crack(spec, &map.chunks, progress, edits);
        } else if !self.blasted {
            self.blast(spec, &map.chunks, now, room, edits, thrown, launched, rng);
        }
        self.grow(spec, &map.chunks, eruption::growth(spec, seconds), edits);
        self.throw_bombs(spec, phase, progress, now, room, thrown, launched, rng);
        if phase >= Phase::Peak {
            self.peak_ticks += 1;
            let crater_laid = self.laid(&map.chunks, self.vent.x, self.vent.y);
            if !self.lake && self.peak_ticks > PASSES as u32 && crater_laid {
                self.fill_the_crater(spec, &map.chunks, edits, rng);
            }
        }
        self.flow_rivers(&map.chunks, seconds, edits, rng);
        self.crust(seconds, edits);
        if matches!(phase, Phase::Peak | Phase::Wane) {
            let (_, strength) = eruption::column(spec, seconds);
            self.fall_ash(&map.chunks, strength, edits, rng);
        }
        self.roll_surges(map, seconds, edits, rng);
        self.lift_bodies(map);
        self.strike(&map.chunks, phase, seconds, rng)
    }

    /// The index of the column (x, z) in `ground` and `top`, if the cone covers it.
    fn index(&self, x: i32, z: i32) -> Option<usize> {
        let (dx, dz) = (x - self.vent.x, z - self.vent.y);
        if dx.abs() > self.reach || dz.abs() > self.reach {
            return None;
        }
        let side = 2 * self.reach + 1;
        Some(((dz + self.reach) * side + dx + self.reach) as usize)
    }

    /// The top of the land of the column (x, z) before the cone, looked at once; `None` while
    /// its chunk is not loaded.
    fn ground_of(&mut self, world: &ChunkMap, x: i32, z: i32, index: usize) -> Option<i32> {
        if self.ground[index] != UNSAMPLED {
            return Some(i32::from(self.ground[index]));
        }
        let at = IVec3::new(x, self.base, z);
        if !world.is_chunk_loaded(global_block_to_chunk_pos(&at)) {
            return None;
        }
        let low = self.base - 40;
        let ground = terrain_top(world, x, z, low, self.base + 40).map_or(low, |(y, _)| y);
        self.ground[index] = ground as i16;
        self.top[index] = ground as i16;
        Some(ground)
    }

    /// Whether the land of the column (x, z) stands as high as the cone laid it.
    fn laid(&self, world: &ChunkMap, x: i32, z: i32) -> bool {
        let Some(top) = self.index(x, z).map(|index| self.top[index]) else {
            return true;
        };
        if top == UNSAMPLED {
            return true;
        }
        let top = i32::from(top);
        top_block(world, x, z, top - 2, top + 8).is_some_and(|(y, _)| y >= top)
    }

    /// The highest a block of the eruption may stand on the column (x, z).
    fn ceiling(&self, x: i32, z: i32) -> i32 {
        match self.index(x, z).map(|index| self.top[index]) {
            Some(top) if top != UNSAMPLED => i32::from(top) + 8,
            _ => self.base + 40,
        }
    }

    fn vent_centre(&self) -> Vec2 {
        self.vent.as_vec2() + 0.5
    }

    /// The omen: cracks of magma run out from the vent through the ground.
    fn crack(
        &mut self,
        spec: &DisasterSpec,
        world: &ChunkMap,
        progress: f32,
        edits: &mut EditStream,
    ) {
        let count = self.cracks.len();
        let length = self.cone.crater_radius + self.cone.base_radius * 0.6 * progress;
        for crack in 0..count {
            let angle = TAU * (crack as f32 + spec.unit(300 + crack as u64)) / count as f32;
            let direction = Vec2::from_angle(angle);
            while self.cracks[crack] < length {
                let along = self.cracks[crack];
                self.cracks[crack] += 1.0;
                let wiggle = 2.5 * (along * 0.23 + angle * 3.0).sin();
                let at = self.vent_centre() + direction * along + direction.perp() * wiggle;
                let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
                if let Some((y, id)) = terrain_top(world, x, z, self.base - 12, self.base + 12) {
                    if natural_ground(id) {
                        let edit = Edit::put(BlockId::Magma).only_if(Some(id));
                        edits.push(IVec3::new(x, y, z), edit);
                    }
                }
            }
        }
    }

    /// The opening of the rise: a blast digs the vent, with what stood over it, and throws its
    /// blocks.
    #[allow(clippy::too_many_arguments)]
    fn blast(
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
        self.blasted = true;
        let pit = (self.cone.crater_radius * 0.75).max(2.5);
        let reach = pit.ceil() as i32;
        let mut throws = room.saturating_sub(thrown.len()).min(BLAST_THROWS);
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let distance = Vec2::new(dx as f32, dz as f32).length();
                if distance > pit {
                    continue;
                }
                let (x, z) = (self.vent.x + dx, self.vent.y + dz);
                let Some(index) = self.index(x, z) else {
                    continue;
                };
                let Some(ground) = self.ground_of(world, x, z, index) else {
                    continue;
                };
                let depth = (3.0 + 4.0 * (1.0 - distance / pit)).round() as i32;
                let bottom = ground - depth;
                for y in bottom + 1..=ground + 12 {
                    let pos = IVec3::new(x, y, z);
                    let Some(block) = world.get_block(pos) else {
                        continue;
                    };
                    edits.push(pos, Edit::break_block(false).forced());
                    let solid = block.id.get_visibility() == BlockTransparency::Solid;
                    if throws > 0 && solid && rng.gen_bool(0.3) {
                        throws -= 1;
                        *launched += 1;
                        let out = Vec2::new(dx as f32, dz as f32)
                            .normalize_or(Vec2::from_angle(rng.gen_range(0.0..TAU)));
                        let push = rng.gen_range(4.0..14.0);
                        thrown.push(DebrisLaunch {
                            id: *launched,
                            disaster: spec.id,
                            block: block.id,
                            // from over the pit, not from inside the ground still there
                            from: Vec3::new(
                                x as f32 + 0.5,
                                (ground + 3) as f32 + rng.gen_range(0.0..3.0),
                                z as f32 + 0.5,
                            ),
                            velocity: Vec3::new(
                                out.x * push,
                                rng.gen_range(22.0..38.0),
                                out.y * push,
                            ),
                            spin: random_spin(rng),
                            tick: now,
                            mode: DebrisMode::Ballistic,
                        });
                    }
                }
                self.top[index] = self.top[index].min(bottom as i16);
            }
        }
    }

    /// Lays the shell between the cone's last profile and its profile at `growth`: never lower,
    /// it only adds.
    fn grow(&mut self, spec: &DisasterSpec, world: &ChunkMap, growth: f32, edits: &mut EditStream) {
        if growth <= 0.0 {
            return;
        }
        self.pass = (self.pass + 1) % PASSES;
        let radius = self.cone.base_radius * growth;
        let reach = (radius.ceil() as i32 + 1).min(self.reach);
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                if (dx & 1) | ((dz & 1) << 1) != self.pass {
                    continue;
                }
                let distance = Vec2::new(dx as f32, dz as f32).length();
                let height = self.cone.height_at(distance, growth);
                if height <= 0.0 {
                    continue;
                }
                let (x, z) = (self.vent.x + dx, self.vent.y + dz);
                let Some(index) = self.index(x, z) else {
                    continue;
                };
                let Some(ground) = self.ground_of(world, x, z, index) else {
                    continue;
                };
                // near the vent it stands on the vent's ground, at its foot on the land's, so
                // that it rises from a valley as from a field without a cliff
                let on_vent = 1.0 - smoothstep(0.5, 1.0, distance / radius);
                let floor = ground as f32 + (self.base - ground) as f32 * on_vent;
                let target = (floor + height).floor() as i32;
                let top = i32::from(self.top[index]);
                if target <= top {
                    continue;
                }
                if edits.len() > CONE_BACKLOG {
                    return;
                }
                for y in top + 1..=target {
                    let block = self.cone_block(spec, dx, dz, y, distance);
                    edits.push(IVec3::new(x, y, z), Edit::put(block).forced());
                }
                self.top[index] = target as i16;
            }
        }
    }

    /// The block of the cone at (dx, y, dz) from the vent: magma round the vent, cinder in
    /// wavy strata of basalt on the flanks.
    fn cone_block(&self, spec: &DisasterSpec, dx: i32, dz: i32, y: i32, distance: f32) -> BlockId {
        let crater = self.cone.crater_radius;
        if distance < crater * 0.8 {
            return BlockId::Magma;
        }
        let noise = hash(spec.seed, dx, y, dz);
        if distance < crater * 1.8 && noise < 0.08 {
            return BlockId::Magma;
        }
        let wave = (dx as f32 * 0.21).sin() + (dz as f32 * 0.17).cos();
        let band = ((y as f32 + wave * 1.5) / 3.0).floor() as i32;
        if band.rem_euclid(3) == 0 || noise > 0.9 {
            BlockId::Basalt
        } else {
            self.blocks.cinder
        }
    }

    /// Magma bombs from the crater, while it erupts.
    #[allow(clippy::too_many_arguments)]
    fn throw_bombs(
        &mut self,
        spec: &DisasterSpec,
        phase: Phase,
        progress: f32,
        now: u64,
        room: usize,
        thrown: &mut Vec<DebrisLaunch>,
        launched: &mut u32,
        rng: &mut impl Rng,
    ) {
        let rate = match phase {
            Phase::Rise => 0.05 + 0.08 * progress,
            Phase::Peak => 0.15,
            Phase::Wane => 0.05 * (1.0 - progress),
            Phase::Omen | Phase::Scar => 0.0,
        } * (0.6 + 0.1 * f32::from(spec.power));
        if thrown.len() >= room || !rng.gen_bool(f64::from(rate.min(1.0))) {
            return;
        }
        let floor = self
            .index(self.vent.x, self.vent.y)
            .map(|index| self.top[index])
            .filter(|&top| top != UNSAMPLED)
            .map_or(self.base, i32::from);
        let out = Vec2::from_angle(rng.gen_range(0.0..TAU));
        let offset = out * rng.gen_range(0.0..self.cone.crater_radius * 0.5);
        let push = rng.gen_range(5.0..16.0);
        *launched += 1;
        thrown.push(DebrisLaunch {
            id: *launched,
            disaster: spec.id,
            block: BlockId::Magma,
            from: Vec3::new(
                self.vent_centre().x + offset.x,
                floor as f32 + 2.5,
                self.vent_centre().y + offset.y,
            ),
            velocity: Vec3::new(out.x * push, rng.gen_range(24.0..40.0), out.y * push),
            spin: random_spin(rng),
            tick: now,
            mode: DebrisMode::Ballistic,
        });
    }

    /// The lava lake of the crater, from the peak: it cools through the scar.
    fn fill_the_crater(
        &mut self,
        spec: &DisasterSpec,
        world: &ChunkMap,
        edits: &mut EditStream,
        rng: &mut impl Rng,
    ) {
        self.lake = true;
        let lake = self.cone.crater_radius * 0.7;
        let reach = lake.ceil() as i32;
        let scar = spec.phase_start(Phase::Scar);
        let length = spec.durations()[Phase::Scar as usize];
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                if Vec2::new(dx as f32, dz as f32).length() > lake {
                    continue;
                }
                let (x, z) = (self.vent.x + dx, self.vent.y + dz);
                let Some(index) = self.index(x, z) else {
                    continue;
                };
                if self.ground_of(world, x, z, index).is_none() {
                    continue;
                }
                let pos = IVec3::new(x, i32::from(self.top[index]), z);
                edits.push(pos, Edit::put(BlockId::Lava).forced());
                let cools = scar + rng.gen_range(0.1..0.8) * length;
                self.molten.push((pos, cools));
            }
        }
    }

    /// Moves the front of each lava river down the steepest way and lays its lava across.
    fn flow_rivers(
        &mut self,
        world: &ChunkMap,
        seconds: f32,
        edits: &mut EditStream,
        rng: &mut impl Rng,
    ) {
        let longest = self.cone.base_radius * 1.8;
        for index in 0..self.rivers.len() {
            let mut river = self.rivers[index].clone();
            if river.done || seconds < river.start {
                continue;
            }
            if river.travelled == 0.0 {
                river.at = self.vent_centre() + river.heading * self.cone.crater_radius * 1.05;
            }
            // it waits for the cone to be laid where it goes (an eruption started some seconds
            // in grows its whole cone at once, which the edit stream takes a while to lay)
            let ahead = river.at + river.heading;
            let ready = self.laid(world, ahead.x.floor() as i32, ahead.y.floor() as i32);
            if !ready && river.waited < RIVER_PATIENCE {
                river.waited += STEP;
                self.rivers[index] = river;
                continue;
            }
            river.at += river.heading * river.speed * STEP;
            river.travelled += river.speed * STEP;
            let cell = river.at.floor().as_ivec2();
            if cell != river.cell {
                river.cell = cell;
                let met_water = self.lay_lava(world, &river, seconds, edits, rng);
                let height = |at: Vec2| {
                    let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
                    terrain_top(world, x, z, self.base - 40, self.ceiling(x, z)).map(|(y, _)| y)
                };
                match height(river.at) {
                    Some(here) => {
                        let mut down = Vec2::ZERO;
                        let mut lower = false;
                        for step in 0..8 {
                            let direction = Vec2::from_angle(step as f32 * TAU / 8.0);
                            if let Some(there) = height(river.at + direction * 2.0) {
                                down += direction * (here - there) as f32;
                                lower |= there < here;
                            }
                        }
                        let wander = (river.travelled * 0.15 + index as f32 * 7.0).sin() * 0.35;
                        river.heading = (river.heading * 1.6
                            + down.normalize_or_zero()
                            + river.heading.perp() * wander)
                            .normalize_or(river.heading);
                        river.flat = if lower { 0 } else { river.flat + 1 };
                    }
                    None => river.done = true,
                }
                river.done |= met_water || river.flat > 12 || river.travelled > longest;
            }
            self.rivers[index] = river;
        }
    }

    /// Lays the lava of `river` across its front, flush in the ground: it crusts from its
    /// edges. Where it meets water it turns to obsidian and stops: says if it met it.
    fn lay_lava(
        &mut self,
        world: &ChunkMap,
        river: &River,
        seconds: f32,
        edits: &mut EditStream,
        rng: &mut impl Rng,
    ) -> bool {
        let half = river.width * 0.5;
        let across = river.heading.perp();
        let mut met_water = false;
        let mut offset = -half;
        while offset <= half + 0.01 {
            let at = river.at + across * offset;
            let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
            let edge = offset.abs() > half - 0.75;
            offset += 1.0;
            let ceiling = self.ceiling(x, z);
            let low = self.base - 40;
            match top_block(world, x, z, low, ceiling) {
                Some((y, id)) if id == BlockId::Water => {
                    let edit = Edit::put(BlockId::Obsidian)
                        .only_if(Some(BlockId::Water))
                        .forced();
                    edits.push(IVec3::new(x, y, z), edit);
                    met_water = true;
                    continue;
                }
                _ => {}
            }
            let Some((y, id)) = terrain_top(world, x, z, low, ceiling) else {
                continue;
            };
            if id == BlockId::Lava || id == BlockId::Bedrock {
                continue;
            }
            let pos = IVec3::new(x, y, z);
            edits.push(pos, Edit::put(BlockId::Lava).forced());
            if world
                .get_block(pos + IVec3::Y)
                .is_some_and(|block| is_plant(block.id))
            {
                edits.push(pos + IVec3::Y, Edit::break_block(false));
            }
            let (soon, late) = if edge { EDGE_CRUST } else { CORE_CRUST };
            self.molten.push((pos, seconds + rng.gen_range(soon..late)));
            // what burns beside it catches
            for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
                for up in 1..=2 {
                    let next = pos + side + IVec3::Y * up;
                    let Some(block) = world.get_block(next) else {
                        continue;
                    };
                    if flammability(block.id).is_some() && rng.gen_bool(0.3) {
                        edits.push(next, Edit::put(BlockId::Fire).only_if(Some(block.id)));
                    }
                }
            }
        }
        met_water
    }

    /// The lava whose time has come crusts into basalt.
    fn crust(&mut self, seconds: f32, edits: &mut EditStream) {
        let crusted = &mut self.crusted;
        self.molten.retain(|&(pos, when)| {
            if seconds < when {
                return true;
            }
            let edit = Edit::put(BlockId::Basalt)
                .only_if(Some(BlockId::Lava))
                .forced();
            edits.push(pos, edit);
            crusted.push(pos);
            false
        });
    }

    /// Volcanic ash falls on the land around, thicker near the cone.
    fn fall_ash(
        &mut self,
        world: &ChunkMap,
        strength: f32,
        edits: &mut EditStream,
        rng: &mut impl Rng,
    ) {
        let radius = self.cone.ash_radius();
        // around the cone, not on it: the cone is of its own cinder, dark under the grey land
        let inner = self.cone.base_radius * 0.85;
        let samples = (ASH_SAMPLES as f32 * strength.clamp(0.0, 1.0)) as usize;
        for _ in 0..samples {
            let spread = rng.gen_range(0.0f32..1.0);
            let distance = (inner * inner + (radius * radius - inner * inner) * spread).sqrt();
            let chance = (1.25 - distance / radius).clamp(0.15, 1.0);
            if !rng.gen_bool(f64::from(chance)) {
                continue;
            }
            let at = self.vent_centre() + Vec2::from_angle(rng.gen_range(0.0..TAU)) * distance;
            let column = at.floor().as_ivec2();
            let most = if distance < self.cone.base_radius * 1.3 {
                2
            } else {
                1
            };
            let laid = self.ashed.get(&column).copied().unwrap_or(0);
            if laid >= most {
                continue;
            }
            let ceiling = self.ceiling(column.x, column.y) + 24;
            let Some((y, id)) = top_block(world, column.x, column.y, ceiling - 80, ceiling) else {
                continue;
            };
            let pos = IVec3::new(column.x, y, column.y);
            if is_plant(id) {
                edits.push(pos, Edit::put(self.blocks.ash).only_if(Some(id)));
            } else if id.get_visibility() == BlockTransparency::Solid && !is_tree(id) {
                edits.push(pos + IVec3::Y, Edit::put(self.blocks.ash).only_if(None));
            } else {
                continue;
            }
            self.ashed.insert(column, laid + 1);
        }
    }

    /// The pyroclastic flows: each front burns the ring it crossed since the last tick (leaves
    /// gone, logs charred, grass ashen, what burns alight) and the players and mobs it reaches.
    fn roll_surges(
        &mut self,
        map: &mut ServerWorldMap,
        seconds: f32,
        edits: &mut EditStream,
        rng: &mut impl Rng,
    ) {
        for index in 0..self.surges.len() {
            let surge = self.surges[index];
            let Some(front) = surge.front(seconds) else {
                continue;
            };
            let mut distance = self.burnt[index].max(self.cone.crater_radius);
            while distance < front {
                let arc = (2.0 * surge.spread * distance / 0.8).ceil().max(1.0) as i32;
                for step in 0..=arc {
                    let angle = -surge.spread + 2.0 * surge.spread * step as f32 / arc as f32;
                    let direction = surge.direction.rotate(Vec2::from_angle(angle));
                    let at = self.vent_centre() + direction * distance;
                    self.burn_column(&map.chunks, at.floor().as_ivec2(), edits, rng);
                }
                distance += 0.8;
            }
            self.burnt[index] = front.max(self.burnt[index]);
            // who it reaches burns
            let caught = |position: Vec3, base: f32| {
                let offset = position.xz() - self.vent_centre();
                let distance = offset.length();
                surge.covers(offset)
                    && distance <= front + 2.0
                    && distance >= front - 12.0
                    && position.y < base + 24.0
            };
            let base = self.base as f32 + self.cone.height;
            for player in map.players.values_mut() {
                if caught(player.position, base) {
                    player.burning_ticks = player.burning_ticks.max(LAVA_BURNING_TICKS);
                    player.hurt(3, DamageSource::Fire);
                }
            }
            for (&id, mob) in map.mobs.iter_mut() {
                if !mob.kind.is_projectile() && !mob.kind.is_vehicle() && caught(mob.position, base)
                {
                    mob.hex.burning = mob.hex.burning.max(MOB_BURNING_TICKS);
                    map.changed_mobs.insert(id);
                }
            }
        }
    }

    /// Burns the column `column` from its treetops down to its land.
    fn burn_column(
        &self,
        world: &ChunkMap,
        column: IVec2,
        edits: &mut EditStream,
        rng: &mut impl Rng,
    ) {
        let high = self.ceiling(column.x, column.y) + 24;
        for y in (high - 64..=high).rev() {
            let pos = IVec3::new(column.x, y, column.y);
            let Some(block) = world.get_block(pos) else {
                continue;
            };
            let id = block.id;
            if is_leaves(id) {
                edits.push(pos, Edit::break_block(false).only_if(Some(id)));
            } else if is_tree(id) {
                edits.push(pos, Edit::put(self.blocks.charred_log).only_if(Some(id)));
            } else if id == BlockId::Grass {
                edits.push(pos, Edit::put(self.blocks.ash).only_if(Some(id)));
                return;
            } else if is_plant(id) {
                edits.push(pos, Edit::break_block(false).only_if(Some(id)));
            } else if flammability(id).is_some() {
                if rng.gen_bool(0.3) {
                    edits.push(pos + IVec3::Y, Edit::put(BlockId::Fire).only_if(None));
                }
            } else if natural_ground(id) || id.get_visibility() == BlockTransparency::Liquid {
                return;
            }
        }
    }

    /// Lifts the players and the mobs the growing cone would bury onto its surface.
    fn lift_bodies(&self, map: &mut ServerWorldMap) {
        let surface_under = |position: Vec3, feet: f32| {
            let column = position.xz().floor().as_ivec2();
            let index = self.index(column.x, column.y)?;
            let (ground, top) = (self.ground[index], self.top[index]);
            if ground == UNSAMPLED || top == ground {
                return None;
            }
            let surface = f32::from(top) + 1.0;
            (feet < surface - 0.05 && feet > surface - 6.0).then_some(surface)
        };
        for player in map.players.values_mut() {
            let half = player.half_size().y;
            if let Some(surface) = surface_under(player.position, player.position.y - half) {
                let gravity = player.gravity;
                let to = Vec3::new(player.position.x, surface + half + 0.01, player.position.z);
                player.teleport(to, gravity);
            }
        }
        for (&id, mob) in map.mobs.iter_mut() {
            if mob.kind.is_projectile() {
                continue;
            }
            let half = mob.height * 0.5;
            if let Some(surface) = surface_under(mob.position, mob.position.y - half) {
                mob.position.y = surface + half + 0.01;
                map.changed_mobs.insert(id);
            }
        }
    }

    /// Volcanic lightning in the column at the peak, every few seconds: where it strikes.
    fn strike(
        &mut self,
        world: &ChunkMap,
        phase: Phase,
        seconds: f32,
        rng: &mut impl Rng,
    ) -> Option<IVec3> {
        if phase != Phase::Peak || seconds < self.next_strike {
            return None;
        }
        self.next_strike = seconds + rng.gen_range(3.0..6.0);
        let crater = self.cone.crater_radius;
        let at = self.vent_centre()
            + Vec2::from_angle(rng.gen_range(0.0..TAU)) * rng.gen_range(crater * 0.5..crater * 2.5);
        let (x, z) = (at.x.floor() as i32, at.y.floor() as i32);
        let ceiling = self.ceiling(x, z) + 8;
        let y = top_block(world, x, z, self.base - 20, ceiling).map_or(self.base, |(y, _)| y);
        Some(IVec3::new(x, y, z))
    }
}

/// The top of the land in the column (x, z) between `low` and `high`: its highest solid block
/// that is no tree. `None` if there is none there or the column is not loaded.
pub fn terrain_top(
    world: &ChunkMap,
    x: i32,
    z: i32,
    low: i32,
    high: i32,
) -> Option<(i32, BlockId)> {
    (low..=high).rev().find_map(|y| {
        let block = world.get_block(IVec3::new(x, y, z))?;
        let land = block.id.get_visibility() == BlockTransparency::Solid && !is_tree(block.id);
        land.then_some((y, block.id))
    })
}

pub(super) fn is_leaves(id: BlockId) -> bool {
    id.name().is_some_and(|name| name.ends_with("_leaves"))
}

/// Whether `id` is the wood of a tree (and not what a fire left of one).
pub(super) fn is_tree(id: BlockId) -> bool {
    id.name()
        .is_some_and(|name| name.ends_with("_log") && name != "charred_log")
}

/// A plant, which anything replaces: grass, flowers.
pub(super) fn is_plant(id: BlockId) -> bool {
    id.get_visibility() == BlockTransparency::Decoration
        && id.is_replaceable()
        && id != BlockId::Fire
}

pub(super) fn random_spin(rng: &mut impl Rng) -> Vec3 {
    Vec3::new(
        rng.gen_range(-1.0..1.0),
        rng.gen_range(-1.0..1.0),
        rng.gen_range(-1.0..1.0),
    )
    .normalize_or(Vec3::X)
        * rng.gen_range(2.0..9.0)
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A number in [0, 1) for the cell (x, y, z) of the eruption of seed `seed`.
fn hash(seed: u64, x: i32, y: i32, z: i32) -> f32 {
    let mut h = seed
        ^ (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (z as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    h = h.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::disasters::edits::BUDGET;
    use shared::world::disasters::{DisasterId, DisasterKind};
    use shared::world::WorldRules;

    /// The top of the field the tests' volcanoes are born on.
    const FIELD: i32 = 10;

    fn spec() -> DisasterSpec {
        DisasterSpec {
            id: DisasterId(1),
            kind: DisasterKind::Eruption,
            seed: 5,
            origin: IVec3::new(0, FIELD + 1, 0),
            heading: Vec2::X,
            power: 1,
            start_tick: 0,
        }
    }

    /// A flat field of stone over bedrock, as wide as the cone and as high as it grows.
    fn field(spec: &DisasterSpec) -> ServerWorldMap {
        let cone = Cone::of(spec);
        let reach = cone.base_radius.ceil() as i32 + 8;
        let top = FIELD + cone.height as i32 + 16;
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(
                IVec3::new(-reach, 0, -reach),
                IVec3::new(reach, top, reach),
            ),
            ..Default::default()
        };
        let (min, max) = (IVec3::new(-reach, 0, -reach), IVec3::new(reach, 0, reach));
        map.chunks.fill_box(min, max, BlockId::Bedrock);
        map.chunks
            .fill_box(min + IVec3::Y, max + IVec3::Y * FIELD, BlockId::Stone);
        map
    }

    /// Runs the eruption from `from` to `to` seconds, its edits applied as the director does.
    fn run(
        state: &mut EruptionState,
        spec: &DisasterSpec,
        map: &mut ServerWorldMap,
        edits: &mut EditStream,
        from: f32,
        to: f32,
        mut each: impl FnMut(&ServerWorldMap, f32),
    ) {
        let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(11);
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
            edits.apply(map, &rules, BUDGET, &mut rng);
            each(map, seconds);
            seconds += STEP;
        }
    }

    fn height(map: &ServerWorldMap, x: i32, z: i32) -> i32 {
        top_block(&map.chunks, x, z, 0, 200).map_or(0, |(y, _)| y)
    }

    #[test]
    fn an_eruption_raises_a_cone_that_never_lowers() {
        let spec = spec();
        let cone = Cone::of(&spec);
        let mut map = field(&spec);
        let mut state = EruptionState::new(&spec, &map.chunks);
        let mut edits = EditStream::default();
        // columns of the flanks, off the crater the blast digs
        let columns: Vec<(i32, i32)> = (0..8)
            .map(|step| {
                let angle = step as f32 * TAU / 8.0;
                let distance = cone.crater_radius * 1.6 + step as f32 * 2.0;
                let at = Vec2::from_angle(angle) * distance;
                (at.x as i32, at.y as i32)
            })
            .collect();
        let mut last: Vec<i32> = columns.iter().map(|&(x, z)| height(&map, x, z)).collect();
        let peak = spec.phase_start(Phase::Peak);
        run(
            &mut state,
            &spec,
            &mut map,
            &mut edits,
            0.0,
            peak,
            |map, seconds| {
                for (index, &(x, z)) in columns.iter().enumerate() {
                    let now = height(map, x, z);
                    assert!(now >= last[index], "({x}, {z}) lowered at {seconds} s");
                    last[index] = now;
                }
            },
        );
        // whole at the peak, its rim well over the field
        run(
            &mut state,
            &spec,
            &mut map,
            &mut edits,
            peak,
            peak + 2.0,
            |_, _| {},
        );
        let rim = (0..8)
            .map(|step| {
                let at = Vec2::from_angle(step as f32 * TAU / 8.0) * cone.crater_radius;
                height(&map, at.x as i32, at.y as i32)
            })
            .max()
            .unwrap();
        assert!(
            rim as f32 >= FIELD as f32 + cone.height * 0.8,
            "rim at {rim}"
        );
        let foot = cone.base_radius as i32 + 4;
        assert_eq!(height(&map, foot, 0), FIELD, "nothing beyond its foot");
    }

    #[test]
    fn its_lava_crusts_into_basalt_and_all_of_it_cools_when_it_settles() {
        let spec = spec();
        let mut map = field(&spec);
        let mut state = EruptionState::new(&spec, &map.chunks);
        let mut edits = EditStream::default();
        let peak = spec.phase_start(Phase::Peak);
        run(
            &mut state,
            &spec,
            &mut map,
            &mut edits,
            0.0,
            peak + 40.0,
            |_, _| {},
        );
        let molten: Vec<IVec3> = state.molten.iter().map(|&(pos, _)| pos).collect();
        assert!(!molten.is_empty(), "no lava flows at the peak");
        let lava = |map: &ServerWorldMap, pos: IVec3| {
            map.chunks.get_block(pos).map(|block| block.id) == Some(BlockId::Lava)
        };
        assert!(molten.iter().any(|&pos| lava(&map, pos)));
        // the rivers' edges crusted already
        let basalt = |map: &ServerWorldMap| {
            let mut count = 0;
            for x in -60..=60 {
                for z in -60..=60 {
                    if top_block(&map.chunks, x, z, 0, 200).map(|(_, id)| id)
                        == Some(BlockId::Basalt)
                    {
                        count += 1;
                    }
                }
            }
            count
        };
        let crusted = basalt(&map);
        // settled now: what is still molten cools
        for patch in state.leftovers() {
            for (pos, edit) in patch.edits() {
                edits.push(pos, edit);
            }
        }
        let mut rng = <rand::rngs::StdRng as rand::SeedableRng>::seed_from_u64(1);
        while !edits.is_empty() {
            edits.apply(&mut map, &WorldRules::default(), 10_000, &mut rng);
        }
        assert!(molten.iter().all(|&pos| !lava(&map, pos)), "lava left");
        assert!(basalt(&map) > crusted, "the lava did not cool into basalt");
    }
}
