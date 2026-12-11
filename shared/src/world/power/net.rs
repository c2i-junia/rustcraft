//! The networks of electricity (`docs/rfcs/electricity.md`, "Networks"): the electrical blocks
//! that touch, through any of their six faces, form a network. A node is a loaded electrical
//! block, but an open breaker. The sim keeps which network each node is in, and rebuilds only
//! the networks a change reaches: a node placed, broken or changed in kind (`notify`), a chunk
//! loaded (`load_chunk`) or gone (`check_unloaded`). A flood visits at most `MAX_REBUILD_NODES`
//! nodes a tick; the nodes it has not reached yet are in no network, and nothing flows to them.
//!
//! Everything runs in a fixed order (sorted seeds, networks by id, lists by position), so that the
//! same world gives the same networks, in the same order.
//!
//! Each network keeps what it moved in its last `READING_TICKS` steps, and each device what it
//! gave or took, for the multimeter (`reading`); a network flooded again starts afresh.
//!
//! The sim also keeps the lightning rods of its networks: a strike drawn near one that sees the
//! sky lands on it (`nearest_rod`), and its energy goes straight into the batteries of its
//! network (`strike`), outside the balance; the rod glows hot for `HOT_ROD_TICKS`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use bevy::math::IVec3;

use super::aboard::Aboard;
use super::balance::share;
use super::devices::{self, battery_fullness, DeviceState, PowerContext, PowerEffects};
use super::msg::{DeviceReading, NetReading, PowerReading, READING_TICKS};
use super::{conducts, state, PowerCell, PowerKind, PowerLine, PowerStatus, Role};
use crate::world::signal::{self, SIDES};
use crate::world::ticks::sees_sky;
use crate::world::{to_global_pos, under_a_veil, BlockData, BlockId, ChunkMap, SkyWell};

/// The id of a network, unique for the life of the sim.
pub type NetId = u32;

/// The most nodes the floods of one tick start visiting: the seeds left wait for the next tick.
pub const MAX_REBUILD_NODES: usize = 65_536;
/// The most nodes of a network: one larger is too big, and nothing flows in it.
pub const MAX_NET_NODES: usize = 32_768;
/// The ticks a lightning rod glows hot after a strike: 5 s.
pub const HOT_ROD_TICKS: u16 = 100;

/// A network: its nodes, and its devices by role, each list sorted by position (but those of a
/// network too big, in which nothing flows), and the chunks it spans.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Net {
    pub nodes: Vec<IVec3>,
    pub producers: Vec<IVec3>,
    pub storages: Vec<IVec3>,
    pub consumers: Vec<IVec3>,
    pub chunks: BTreeSet<[i32; 3]>,
    /// Over `MAX_NET_NODES`: it keeps the nodes its floods reached, and moves nothing.
    pub too_big: bool,
    /// Whether its cables are live, and since when: none until its first step.
    pub(super) live: Option<Live>,
    /// What it moved in each of its last `READING_TICKS` steps, the latest last.
    pub(super) history: VecDeque<NetTick>,
}

/// What a network moved in a step, in mJ: what its producers made (the free energy nobody used
/// included), what its consumers asked for and got, what its batteries took and gave, and the
/// free energy lost.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct NetTick {
    pub(super) made: u64,
    pub(super) asked: u64,
    pub(super) delivered: u64,
    pub(super) charged: u64,
    pub(super) discharged: u64,
    pub(super) lost: u64,
}

/// Adds `value` at the end of `window`, which keeps the last `READING_TICKS` of them.
pub(super) fn push_window<T>(window: &mut VecDeque<T>, value: T) {
    if window.len() >= READING_TICKS {
        window.pop_front();
    }
    window.push_back(value);
}

/// The average of `values` read by `of`, 0 for none, over u128 so that no sum overflows.
fn average<T>(values: &VecDeque<T>, of: impl Fn(&T) -> u64) -> u64 {
    let sum: u128 = values.iter().map(|value| u128::from(of(value))).sum();
    (sum / values.len().max(1) as u128) as u64
}

/// Whether the cables of a network are live (`devices::LIVE_OFF_TICKS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Live {
    pub(super) on: bool,
    /// The last tick the network moved energy.
    pub(super) last_flow: u64,
    /// The tick its cables last went live or out: none while they have not since it was
    /// flooded.
    pub(super) since: Option<u64>,
}

impl Net {
    /// Adds the node at `pos`, of `kind`, at the end of its lists.
    fn push(&mut self, pos: IVec3, kind: PowerKind) {
        self.nodes.push(pos);
        match kind.role() {
            Role::Conductor => {}
            Role::Producer => self.producers.push(pos),
            Role::Storage => self.storages.push(pos),
            Role::Consumer => self.consumers.push(pos),
        }
        self.chunks
            .insert(crate::world::global_block_to_chunk_pos(&pos).to_array());
    }

    /// Moves the nodes of `other` to the end of its lists.
    fn absorb(&mut self, other: Net) {
        self.nodes.extend(other.nodes);
        self.producers.extend(other.producers);
        self.storages.extend(other.storages);
        self.consumers.extend(other.consumers);
        self.chunks.extend(other.chunks);
    }

    fn sort(&mut self) {
        for list in [
            &mut self.nodes,
            &mut self.producers,
            &mut self.storages,
            &mut self.consumers,
        ] {
            list.sort_by_key(|pos| (pos.x, pos.y, pos.z));
        }
    }
}

