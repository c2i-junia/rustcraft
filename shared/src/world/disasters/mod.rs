//! Natural disasters (`docs/rfcs/disasters.md`): a tornado, a volcanic eruption and a tsunami,
//! started by an operator's `/disaster`. This module holds what the server and the clients both
//! compute: what a disaster is (`DisasterSpec`), its timeline of phases, and the pure fields of
//! each kind (the tornado's wind, the cone of a volcano, the shallow water of a tsunami, the
//! flight of torn blocks), all functions of the spec and of the time since it started, so that
//! every side finds the same disaster from the one message that announces it.

pub mod debris;
pub mod eruption;
pub mod net;
pub mod tornado;
pub mod tsunami;

use bevy::math::{IVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::players::Player;
use crate::world::{splitmix64, BlockTransparency, ChunkMap};

/// The most disasters a world runs at once.
pub const MAX_ACTIVE: usize = 3;

/// The weakest and the strongest power a disaster can be given (EF1 to EF5 for a tornado).
pub const POWER_MIN: u8 = 1;
pub const POWER_MAX: u8 = 5;

/// The power of a disaster started without one.
pub const DEFAULT_POWER: u8 = 3;

/// How far from a disaster its messages reach a player, in blocks: its sound and its column
/// carry far.
pub const MESSAGE_RANGE: f32 = 768.0;

/// The rate the disasters are stepped at: the server's world ticks.
pub const STEP_HZ: f32 = crate::constants::WORLD_TICKS_PER_SECOND as f32;
pub const STEP: f32 = 1.0 / STEP_HZ;

/// The rate of the ticks their time is counted in: the server's real-time ticks, which a
/// client estimates (`PlayerFrameInput::remote_tick`) so that its prediction of a push and the
/// server's run of the same input read the fields at the same instant.
pub const TICK_HZ: f64 = crate::constants::REALTIME_TICKS_PER_SECOND as f64;

/// What a disaster is. Append only: the value travels in messages and saved records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DisasterKind {
    Tornado,
    Eruption,
    Tsunami,
}

impl DisasterKind {
    pub const ALL: [DisasterKind; 3] = [
        DisasterKind::Tornado,
        DisasterKind::Eruption,
        DisasterKind::Tsunami,
    ];

    /// The name the command and the lang keys use.
    pub fn name(self) -> &'static str {
        match self {
            DisasterKind::Tornado => "tornado",
            DisasterKind::Eruption => "eruption",
            DisasterKind::Tsunami => "tsunami",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// The number of a disaster in its world, never reused while the server runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DisasterId(pub u32);

/// The stages every disaster goes through, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Phase {
    /// The signs: the sky darkens, the ground rumbles, the sea draws back.
    Omen,
    /// The funnel comes down, the vent opens and the cone grows, the wave comes.
    Rise,
    /// The height of it.
    Peak,
    /// It dies down.
    Wane,
    /// The leftovers settle (lava cools, water drains) and the volumes fade.
    Scar,
}

impl Phase {
    pub const ALL: [Phase; 5] = [
        Phase::Omen,
        Phase::Rise,
        Phase::Peak,
        Phase::Wane,
        Phase::Scar,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Phase::Omen => "omen",
            Phase::Rise => "rise",
            Phase::Peak => "peak",
            Phase::Wane => "wane",
            Phase::Scar => "scar",
        }
    }
}

/// Everything both sides need to compute the same disaster: its timeline, its path, its fields.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DisasterSpec {
    pub id: DisasterId,
    pub kind: DisasterKind,
    pub seed: u64,
    /// Where it strikes, on the ground: the tornado's touchdown, the vent, the point of the
    /// coast the wave aims at.
    pub origin: IVec3,
    /// The way it goes, a unit vector on the ground (x, z): the tornado's travel, the wave's.
    pub heading: Vec2,
    /// From `POWER_MIN` to `POWER_MAX`.
    pub power: u8,
    /// The server's real-time tick (`TICK_HZ`) it started at: before the server's first one
    /// for a disaster started some seconds in (`/disaster <kind> <power> <distance> <seconds>`).
    pub start_tick: i64,
}