/// What the device at `pos` holds and the most it holds, in mJ: a battery's charge, a Tesla
/// coil's buffer; nothing for a device that holds no energy.
fn stored(world: &ChunkMap, pos: IVec3) -> (u64, u64) {
    let Some(block) = world.get_block(pos) else {
        return (0, 0);
    };
    if !matches!(
        block.id.power(),
        Some(PowerKind::Battery | PowerKind::Tesla | PowerKind::Plug)
    ) {
        return (0, 0);
    }
    let capacity = block.id.power_props().capacity;
    let energy = world.power_cell(pos).map_or(0, |cell| cell.energy);
    (energy.min(capacity), capacity)
}

/// What `net` moved over its last steps, and holds now.
fn net_reading(world: &ChunkMap, net: &Net) -> NetReading {
    let history = &net.history;
    let delivered: u128 = history.iter().map(|tick| u128::from(tick.delivered)).sum();
    let asked: u128 = history.iter().map(|tick| u128::from(tick.asked)).sum();
    // Nothing asked is all of it given
    let satisfaction = (delivered * 1000)
        .checked_div(asked)
        .map_or(1000, |share| share.min(1000) as u16);
    let (stored, capacity) = net
        .storages
        .iter()
        .map(|&pos| stored(world, pos))
        .fold((0u64, 0u64), |(e, c), (energy, capacity)| {
            (e.saturating_add(energy), c.saturating_add(capacity))
        });
    let devices = net.producers.len() + net.storages.len() + net.consumers.len();
    NetReading {
        made: average(history, |tick| tick.made),
        asked: average(history, |tick| tick.asked),
        delivered: average(history, |tick| tick.delivered),
        charged: average(history, |tick| tick.charged),
        discharged: average(history, |tick| tick.discharged),
        lost: average(history, |tick| tick.lost),
        stored,
        capacity,
        satisfaction,
        producers: net.producers.len() as u32,
        storages: net.storages.len() as u32,
        consumers: net.consumers.len() as u32,
        conductors: net.nodes.len().saturating_sub(devices) as u32,
        too_big: net.too_big,
    }
}

/// What the block at `pos` is as a node: its kind, if it is one.
fn node_kind(world: &ChunkMap, pos: IVec3) -> Option<PowerKind> {
    world
        .get_block(pos)
        .filter(|block| conducts(block))
        .and_then(|block| block.id.power())
}

/// The networks of a world, and their balance each tick (`step`). The server holds one, for
/// the world it runs, and one for the grid of each vehicle (`for_vehicle`, `step_aboard`).
#[derive(Debug, Clone)]
pub struct PowerSim {
    /// Whether it runs a vehicle's grid, where the devices that need the world around them
    /// say `PowerStatus::NotOnVehicles` (`PowerKind::works_aboard`).
    aboard: bool,
    /// The network of each node, and the kind it was flooded as.
    index: HashMap<IVec3, (NetId, PowerKind)>,
    nets: BTreeMap<NetId, Net>,
    /// What each device of a network did in its last steps. Never saved.
    devices: HashMap<IVec3, DeviceState>,
    next_id: NetId,
    /// The positions to flood from: the nodes of the networks dissolved, and the cells around a
    /// change.
    seeds: BTreeSet<[i32; 3]>,
    /// The most nodes the floods of one `rebuild` start visiting.
    budget: usize,
    /// The most nodes of a network.
    cap: usize,
    /// The lightning rods of the networks, for the strikes.
    rods: BTreeSet<[i32; 3]>,
    /// The rods that glow hot, which cool down in `step`.
    hot: BTreeSet<[i32; 3]>,
    /// The batteries a strike filled since the last step: the gauges beside them read them again.
    struck: Vec<IVec3>,
    /// The drills of the chunks loaded, whatever their networks: one that is no more is gone
    /// (`notify`). Those of a chunk no longer loaded are forgotten (`check_unloaded`) until it is
    /// loaded again.
    drills: BTreeSet<[i32; 3]>,
    /// The drills broken since the last step.
    drills_gone: Vec<IVec3>,
    /// The power lines of the world as the networks were last flooded with them, and the
    /// `PowerLines::version` they were at.
    lines_seen: (u64, HashSet<PowerLine>),
    /// The breakers of the chunks loaded, open or closed: the signal opens them
    /// (`set_breakers`).
    breakers: BTreeSet<[i32; 3]>,
}

impl Default for PowerSim {
    fn default() -> Self {
        Self {
            aboard: false,
            index: HashMap::new(),
            nets: BTreeMap::new(),
            devices: HashMap::new(),
            next_id: 0,
            seeds: BTreeSet::new(),
            budget: MAX_REBUILD_NODES,
            cap: MAX_NET_NODES,
            rods: BTreeSet::new(),
            hot: BTreeSet::new(),
            struck: Vec::new(),
            drills: BTreeSet::new(),
            drills_gone: Vec::new(),
            lines_seen: (0, HashSet::new()),
            breakers: BTreeSet::new(),
        }
    }
}

impl PowerSim {
    /// The sim of a vehicle's grid (`docs/rfcs/electricity-aboard.md`), stepped by
    /// `step_aboard`.
    pub fn for_vehicle() -> Self {
        Self {
            aboard: true,
            ..Self::default()
        }
    }

    /// A sim whose rebuilds visit at most `budget` nodes a tick, for the tests.
    #[cfg(test)]
    pub(crate) fn with_budget(budget: usize) -> Self {
        Self {
            budget,
            ..Self::default()
        }
    }

    /// A sim whose networks hold at most `cap` nodes, for the tests.
    #[cfg(test)]
    pub(crate) fn with_cap(cap: usize) -> Self {
        Self {
            cap,
            ..Self::default()
        }
    }

    /// The block at `pos` changed: its networks and those around it are flooded again, if it
    /// became or stopped being a node, or changed kind. A change of its look only (a cable live,
    /// a battery's bars, a generator lit) rebuilds nothing. A drill that is no more where the sim
    /// knew one is reported by the next step (`PowerEffects::drills_gone`), whatever its network
    /// (dissolved, not flooded again yet) and whatever took its place; nothing else is, such as a
    /// block or a liquid filling a gap broken in the pipe of a drill standing.
    pub fn notify(&mut self, world: &ChunkMap, pos: IVec3) {
        let kind = world.get_block(pos).and_then(|block| block.id.power());
        // an open breaker is in no network, and a drill gone in none any more: they are known
        // apart
        if kind == Some(PowerKind::Breaker) {
            self.breakers.insert(pos.to_array());
        }
        if kind == Some(PowerKind::Drill) {
            self.drills.insert(pos.to_array());
        } else if self.drills.remove(&pos.to_array()) {
            self.drills_gone.push(pos);
        }
        let before = self.index.get(&pos).map(|&(_, kind)| kind);
        let now = node_kind(world, pos);
        if now == before {
            return;
        }
        self.disturb(pos);
    }

    /// The chunk at `chunk_pos` was loaded: its nodes join the networks they touch.
    pub fn load_chunk(&mut self, world: &ChunkMap, chunk_pos: IVec3) {
        let Some(chunk) = world.chunk(chunk_pos) else {
            return;
        };
        if !chunk.may_hold(|block| block.is_some_and(|b| b.id.power().is_some())) {
            return;
        }
        let nodes: Vec<(IVec3, PowerKind)> = chunk
            .iter()
            .filter_map(|(local, block)| {
                Some((to_global_pos(&chunk_pos, &local), block.id.power()?))
            })
            .collect();
        for (pos, kind) in nodes {
            if kind == PowerKind::Breaker {
                self.breakers.insert(pos.to_array());
            }
            if kind == PowerKind::Drill {
                self.drills.insert(pos.to_array());
            }
            self.disturb(pos);
        }
    }

    /// Floods again the networks that span a chunk no longer loaded, from what is left of them,
    /// and forgets the drills there. The server calls it once a second: there is no hook for a
    /// chunk unloaded.
    pub fn check_unloaded(&mut self, world: &ChunkMap) {
        self.drills.retain(|&at| {
            let chunk = crate::world::global_block_to_chunk_pos(&IVec3::from_array(at));
            world.is_chunk_loaded(chunk)
        });
        let gone: Vec<NetId> = self
            .nets
            .iter()
            .filter(|(_, net)| {
                net.chunks
                    .iter()
                    .any(|&chunk| !world.is_chunk_loaded(IVec3::from_array(chunk)))
            })
            .map(|(&id, _)| id)
            .collect();
        for id in gone {
            self.dissolve(id);
        }
    }

    /// Floods the networks from the seeds, in order, until `MAX_REBUILD_NODES` nodes were
    /// visited: a flood started completes. Returns the nodes visited. A power line strung or
    /// taken down since the last one first disturbs the networks of its poles.
    pub fn rebuild(&mut self, world: &ChunkMap) -> usize {
        self.see_lines(world);
        let mut visited = 0;
        while visited < self.budget {
            let Some(seed) = self.seeds.pop_first() else {
                break;
            };
            let pos = IVec3::from_array(seed);
            if self.index.contains_key(&pos) {
                continue;
            }
            if let Some(kind) = node_kind(world, pos) {
                visited += self.flood(world, pos, kind);
            }
        }
        visited
    }

    /// Opens each breaker that receives the signal (`SIGNAL_OPEN`), and closes again one that
    /// no longer does, but for what a hand did (`MANUAL_OPEN`): its networks are flooded again
    /// at the next rebuild. A breaker gone, or in a chunk no longer loaded, is forgotten, until
    /// its chunk is loaded again.
    fn set_breakers(&mut self, world: &mut ChunkMap) {
        let breakers: Vec<IVec3> = self
            .breakers
            .iter()
            .map(|&at| IVec3::from_array(at))
            .collect();
        for pos in breakers {
            let Some(block) = world
                .get_block(pos)
                .copied()
                .filter(|block| block.id.power() == Some(PowerKind::Breaker))
            else {
                self.breakers.remove(&pos.to_array());
                continue;
            };
            let level = if signal::power_at(world, pos) > 0 {
                block.level | state::SIGNAL_OPEN
            } else {
                block.level & !state::SIGNAL_OPEN
            };
            if level != block.level {
                world.set_block(pos, BlockData { level, ..block });
                self.notify(world, pos);
            }
        }
    }

    /// Disturbs the poles of the lines strung or taken down since the lines were last seen, in
    /// a fixed order.
    fn see_lines(&mut self, world: &ChunkMap) {
        let lines = world.power_lines();
        if lines.version() == self.lines_seen.0 {
            return;
        }
        let now: HashSet<PowerLine> = lines.iter().copied().collect();
        let mut changed: Vec<PowerLine> = now
            .symmetric_difference(&self.lines_seen.1)
            .copied()
            .collect();
        changed.sort_by_key(|line| (line.a.to_array(), line.b.to_array()));
        for line in changed {
            self.disturb(line.a);
            self.disturb(line.b);
        }
        self.lines_seen = (lines.version(), now);
    }

    /// The network of the node at `pos`, if it is in one.
    pub fn net_of(&self, pos: IVec3) -> Option<NetId> {
        self.index.get(&pos).map(|&(id, _)| id)
    }

    pub fn net(&self, id: NetId) -> Option<&Net> {
        self.nets.get(&id)
    }

    /// The networks, in the order of their ids.
    pub fn nets(&self) -> impl Iterator<Item = (NetId, &Net)> {
        self.nets.iter().map(|(&id, net)| (id, net))
    }