impl DisasterSpec {
    /// The seconds since it started at the real-time tick `tick`, with a fraction of a tick for
    /// the frames between two ticks.
    pub fn seconds_at(&self, tick: f64) -> f32 {
        ((tick - self.start_tick as f64) / TICK_HZ) as f32
    }

    /// The real-time tick `seconds` after it started.
    pub fn tick_at(&self, seconds: f32) -> u64 {
        (self.start_tick as f64 + f64::from(seconds.max(0.0)) * TICK_HZ)
            .round()
            .max(0.0) as u64
    }

    /// The power as a number from 0 (the weakest) to 1 (the strongest).
    pub fn power_unit(&self) -> f32 {
        f32::from(self.power.clamp(POWER_MIN, POWER_MAX) - POWER_MIN)
            / f32::from(POWER_MAX - POWER_MIN)
    }

    /// The length of each phase, in seconds, in the order of `Phase::ALL`.
    pub fn durations(&self) -> [f32; 5] {
        let p = self.power_unit();
        match self.kind {
            DisasterKind::Tornado => [25.0, 12.0, 60.0 + 90.0 * p, 15.0, 15.0],
            DisasterKind::Eruption => [30.0, 60.0 + 90.0 * p, 60.0 + 60.0 * p, 30.0, 90.0],
            DisasterKind::Tsunami => [30.0, 30.0, 45.0 + 30.0 * p, 45.0, 30.0],
        }
    }

    /// When the phase `phase` starts, in seconds.
    pub fn phase_start(&self, phase: Phase) -> f32 {
        let durations = self.durations();
        durations[..phase as usize].iter().sum()
    }

    /// How long it lasts in all, in seconds.
    pub fn total(&self) -> f32 {
        self.durations().iter().sum()
    }

    /// The phase at `seconds` since it started and how far into it (0 to 1); `None` once over.
    pub fn phase_at(&self, seconds: f32) -> Option<(Phase, f32)> {
        if seconds < 0.0 {
            return Some((Phase::Omen, 0.0));
        }
        let mut start = 0.0;
        for (phase, length) in Phase::ALL.into_iter().zip(self.durations()) {
            if seconds < start + length {
                return Some((phase, (seconds - start) / length));
            }
            start += length;
        }
        None
    }