    /// The ship plugs of its networks, by position (`docs/rfcs/electricity-aboard.md`, A11).
    pub fn plugs(&self) -> Vec<IVec3> {
        let mut plugs: Vec<IVec3> = self
            .nets
            .values()
            .flat_map(|net| &net.producers)
            .copied()
            .filter(|pos| {
                self.index
                    .get(pos)
                    .is_some_and(|&(_, kind)| kind == PowerKind::Plug)
            })
            .collect();
        plugs.sort_by_key(|pos| pos.to_array());
        plugs
    }

    /// The seeds left to flood from.
    pub fn pending(&self) -> usize {
        self.seeds.len()
    }

    /// What the device at `pos` is doing, or why it does not run, if it is in a network.
    pub fn status(&self, pos: IVec3) -> Option<PowerStatus> {
        let &(id, kind) = self.index.get(&pos)?;
        // what it would do anywhere else matters less than that it does nothing here
        if self.aboard && !kind.works_aboard() {
            return Some(PowerStatus::NotOnVehicles);
        }
        if !self.aboard && !kind.works_in_world() {
            return Some(PowerStatus::OnlyOnVehicles);
        }
        let net = self.nets.get(&id)?;
        if net.too_big {
            return Some(PowerStatus::NetworkTooBig);
        }
        if net.nodes.len() == 1 {
            return Some(PowerStatus::NotConnected);
        }
        self.devices.get(&pos).map(|device| device.status)
    }

    /// What the multimeter reads at `at`: the electrical block there, what it gave or took and
    /// its network over the last second; none where no electrical block stands. A block in no
    /// network (an open breaker, one not flooded yet) is read without one.
    pub fn reading(&self, world: &ChunkMap, at: IVec3) -> Option<PowerReading> {
        let block = world.get_block(at)?;
        let kind = block.id.power()?;
        let net = self.net_of(at).and_then(|id| self.nets.get(&id));
        let net = net.map(|net| net_reading(world, net));
        let rate = self.devices.get(&at).map_or(0, |device| {
            let sum: i128 = device.rates.iter().map(|&rate| i128::from(rate)).sum();
            (sum / device.rates.len().max(1) as i128) as i64
        });
        let (stored, capacity) = stored(world, at);
        // a cable or a breaker says whether its network moves energy
        let status = self.status(at).unwrap_or(if !conducts(block) {
            PowerStatus::Open
        } else if net
            .as_ref()
            .is_some_and(|net| net.delivered + net.charged > 0)
        {
            PowerStatus::Working
        } else {
            PowerStatus::Idle
        });
        Some(PowerReading {
            at,
            vehicle: None,
            device: DeviceReading {
                kind,
                status,
                rate,
                stored,
                capacity,
            },
            net,
        })
    }

    /// How full the batteries of its networks are, together, in hundredths rounded up (0 only
    /// when they are all empty): none without a battery. What the rider of a vehicle reads of
    /// its charge (`Vehicle::charge`).
    pub fn charge(&self, world: &ChunkMap) -> Option<u8> {
        let (energy, capacity) = self
            .nets
            .values()
            .flat_map(|net| &net.storages)
            .map(|&pos| stored(world, pos))
            .fold((0u128, 0u128), |(e, c), (energy, capacity)| {
                (e + u128::from(energy), c + u128::from(capacity))
            });
        (capacity > 0).then(|| (energy * 100).div_ceil(capacity).min(100) as u8)
    }

    /// One tick of every network, in the order of their ids: the balance, and what each device
    /// does with its share (`devices`). A network too big moves nothing. The breakers follow the
    /// signal first (`set_breakers`); the hot rods cool after.
    pub fn step(&mut self, world: &mut ChunkMap, ctx: &PowerContext) -> PowerEffects {
        self.step_in(world, ctx, None)
    }

    /// `step` for the sim of a vehicle's grid (`for_vehicle`), `grid`, which lies in the world
    /// as `aboard` says: its panels read the world's sky, its generators burn the vehicle's tank
    /// (`PowerEffects::burnt`), and the devices of the world only do nothing.
    pub fn step_aboard(
        &mut self,
        grid: &mut ChunkMap,
        ctx: &PowerContext,
        aboard: &Aboard,
    ) -> PowerEffects {
        self.step_in(grid, ctx, Some(aboard))
    }

    fn step_in(
        &mut self,
        world: &mut ChunkMap,
        ctx: &PowerContext,
        aboard: Option<&Aboard>,
    ) -> PowerEffects {
        self.set_breakers(world);
        let mut effects = PowerEffects {
            gauges: std::mem::take(&mut self.struck),
            drills_gone: std::mem::take(&mut self.drills_gone),
            ..PowerEffects::default()
        };
        for net in self.nets.values_mut() {
            if net.too_big {
                devices::settle_too_big(world, net, ctx.tick);
            } else {
                devices::step_net(world, ctx, net, &mut self.devices, &mut effects, aboard);
            }
        }
        self.cool_rods(world);
        effects
    }

    /// The lightning rod a strike drawn at `at` lands on: the nearest within `reach` blocks that
    /// sees the sky, is under no veil of `wells` (no weather comes through one) and receives no
    /// signal, the first by position of two as near; none without one.
    pub fn nearest_rod(
        &self,
        world: &ChunkMap,
        at: IVec3,
        reach: f32,
        wells: &[SkyWell],
    ) -> Option<IVec3> {
        let mut near: Vec<(f32, IVec3)> = self
            .rods
            .iter()
            .map(|&rod| IVec3::from_array(rod))
            .map(|rod| (rod.as_vec3().distance(at.as_vec3()), rod))
            .filter(|&(distance, _)| distance <= reach)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().map(|(_, rod)| rod).find(|&rod| {
            world
                .get_block(rod)
                .is_some_and(|block| block.id.power() == Some(PowerKind::Rod))
                && sees_sky(world, rod)
                && !under_a_veil(wells, rod)
                && signal::power_at(world, rod) == 0
        })
    }

    /// A strike lands on the rod at `rod`: it glows hot for `HOT_ROD_TICKS`, and its energy (its
    /// `PowerProps::capacity`) goes at once into the batteries of its network, in proportion to
    /// their room, past their rate but not past their capacity; the rest is lost. Returns the
    /// energy stored, in mJ: none where no rod stands, nor in a network too big.
    pub fn strike(&mut self, world: &mut ChunkMap, rod: IVec3) -> u64 {
        let Some(block) = world
            .get_block(rod)
            .copied()
            .filter(|block| block.id.power() == Some(PowerKind::Rod))
        else {
            return 0;
        };
        let energy = block.id.power_props().capacity;
        if block.id != BlockId::HotLightningRod {
            world.set_block(
                rod,
                BlockData {
                    id: BlockId::HotLightningRod,
                    ..block
                },
            );
        }
        match world.power_cell_mut(rod) {
            Some(cell) => cell.timer = HOT_ROD_TICKS,
            None => world.insert_power_cell(
                rod,
                PowerCell {
                    timer: HOT_ROD_TICKS,
                    ..PowerCell::default()
                },
            ),
        }
        self.hot.insert(rod.to_array());
        let Some(batteries) = self
            .net_of(rod)
            .and_then(|id| self.nets.get(&id))
            .filter(|net| !net.too_big)
            .map(|net| net.storages.clone())
        else {
            return 0;
        };
        // what each holds, and its room
        let held: Vec<(u64, u64)> = batteries
            .iter()
            .map(|&pos| {
                let capacity = world
                    .get_block(pos)
                    .filter(|block| block.id.power() == Some(PowerKind::Battery))
                    .map_or(0, |block| block.id.power_props().capacity);
                let energy = world.power_cell(pos).map_or(0, |cell| cell.energy);
                (energy.min(capacity), capacity - energy.min(capacity))
            })
            .collect();
        let rooms: Vec<u64> = held.iter().map(|&(_, room)| room).collect();
        let stored = energy.min(rooms.iter().fold(0, |sum, &room| sum.saturating_add(room)));
        for ((&pos, &(energy, _)), add) in batteries.iter().zip(&held).zip(share(stored, &rooms)) {
            if add == 0 {
                continue;
            }
            let fullness = battery_fullness(world, pos);
            match world.power_cell_mut(pos) {
                Some(cell) => cell.energy = energy + add,
                None => world.insert_power_cell(
                    pos,
                    PowerCell {
                        energy: energy + add,
                        ..PowerCell::default()
                    },
                ),
            }
            if battery_fullness(world, pos) != fullness {
                self.struck.push(pos);
            }
        }
        stored
    }

    /// Each hot rod cools a tick, and is a rod again once its `PowerCell::timer` is out.
    fn cool_rods(&mut self, world: &mut ChunkMap) {
        if self.hot.is_empty() {
            return;
        }
        let hot: Vec<[i32; 3]> = self.hot.iter().copied().collect();
        for key in hot {
            let pos = IVec3::from_array(key);
            let Some(block) = world
                .get_block(pos)
                .copied()
                .filter(|block| block.id == BlockId::HotLightningRod)
            else {
                self.hot.remove(&key);
                continue;
            };
            let timer = world
                .power_cell(pos)
                .map_or(0, |cell| cell.timer)
                .saturating_sub(1);
            if let Some(cell) = world.power_cell_mut(pos) {
                cell.timer = timer;
            }
            if timer == 0 {
                world.set_block(
                    pos,
                    BlockData {
                        id: BlockId::LightningRod,
                        ..block
                    },
                );
                self.hot.remove(&key);
            }
        }
    }

    /// Notes the node at `pos`, of `kind`, among the rods if it is one, and among the hot ones if
    /// it glows (a world saved with one).
    fn note_rod(&mut self, world: &ChunkMap, pos: IVec3, kind: PowerKind) {
        if kind != PowerKind::Rod {
            return;
        }
        self.rods.insert(pos.to_array());
        if world
            .get_block(pos)
            .is_some_and(|block| block.id == BlockId::HotLightningRod)
        {
            self.hot.insert(pos.to_array());
        }
    }

    /// Dissolves the networks of `pos` and its six neighbours, and floods from them again.
    fn disturb(&mut self, pos: IVec3) {
        for at in std::iter::once(pos).chain(SIDES.into_iter().map(|step| pos + step)) {
            if let Some(&(id, _)) = self.index.get(&at) {
                self.dissolve(id);
            }
            self.seeds.insert(at.to_array());
        }
    }

    /// Dissolves the network `id`: its nodes are in none until flooded again from them.
    fn dissolve(&mut self, id: NetId) {
        let Some(net) = self.nets.remove(&id) else {
            return;
        };
        for pos in net.nodes {
            self.index.remove(&pos);
            self.devices.remove(&pos);
            self.rods.remove(&pos.to_array());
            self.seeds.insert(pos.to_array());
        }
    }