    /// A number in [0, 1) drawn from the seed for the purpose `salt`.
    pub fn unit(&self, salt: u64) -> f32 {
        (splitmix64(self.seed ^ splitmix64(salt)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// How far a disaster's damage reaches around its origin or path, in blocks: the radius of the
/// tornado's damage disk, the cone's base and ash, the tsunami's domain.
pub fn damage_radius(spec: &DisasterSpec) -> f32 {
    match spec.kind {
        DisasterKind::Tornado => tornado::damage_radius(spec),
        DisasterKind::Eruption => eruption::Cone::of(spec).ash_radius(),
        DisasterKind::Tsunami => tsunami::DOMAIN_BLOCKS as f32 * 0.5,
    }
}

/// The ring around a disaster's damage area where its torn blocks may still land, in blocks:
/// nothing beyond it ever changes.
pub const LANDING_RING: f32 = 48.0;

/// The disasters running in a world, on `ChunkMap` so that the shared movement step reads
/// their fields (`wind_at`) for the players, on the server and in the clients' prediction.
#[derive(Debug, Clone, Default)]
pub struct ActiveDisasters {
    pub list: Vec<ActiveDisaster>,
}

/// A running disaster, with what is derived once from its spec.
#[derive(Debug, Clone)]
pub struct ActiveDisaster {
    pub spec: DisasterSpec,
    /// The tornado's path, computed once from the spec.
    pub path: Option<tornado::TornadoPath>,
    /// The tsunami's current, as last stepped (the server's truth, or a client's own run).
    pub water: Option<std::sync::Arc<tsunami::CurrentField>>,
}

impl ActiveDisaster {
    pub fn new(spec: DisasterSpec) -> Self {
        let path = (spec.kind == DisasterKind::Tornado).then(|| tornado::TornadoPath::of(&spec));
        Self {
            spec,
            path,
            water: None,
        }
    }

    /// Where it is on the ground at `seconds`, in the (x, z) plane: the tornado's centre, else
    /// its origin.
    pub fn centre(&self, seconds: f32) -> Vec2 {
        match &self.path {
            Some(path) => path.centre(seconds),
            None => self.spec.origin.as_vec3().truncate_y(),
        }
    }

    /// Whether `pos` lies where the disaster may change a block: within its damage area and
    /// the landing ring around it.
    pub fn in_footprint(&self, pos: Vec3) -> bool {
        let reach = damage_radius(&self.spec) + LANDING_RING;
        let point = pos.truncate_y();
        match &self.path {
            Some(path) => path.distance_to(point) <= reach,
            None => point.distance(self.spec.origin.as_vec3().truncate_y()) <= reach,
        }
    }
}

impl ActiveDisasters {
    pub fn get(&self, id: DisasterId) -> Option<&ActiveDisaster> {
        self.list.iter().find(|disaster| disaster.spec.id == id)
    }

    pub fn get_mut(&mut self, id: DisasterId) -> Option<&mut ActiveDisaster> {
        self.list.iter_mut().find(|disaster| disaster.spec.id == id)
    }

    pub fn insert(&mut self, spec: DisasterSpec) {
        self.list.retain(|disaster| disaster.spec.id != spec.id);
        self.list.push(ActiveDisaster::new(spec));
    }

    pub fn remove(&mut self, id: DisasterId) {
        self.list.retain(|disaster| disaster.spec.id != id);
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The velocity of the air or water that pushes a body at `pos`, at the real-time tick `tick`
    /// (with its fraction), in blocks per second: the sum of every disaster's field there.
    pub fn wind_at(&self, pos: Vec3, tick: f64) -> Vec3 {
        let mut wind = Vec3::ZERO;
        for disaster in &self.list {
            let seconds = disaster.spec.seconds_at(tick);
            if let Some(path) = &disaster.path {
                wind += tornado::wind(&disaster.spec, path, pos, seconds);
            }
            if let Some(water) = &disaster.water {
                wind += water.current_at(pos);
            }
        }
        wind
    }
}

impl ActiveDisasters {
    /// Whether the voxel water of the column (x, z) is to be held as it is, its flow stopped:
    /// within a tsunami's domain, whose sea the tsunami drains and refills itself.
    pub fn holds_water(&self, x: i32, z: i32) -> bool {
        self.list.iter().any(|disaster| {
            disaster.spec.kind == DisasterKind::Tsunami
                && tsunami::Domain::of(&disaster.spec).cell_of(x, z).is_some()
        })
    }

    /// Whether the voxel lava of the column (x, z) is to be held as it is, its flow stopped:
    /// within an eruption's footprint, whose lava runs as its rivers and cools when it settles.
    /// Lava that flowed on its own would run down the cone and outlive the cooling.
    pub fn holds_lava(&self, x: i32, z: i32) -> bool {
        let at = Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5);
        self.list.iter().any(|disaster| {
            disaster.spec.kind == DisasterKind::Eruption && disaster.in_footprint(at)
        })
    }

    /// The surface of a tsunami's water over `pos` if `pos` is in it (`CurrentField::water_at`):
    /// a body there swims, an eye there is under water.
    pub fn water_at(&self, pos: Vec3) -> Option<f32> {
        self.list
            .iter()
            .filter_map(|disaster| disaster.water.as_ref())
            .find_map(|water| water.water_at(pos))
    }
}

/// The ground of the column (x, z) near `around`: the highest solid block within 48 blocks
/// above and below it.
pub fn ground_height(world: &ChunkMap, x: i32, z: i32, around: i32) -> Option<i32> {
    ((around - 48)..=(around + 48)).rev().find(|&y| {
        world
            .get_block(IVec3::new(x, y, z))
            .is_some_and(|block| block.id.get_visibility() == BlockTransparency::Solid)
    })
}

/// How much of a disaster's push reaches a player at `pos` (the centre of its body), from the
/// blocks over its head: all of it under the open sky, a quarter under a roof within 3 blocks,
/// half under one higher up, nothing deep under the ground or inside a thick building.
pub fn exposure(world: &ChunkMap, pos: Vec3) -> f32 {
    let head = pos.floor().as_ivec3() + IVec3::Y;
    let mut first = None;
    let mut solid = 0;
    for up in 1..=8 {
        let over = world
            .get_block(head + IVec3::Y * up)
            .is_some_and(|block| block.id.get_visibility() == BlockTransparency::Solid);
        if over {
            solid += 1;
            first.get_or_insert(up);
        }
    }
    match first {
        None => 1.0,
        Some(_) if solid >= 3 => 0.0,
        Some(up) if up <= 3 => 0.25,
        Some(_) => 0.5,
    }
}

/// How fast a player takes the speed of a disaster's air, per second, horizontally and up.
const PLAYER_GRIP: f32 = 0.9;
const PLAYER_LIFT_GRIP: f32 = 0.6;

/// Pushes `player` by the disasters' fields for `delta` seconds of its input, read at the
/// server's real-time tick `tick` the client was at (`PlayerFrameInput::remote_tick`), so that
/// the client's prediction and the server's run of the input agree closely. Nothing pushes a
/// flying or dead player, nor without a tick.
pub fn push_player(player: &mut Player, world: &ChunkMap, tick: Option<f64>, delta: f32) {
    let Some(tick) = tick else { return };
    if world.disasters.is_empty() || player.is_flying || player.is_dead() {
        return;
    }
    let wind = world.disasters.wind_at(player.position, tick);
    if wind.length_squared() < 1.0 {
        return;
    }
    let exposure = exposure(world, player.position);
    if exposure <= 0.0 {
        return;
    }
    let grip = (PLAYER_GRIP * exposure * delta).min(1.0);
    let lift = (PLAYER_LIFT_GRIP * exposure * delta).min(1.0);
    let velocity = &mut player.velocity;
    velocity.x += (wind.x - velocity.x) * grip;
    velocity.z += (wind.z - velocity.z) * grip;
    if wind.y > velocity.y {
        velocity.y += (wind.y - velocity.y) * lift;
    }
}

/// How hard the wind (or the water) must blow, in blocks per second, to tear off a block of
/// blast resistance `blast_resistance`: leaves and plants go first, then wood and soil, stone
/// only under the strongest, obsidian and bedrock never.
pub fn tearing_speed(blast_resistance: f32) -> f32 {
    14.0 + 18.0 * blast_resistance.max(0.0).sqrt()
}

/// The (x, z) of a point.
pub trait TruncateY {
    fn truncate_y(self) -> Vec2;
}

impl TruncateY for Vec3 {
    fn truncate_y(self) -> Vec2 {
        Vec2::new(self.x, self.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn spec(kind: DisasterKind, power: u8) -> DisasterSpec {
        DisasterSpec {
            id: DisasterId(1),
            kind,
            seed: 42,
            origin: IVec3::new(100, 64, -50),
            heading: Vec2::X,
            power,
            start_tick: 1000,
        }
    }

    #[test]
    fn the_phases_follow_each_other_and_end() {
        for kind in DisasterKind::ALL {
            let spec = spec(kind, 3);
            let mut last = Phase::Omen;
            let mut seconds = 0.0;
            while let Some((phase, progress)) = spec.phase_at(seconds) {
                assert!(
                    phase >= last,
                    "{kind:?} went back from {last:?} to {phase:?}"
                );
                assert!((0.0..1.0).contains(&progress));
                last = phase;
                seconds += 0.5;
            }
            assert_eq!(last, Phase::Scar, "{kind:?} ended before its scar");
            assert!(spec.phase_at(spec.total() + 0.1).is_none());
        }
    }

    #[test]
    fn a_stronger_disaster_lasts_at_least_as_long() {
        for kind in DisasterKind::ALL {
            for power in POWER_MIN..POWER_MAX {
                assert!(spec(kind, power + 1).total() >= spec(kind, power).total());
            }
        }
    }

    #[test]
    fn the_names_read_back() {
        for kind in DisasterKind::ALL {
            assert_eq!(DisasterKind::from_name(kind.name()), Some(kind));
        }
    }

    #[test]
    fn leaves_tear_before_wood_and_wood_before_stone() {
        // blast resistances of the kinds of blocks, as the content gives them
        let leaves = tearing_speed(0.2);
        let planks = tearing_speed(3.0);
        let stone = tearing_speed(6.0);
        assert!(leaves < planks && planks < stone);
    }
}