    /// Floods a new network from the node at `start`, of `kind`, through the six faces and the
    /// power lines from its poles to poles loaded, up to the cap: returns the nodes it visited. A network it meets is part of it, and joins it; one
    /// too big makes it too big, and the two are one network too big, which nothing undoes but a
    /// change that dissolves it.
    fn flood(&mut self, world: &ChunkMap, start: IVec3, kind: PowerKind) -> usize {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let mut net = Net::default();
        let mut too_big_met = BTreeSet::new();
        let mut queue = VecDeque::from([start]);
        self.index.insert(start, (id, kind));
        self.note_rod(world, start, kind);
        net.push(start, kind);
        while let Some(pos) = queue.pop_front() {
            // a pole's lines lead to the poles at their other ends, those loaded only
            let pole = self.index.get(&pos).map(|&(_, kind)| kind) == Some(PowerKind::Pole);
            let lines = pole
                .then(|| world.power_lines().of_pole(pos))
                .into_iter()
                .flatten()
                .filter(|&end| node_kind(world, end) == Some(PowerKind::Pole));
            for next in SIDES.into_iter().map(|step| pos + step).chain(lines) {
                match self.index.get(&next) {
                    Some(&(other, _)) if other == id => continue,
                    Some(&(other, _)) => {
                        if self.nets.get(&other).is_some_and(|net| net.too_big) {
                            too_big_met.insert(other);
                            continue;
                        }
                        // a network this one touches is the same one
                        self.dissolve(other);
                    }
                    None => {}
                }
                let Some(kind) = node_kind(world, next) else {
                    continue;
                };
                if net.nodes.len() >= self.cap {
                    net.too_big = true;
                    // the rest is flooded as a network of its own, which meets this one
                    self.seeds.insert(next.to_array());
                    continue;
                }
                self.index.insert(next, (id, kind));
                self.note_rod(world, next, kind);
                net.push(next, kind);
                queue.push_back(next);
            }
        }
        let visited = net.nodes.len();
        let Some(&into) = too_big_met.first() else {
            net.sort();
            self.nets.insert(id, net);
            return visited;
        };
        // one network too big, all of whose nodes are dissolved together
        let mut merged = self.nets.remove(&into).unwrap_or_default();
        for other in too_big_met.into_iter().skip(1) {
            if let Some(other) = self.nets.remove(&other) {
                merged.absorb(other);
            }
        }
        merged.absorb(net);
        merged.too_big = true;
        merged.live = None;
        for pos in &merged.nodes {
            if let Some(entry) = self.index.get_mut(pos) {
                entry.0 = into;
            }
        }
        self.nets.insert(into, merged);
        visited
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::power::state;
    use crate::world::{
        BlockData, BlockDirection, BlockId, Furnace, ItemId, ItemStack, WeatherKind,
    };

    /// An empty world whose chunks span the blocks -16..48 along x and -16..16 along y and z.
    fn world() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(47, 15, 15))
    }

    fn put(world: &mut ChunkMap, pos: IVec3, id: BlockId) {
        world.set_block(pos, BlockData::new(id, BlockDirection::Front));
    }

    /// A sim of `world` with every chunk loaded and every network flooded.
    fn flooded(world: &ChunkMap, mut sim: PowerSim) -> PowerSim {
        let mut chunks: Vec<IVec3> = world.chunk_positions().collect();
        chunks.sort_by_key(|c| (c.x, c.y, c.z));
        for chunk in chunks {
            sim.load_chunk(world, chunk);
        }
        while sim.pending() > 0 {
            sim.rebuild(world);
        }
        sim
    }

    /// Cables along x from `from`, `len` of them.
    fn line(world: &mut ChunkMap, from: IVec3, len: i32) {
        for x in 0..len {
            put(world, from + IVec3::X * x, BlockId::PowerCable);
        }
    }

    #[test]
    fn touching_power_blocks_form_one_network_and_apart_two() {
        let mut world = world();
        put(&mut world, IVec3::ZERO, BlockId::CombustionGenerator);
        line(&mut world, IVec3::X, 5);
        put(&mut world, IVec3::new(6, 0, 0), BlockId::Battery);
        // up through a face, across a chunk's border
        put(&mut world, IVec3::new(6, -1, 0), BlockId::InductionFurnace);
        // apart: a block of air between
        line(&mut world, IVec3::new(8, 0, 0), 3);
        let sim = flooded(&world, PowerSim::default());

        let net = sim.net_of(IVec3::ZERO).unwrap();
        for pos in [IVec3::X, IVec3::new(6, 0, 0), IVec3::new(6, -1, 0)] {
            assert_eq!(sim.net_of(pos), Some(net), "{pos}");
        }
        let apart = sim.net_of(IVec3::new(8, 0, 0)).unwrap();
        assert_ne!(apart, net);
        assert_eq!(sim.net_of(IVec3::new(7, 0, 0)), None, "air");
        let joined = sim.net(net).unwrap();
        assert_eq!(joined.producers, vec![IVec3::ZERO]);
        assert_eq!(joined.storages, vec![IVec3::new(6, 0, 0)]);
        assert_eq!(joined.consumers, vec![IVec3::new(6, -1, 0)]);
        assert!(joined.chunks.len() > 1, "{:?}", joined.chunks);

        // a cable in the gap joins them
        let mut sim = sim;
        put(&mut world, IVec3::new(7, 0, 0), BlockId::PowerCable);
        sim.notify(&world, IVec3::new(7, 0, 0));
        sim.rebuild(&world);
        assert_eq!(sim.net_of(IVec3::ZERO), sim.net_of(IVec3::new(10, 0, 0)));
        assert!(sim.net_of(IVec3::ZERO).is_some());
        // and broken, they part again
        world.remove_block(IVec3::new(3, 0, 0));
        sim.notify(&world, IVec3::new(3, 0, 0));
        sim.rebuild(&world);
        assert_eq!(sim.net_of(IVec3::new(3, 0, 0)), None);
        assert_ne!(sim.net_of(IVec3::ZERO), sim.net_of(IVec3::new(6, 0, 0)));
        assert_eq!(
            sim.net_of(IVec3::new(6, 0, 0)),
            sim.net_of(IVec3::new(10, 0, 0))
        );
    }

    #[test]
    fn an_open_breaker_splits_a_network() {
        let mut world = world();
        line(&mut world, IVec3::ZERO, 3);
        let breaker = IVec3::new(3, 0, 0);
        let open = BlockData {
            level: state::MANUAL_OPEN,
            ..BlockData::new(BlockId::Breaker, BlockDirection::Front)
        };
        world.set_block(breaker, open);
        line(&mut world, IVec3::new(4, 0, 0), 3);
        let mut sim = flooded(&world, PowerSim::default());
        let (left, right) = (sim.net_of(IVec3::ZERO), sim.net_of(IVec3::new(6, 0, 0)));
        assert!(left.is_some() && right.is_some());
        assert_ne!(left, right);
        assert_eq!(sim.net_of(breaker), None, "an open breaker is no node");

        // closed, it joins them
        put(&mut world, breaker, BlockId::Breaker);
        sim.notify(&world, breaker);
        sim.rebuild(&world);
        assert!(sim.net_of(breaker).is_some());
        assert_eq!(sim.net_of(IVec3::ZERO), sim.net_of(IVec3::new(6, 0, 0)));
        // opened by the signal, it parts them again
        world.set_block(
            breaker,
            BlockData {
                level: state::SIGNAL_OPEN,
                ..open
            },
        );
        sim.notify(&world, breaker);
        sim.rebuild(&world);
        assert_ne!(sim.net_of(IVec3::ZERO), sim.net_of(IVec3::new(6, 0, 0)));
    }

    #[test]
    fn a_flood_stops_at_its_budget_and_resumes_the_next_tick() {
        const SEGMENT: i32 = 4;
        let budget = 3 * SEGMENT as usize;
        let mut world = world();
        // segments of cables with a gap between each, more cables than the budget
        let segments = 8;
        for s in 0..segments {
            line(&mut world, IVec3::new(s * (SEGMENT + 1), 0, 0), SEGMENT);
        }
        let mut sim = PowerSim::with_budget(budget);
        let mut chunks: Vec<IVec3> = world.chunk_positions().collect();
        chunks.sort_by_key(|c| (c.x, c.y, c.z));
        for chunk in chunks {
            sim.load_chunk(&world, chunk);
        }

        let visited = sim.rebuild(&world);
        // the budget is checked before each flood, and a flood started completes
        assert!(
            visited >= budget && visited < budget + SEGMENT as usize,
            "{visited}"
        );
        assert!(sim.pending() > 0);
        let last = IVec3::new((segments - 1) * (SEGMENT + 1), 0, 0);
        assert_eq!(sim.net_of(last), None, "not reached yet");
        let mut ticks = 1;
        while sim.pending() > 0 {
            assert!(sim.rebuild(&world) < budget + SEGMENT as usize);
            ticks += 1;
            assert!(ticks < 100, "it ends");
        }
        assert!(ticks > 1);
        for s in 0..segments {
            let first = IVec3::new(s * (SEGMENT + 1), 0, 0);
            let net = sim.net_of(first).expect("every segment has its network");
            assert_eq!(sim.net(net).unwrap().nodes.len(), SEGMENT as usize);
        }
    }

    #[test]
    fn a_network_over_the_node_cap_moves_nothing_and_says_so() {
        let cap = 20;
        let mut world = world();
        put(&mut world, IVec3::ZERO, BlockId::CombustionGenerator);
        line(&mut world, IVec3::X, cap as i32 * 2);
        let end = IVec3::new(cap as i32 * 2 + 1, 0, 0);
        put(&mut world, end, BlockId::Battery);
        let mut sim = flooded(&world, PowerSim::with_cap(cap));

        // every node is in the one network too big
        let net = sim.net_of(IVec3::ZERO).unwrap();
        assert!(sim.net(net).unwrap().too_big);
        assert_eq!(sim.net_of(end), Some(net));
        assert_eq!(sim.status(IVec3::ZERO), Some(PowerStatus::NetworkTooBig));
        assert_eq!(sim.status(end), Some(PowerStatus::NetworkTooBig));
        // in which nothing moves
        let coal = ItemStack {
            item_id: ItemId::Coal,
            item_type: ItemId::Coal.get_default_type(),
            nb: 1,
        };
        world.insert_furnace(
            IVec3::ZERO,
            Furnace {
                fuel: Some(coal),
                ..Default::default()
            },
        );
        for tick in 0..20 {
            let ctx = PowerContext {
                tick,
                day: tick,
                shields: Vec::new(),
                daylight: 15,
                weather: WeatherKind::Clear,
                drilling: true,
                sockets: Default::default(),
            };
            sim.step(&mut world, &ctx);
        }
        assert_eq!(world.furnace(IVec3::ZERO).unwrap().fuel, Some(coal));
        assert_eq!(world.power_cell(end).map_or(0, |cell| cell.energy), 0);

        // cut under the cap, each part is a network again
        let cut = IVec3::new(cap as i32 - 2, 0, 0);
        world.remove_block(cut);
        sim.notify(&world, cut);
        while sim.pending() > 0 {
            sim.rebuild(&world);
        }
        let near = sim.net_of(IVec3::ZERO).unwrap();
        assert!(!sim.net(near).unwrap().too_big);
        // the far part is still over the cap
        assert!(sim.net(sim.net_of(end).unwrap()).unwrap().too_big);
        let cut = IVec3::new(cap as i32 + 6, 0, 0);
        world.remove_block(cut);
        sim.notify(&world, cut);
        while sim.pending() > 0 {
            sim.rebuild(&world);
        }
        assert!(!sim.net(sim.net_of(end).unwrap()).unwrap().too_big);
        assert_ne!(sim.status(end), Some(PowerStatus::NetworkTooBig));
    }

    #[test]
    fn a_level_change_of_a_cable_does_not_rebuild_its_network() {
        let mut world = world();
        put(&mut world, IVec3::ZERO, BlockId::CombustionGenerator);
        line(&mut world, IVec3::X, 4);
        put(&mut world, IVec3::new(5, 0, 0), BlockId::Battery);
        let mut sim = flooded(&world, PowerSim::default());
        let net = sim.net_of(IVec3::X);

        let live = BlockData {
            level: state::LIVE,
            ..BlockData::new(BlockId::PowerCable, BlockDirection::Front)
        };
        world.set_block(IVec3::X, live);
        sim.notify(&world, IVec3::X);
        // and so does a generator that lights, nor a battery that shows a bar
        put(&mut world, IVec3::ZERO, BlockId::LitCombustionGenerator);
        sim.notify(&world, IVec3::ZERO);
        world.set_block(
            IVec3::new(5, 0, 0),
            BlockData {
                level: 2,
                ..BlockData::new(BlockId::Battery, BlockDirection::Front)
            },
        );
        sim.notify(&world, IVec3::new(5, 0, 0));
        assert_eq!(sim.pending(), 0);
        assert_eq!(sim.net_of(IVec3::X), net);
        assert_eq!(sim.net_of(IVec3::ZERO), net);
    }

    #[test]
    fn a_net_whose_chunk_is_gone_is_rebuilt_from_what_is_left() {
        let mut world = world();
        // across the border between the chunks 0 and 1 along x
        line(&mut world, IVec3::new(10, 0, 0), 12);
        let mut sim = flooded(&world, PowerSim::default());
        let whole = sim.net_of(IVec3::new(10, 0, 0)).unwrap();
        assert_eq!(sim.net_of(IVec3::new(21, 0, 0)), Some(whole));

        world.remove_chunk(IVec3::new(1, 0, 0));
        sim.check_unloaded(&world);
        while sim.pending() > 0 {
            sim.rebuild(&world);
        }
        let left = sim.net_of(IVec3::new(10, 0, 0)).expect("what is left");
        assert_ne!(left, whole);
        assert_eq!(sim.net(left).unwrap().nodes.len(), 6);
        assert_eq!(sim.net_of(IVec3::new(16, 0, 0)), None, "gone");
        assert_eq!(sim.net_of(IVec3::new(21, 0, 0)), None, "gone");
    }

    #[test]
    fn the_same_world_gives_the_same_networks() {
        let mut world = world();
        put(&mut world, IVec3::ZERO, BlockId::CombustionGenerator);
        line(&mut world, IVec3::X, 20);
        line(&mut world, IVec3::new(0, 2, 0), 30);
        put(&mut world, IVec3::new(5, 1, 0), BlockId::Battery);
        put(&mut world, IVec3::new(9, 3, 0), BlockId::InductionFurnace);
        line(&mut world, IVec3::new(-10, 5, 3), 8);
        let one = flooded(&world, PowerSim::default());
        let two = flooded(&world.clone(), PowerSim::default());
        let nets = |sim: &PowerSim| -> Vec<(NetId, Net)> {
            sim.nets().map(|(id, net)| (id, net.clone())).collect()
        };
        assert_eq!(nets(&one), nets(&two));
        assert!(!nets(&one).is_empty());
    }

    /// Two power poles apart, in two chunks along x, each with a cable beside it.
    fn two_poles(world: &mut ChunkMap) -> (IVec3, IVec3) {
        let (a, b) = (IVec3::new(4, 0, 0), IVec3::new(20, 0, 0));
        for pole in [a, b] {
            put(world, pole, BlockId::PowerPole);
            put(world, pole + IVec3::Z, BlockId::PowerCable);
        }
        (a, b)
    }

    #[test]
    fn a_line_joins_the_networks_of_its_poles_and_taken_down_parts_them() {
        let mut world = world();
        let (a, b) = two_poles(&mut world);
        let mut sim = flooded(&world, PowerSim::default());
        assert!(sim.net_of(a).is_some() && sim.net_of(b).is_some());
        assert_ne!(sim.net_of(a), sim.net_of(b));

        let line = PowerLine::new(a, b);
        world.power_lines_mut().insert(line);
        sim.rebuild(&world);
        assert!(sim.net_of(a).is_some());
        assert_eq!(sim.net_of(a), sim.net_of(b + IVec3::Z));

        world.power_lines_mut().remove(&line);
        sim.rebuild(&world);
        assert!(sim.net_of(a).is_some() && sim.net_of(b).is_some());
        assert_ne!(sim.net_of(a), sim.net_of(b));
    }

    #[test]
    fn a_line_to_a_pole_whose_chunk_is_not_loaded_links_nothing_until_it_is() {
        let mut world = world();
        let (a, b) = two_poles(&mut world);
        world.power_lines_mut().insert(PowerLine::new(a, b));
        let mut sim = flooded(&world, PowerSim::default());
        let whole = sim.net_of(a).unwrap();
        assert_eq!(sim.net_of(b), Some(whole));

        let far = crate::world::global_block_to_chunk_pos(&b);
        assert_ne!(far, crate::world::global_block_to_chunk_pos(&a));
        let chunk = world.remove_chunk(far).unwrap();
        sim.check_unloaded(&world);
        while sim.pending() > 0 {
            sim.rebuild(&world);
        }
        let left = sim.net_of(a).expect("what is left");
        assert_eq!(sim.net(left).unwrap().nodes, vec![a, a + IVec3::Z]);
        assert_eq!(sim.net_of(b), None);

        world.insert_chunk(far, chunk);
        sim.load_chunk(&world, far);
        while sim.pending() > 0 {
            sim.rebuild(&world);
        }
        assert!(sim.net_of(a).is_some());
        assert_eq!(sim.net_of(a), sim.net_of(b));
    }
}
