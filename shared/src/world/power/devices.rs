//! What each device does in its network each tick (`PowerSim::step`): what it offers, wants,
//! can take and give, and what it does with what the balance gives it.
//!
//! - A combustion generator offers its rated power while a fuel burns or one waits in its fuel
//!   slot; it burns only for what is used (`FUEL_MJ_PER_TICK` per tick of its fuel), the energy
//!   of a part of a tick kept in `PowerCell::work`, and is lit while its fuel burns.
//! - An induction furnace wants its rated power while its input smelts and its output has room;
//!   an item is made once its `PowerProps::cost` is spent. Its `Furnace` shows its progress in
//!   `cook` (over `INDUCTION_COOK_TICKS`) and its satisfaction in `burn_left` (over 100).
//! - A battery takes and gives up to its rate, up to its capacity, and shows its fullness in
//!   0 to `MAX_BARS` bars, with a margin so that a battery at a boundary does not flicker.
//! - The cables of a network are live while it moves energy, by the rule of `LIVE_OFF_TICKS` and
//!   `LIVE_HOLD_TICKS`.
//! - A drill wants its rated power while it has a cell to dig (`drill::next_cell`) and room for
//!   what it digs; a cell is dug once its cost is spent (`drill::cost`), the energy spent on it
//!   kept in `PowerCell::work`, what it drops put into the drill's outputs at once
//!   (`drill::deliver`), and reported (`PowerEffects::dug`) for the server to drop what they did
//!   not take. It shows that it works by the rule of the cables.
//! - An air regenerator wants its rated power while its room takes air, as the rooms found it
//!   on the last tick, and keeps what it gets for them to turn into air (`super::regen`). It
//!   shows that it works by the rule of the cables, as a drill.
//! - An electric motor or an ion thruster aboard a vehicle wants its rated power times what the
//!   vehicle's physics asked of it (`Aboard::asked`), nothing in the world; what it gets, as a
//!   share of its rated power, goes back to the physics (`PowerEffects::fed`).
//! - A ship plug aboard offers what its buffer holds (`PowerCell::energy`), up to its rate, and
//!   spends only what its network used, as a generator burns; its network uses it before its
//!   generators burn (`balance`). Unplugged from its shore socket (`Aboard::plugged`), it still
//!   gives what is left in its buffer, and says so. A shore socket asks the room of its plug's
//!   buffer, up to its rate (`PowerContext::sockets`); what it gets goes into that buffer
//!   (`PowerEffects::socketed`). Both show that energy flows (`state::LIVE`) by the rule of the
//!   cables.
//! - A Tesla coil charges its buffer up to its capacity at its rate; full, and its countdown
//!   (`PowerCell::timer`) out, it is ready (`PowerEffects::tesla_ready`): the server looks for
//!   what it strikes, and sets the countdown again.
//! - A solar panel offers its rate in the sun, a wind turbine in the wind, a water wheel for each
//!   point of the water around it (`super::world`). What each reads of the blocks around it (its
//!   sky, its rotor's disk, its water) is read again at its cadence only (`Surroundings`).
//!
//! A producer or a consumer that receives the signal is stopped. A device whose chunk is gone is
//! left out, and nothing is written there.
//!
//! Aboard a vehicle (`aboard`, `docs/rfcs/electricity-aboard.md`), a panel reads the world's sky
//! above the vehicle and leans with it, a generator burns the vehicle's tank (lit while it
//! gives), and the devices that need the world around them do nothing and say so
//! (`PowerKind::works_aboard`); in the world, so do the devices of vehicles
//! (`PowerKind::works_in_world`). A panel in the Void gives `VOID_SUN_FACTOR` times its noon
//! power, by night and in any weather, aboard or not.

use std::collections::{HashMap, VecDeque};

use bevy::math::IVec3;

use super::aboard::{Aboard, Sun};
use super::balance::{balance, Supply};
use super::drill::{self, Dug};
use super::net::{push_window, Live, Net, NetTick};
use super::regen;
use super::specs::{FUEL_MJ_PER_TICK, INDUCTION_COOK_TICKS};
use super::world::{
    rotor_blocked, sun_factor, water_score, wind_factor, MAX_WATER_SCORE, ROTOR_CHECK_TICKS,
    SKY_REFRESH_TICKS, VOID_SUN_FACTOR,
};
use super::{state, PowerCell, PowerKind, PowerStatus};
use crate::players::blocks::{fall_held_blocks, remove_broken_block};
use crate::world::ticks::sees_sky;
use crate::world::{
    fuel_ticks, signal, splitmix64, BlockData, BlockId, ChunkMap, Furnace, Station, WeatherKind,
};

/// A cable goes out after this many ticks without energy moving in its network,
pub const LIVE_OFF_TICKS: u64 = 40;
/// and no sooner than this many ticks after it last went live or out. It goes live at once: at
/// most two changes in this many.
pub const LIVE_HOLD_TICKS: u64 = 100;
/// A battery's bars change only once its energy is this far past the boundary between two of
/// them, in thousandths of its capacity.
pub const BAR_MARGIN_PERMILLE: u64 = 50;
/// The most bars a battery shows, full.
pub const MAX_BARS: u8 = 4;
/// The satisfaction an induction furnace shows in its `Furnace::burn_left`, out of this
/// (`burn_total`).
pub const SATISFACTION_SCALE: u16 = 100;

/// What the world is like this tick, for the devices.
#[derive(Debug, Clone, PartialEq)]
pub struct PowerContext {
    /// The world tick: the clock of the cables' and the readings' timers.
    pub tick: u64,
    /// The tick of the time of day, which stands still while the day does: the clock of the
    /// wind's gust, as the clients read it to turn the rotors (`world::wind_factor`).
    pub day: u64,
    /// The power of the daylight, 0 to 15 (`signal::daylight`).
    pub daylight: u8,
    pub weather: WeatherKind,
    /// The boxes no blast breaks a block in, `(min, max)` with both corners in: no drill digs
    /// there either.
    pub shields: Vec<(IVec3, IVec3)>,
    /// Whether the drills may dig (`WorldRules::drilling`): off, they ask nothing.
    pub drilling: bool,
    /// What each shore socket plugged into a ship may ask this tick, by its position: the room
    /// of its plug's buffer (`docs/rfcs/electricity-aboard.md`, A11). A socket not in it is
    /// unplugged.
    pub sockets: HashMap<IVec3, u64>,
}

/// What a device of a network did in its last steps. Never saved.
#[derive(Debug, Clone)]
pub(super) struct DeviceState {
    pub(super) status: PowerStatus,
    /// What it gave (+) or took (−) in each of its last `READING_TICKS` steps, in mJ, the latest
    /// last.
    pub(super) rates: VecDeque<i64>,
    /// What a free producer last read of the blocks around it, and the tick it reads them again.
    pub(super) seen: Option<(Surroundings, u64)>,
    /// Whether a drill or an air regenerator shows that it works (`state::WORKING`), or a
    /// generator aboard that it is lit, by the rule of the cables.
    pub(super) live: Option<Live>,
    /// A drill's job as it last looked for it (`drill_job`).
    pub(super) job: Option<DrillJob>,
}

impl DeviceState {
    fn new(status: PowerStatus) -> Self {
        Self {
            status,
            rates: VecDeque::new(),
            seen: None,
            live: None,
            job: None,
        }
    }
}

/// What a free producer reads of the blocks around it. It is read again only every
/// `SKY_REFRESH_TICKS` for the sky and `ROTOR_CHECK_TICKS` for a rotor or a wheel (the first
/// time after a wait of its own, at most that, so that the producers flooded together do not all
/// look on one tick), and afresh when its network is flooded again: a block placed or broken
/// near it shows within that time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Surroundings {
    /// A solar panel or a lightning rod: whether it sees the sky (`ticks::sees_sky`; aboard,
    /// `Aboard::sees_sky`).
    Sky(bool),
    /// A wind turbine: whether its rotor is blocked (`world::rotor_blocked`).
    Rotor { blocked: bool },
    /// A water wheel: the points of the water around it (`world::water_score`).
    Water(u32),
}

/// Notes what the device at `pos` did this step: its status, and what it gave (+) or took (−).
fn record(devices: &mut HashMap<IVec3, DeviceState>, pos: IVec3, status: PowerStatus, rate: i64) {
    let device = devices
        .entry(pos)
        .or_insert_with(|| DeviceState::new(status));
    device.status = status;
    push_window(&mut device.rates, rate);
}

/// What the free producer `block`, of `kind`, at `pos` reads around it at `tick`: what it read
/// last, until the tick to read it again. A panel `aboard` reads the world's sky too.
fn surroundings(
    world: &ChunkMap,
    devices: &mut HashMap<IVec3, DeviceState>,
    pos: IVec3,
    block: &BlockData,
    kind: PowerKind,
    tick: u64,
    aboard: Option<&Aboard>,
) -> Surroundings {
    let device = devices
        .entry(pos)
        .or_insert_with(|| DeviceState::new(PowerStatus::Idle));
    if let Some((seen, until)) = device.seen {
        if tick < until {
            return seen;
        }
    }
    let facing = block.direction.offset();
    let (seen, every) = match kind {
        PowerKind::Solar | PowerKind::Rod => {
            let sky = match aboard {
                Some(aboard) => aboard.sees_sky(world, pos),
                None => sees_sky(world, pos),
            };
            (Surroundings::Sky(sky), SKY_REFRESH_TICKS)
        }
        PowerKind::Wind => (
            Surroundings::Rotor {
                blocked: rotor_blocked(world, pos, facing),
            },
            ROTOR_CHECK_TICKS,
        ),
        _ => (
            Surroundings::Water(water_score(world, pos, facing)),
            ROTOR_CHECK_TICKS,
        ),
    };
    let wait = match device.seen {
        // the first look: the devices flooded together look again each on a tick of its own
        None => first_wait(pos, every),
        Some(_) => every,
    };
    device.seen = Some((seen, tick.saturating_add(wait)));
    seen
}

/// How long a free producer at `pos` that looks at its surroundings every `every` ticks waits
/// after its first look: 1 to `every` ticks, from a hash of its place.
fn first_wait(pos: IVec3, every: u64) -> u64 {
    if every == 0 {
        return 0;
    }
    let column = (u64::from(pos.x as u32) << 32) | u64::from(pos.z as u32);
    1 + splitmix64(splitmix64(column) ^ u64::from(pos.y as u32)) % every
}

/// What the free producer `block` at `pos`, which reads `around` and on which falls `sun`,
/// offers this tick, rounded down to the millijoule.
fn free_offer(
    block: &BlockData,
    pos: IVec3,
    around: Surroundings,
    sun: Sun,
    ctx: &PowerContext,
) -> u64 {
    let rate = block.id.power_props().rate;
    let scaled = |factor: f32| (rate as f64 * f64::from(factor)).floor() as u64;
    match around {
        Surroundings::Sky(false) => 0,
        Surroundings::Sky(true) if sun.void => scaled(VOID_SUN_FACTOR * sun.up),
        Surroundings::Sky(sky) => scaled(sun_factor(ctx.daylight, ctx.weather, sky) * sun.up),
        Surroundings::Rotor { blocked: true } => 0,
        Surroundings::Rotor { blocked: false } => scaled(wind_factor(pos, ctx.weather, ctx.day)),
        Surroundings::Water(points) => rate.saturating_mul(u64::from(points.min(MAX_WATER_SCORE))),
    }
}

/// What a free producer that reads `around`, on which falls `sun`, and offered `offer` of which
/// `used` was used is doing, or why it makes nothing. A panel turned away from the sky sees
/// none.
fn free_status(
    around: Surroundings,
    sun: Sun,
    ctx: &PowerContext,
    offer: u64,
    used: u64,
) -> PowerStatus {
    match around {
        Surroundings::Sky(false) => PowerStatus::NoSky,
        Surroundings::Sky(true) if sun.up <= 0.0 => PowerStatus::NoSky,
        Surroundings::Sky(true) if ctx.daylight == 0 && !sun.void => PowerStatus::Night,
        Surroundings::Rotor { blocked: true } => PowerStatus::Blocked,
        Surroundings::Rotor { .. } if offer == 0 => PowerStatus::NoWind,
        Surroundings::Water(0) => PowerStatus::NoWater,
        _ if used > 0 => PowerStatus::Working,
        _ => PowerStatus::Idle,
    }
}

/// What a step did that the server acts upon.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PowerEffects {
    /// The batteries whose fullness (0 to 15) changed: the gauges beside them read it again.
    pub gauges: Vec<IVec3>,
    /// The blocks the drills dug, with what of their drops the drills' containers did not take.
    pub dug: Vec<Dug>,
    /// The drills broken since the last step: their pipe goes with them.
    pub drills_gone: Vec<IVec3>,
    /// The Tesla coils charged whose countdown is out: each looks for what it strikes.
    pub tesla_ready: Vec<IVec3>,
    /// What the generators aboard drew from the vehicle's tank, in mJ (`Aboard::tank`).
    pub burnt: u64,
    /// What each electric motor and ion thruster aboard got, by its cell, as a share of its
    /// rated power (`Vehicle::power_fed`).
    pub fed: Vec<(IVec3, f32)>,
    /// What the motors aboard got together, in motors at full power: the drive left for the
    /// networks stepped after is what they did not (`Aboard::drive`).
    pub motors_got: f32,
    /// What the ion thrusters asked, and what they and the motors got, together, in mJ
    /// (`Vehicle::powered`).
    pub drive_asked: u64,
    pub drive_got: u64,
    /// What each shore socket plugged into a ship was delivered, by its position, in mJ: for
    /// its plug's buffer.
    pub socketed: Vec<(IVec3, u64)>,
}

/// How full the battery at `pos` is, as a power: 0 when empty, 1 to 15 else, as a gauge reads
/// a chest (`signal::fullness`). None when no battery stands there.
pub fn battery_fullness(world: &ChunkMap, pos: IVec3) -> Option<u8> {
    let block = world.get_block(pos)?;
    if block.id.power() != Some(PowerKind::Battery) {
        return None;
    }
    let capacity = block.id.power_props().capacity;
    let energy = world.power_cell(pos).map_or(0, |cell| cell.energy);
    if energy == 0 || capacity == 0 {
        return Some(0);
    }
    let filled = u128::from(energy.min(capacity)) * 14 / u128::from(capacity);
    Some(1 + filled as u8)
}

/// The bars of a battery of `capacity` holding `energy`, rounded, 0 to `MAX_BARS`.
fn bars_of(energy: u64, capacity: u64) -> u8 {
    let (energy, capacity) = (u128::from(energy.min(capacity)), u128::from(capacity));
    let bars = u128::from(MAX_BARS);
    ((2 * bars * energy + capacity) / (2 * capacity)) as u8
}

/// The bars a battery of `capacity` holding `energy` shows, having shown `shown`: they change
/// only once its energy is `BAR_MARGIN_PERMILLE` past the boundary.
pub fn battery_bars(energy: u64, capacity: u64, shown: u8) -> u8 {
    if capacity == 0 {
        return 0;
    }
    let margin = capacity * BAR_MARGIN_PERMILLE / 1000;
    let up = bars_of(energy.saturating_sub(margin), capacity);
    let down = bars_of(energy.saturating_add(margin), capacity);
    let shown = shown.min(MAX_BARS);
    if up > shown {
        up
    } else if down < shown {
        down
    } else {
        shown
    }
}

/// The block of the electrical device at `pos`, its cell and its furnace made if it keeps them
/// and has none (placed by a mod, a saved map or a command): none if no such device is there,
/// its chunk gone or the block changed since the network was flooded.
fn device(world: &mut ChunkMap, pos: IVec3) -> Option<BlockData> {
    let block = *world.get_block(pos).filter(|b| b.id.power().is_some())?;
    if block.id.holds_power_cell() && world.power_cell(pos).is_none() {
        world.insert_power_cell(pos, PowerCell::default());
    }
    if block.id.holds_furnace() && world.furnace(pos).is_none() {
        world.insert_furnace(pos, Furnace::default());
    }
    Some(block)
}

/// Whether the device at `pos` receives the signal, which stops it.
fn stopped(world: &ChunkMap, pos: IVec3) -> bool {
    signal::power_at(world, pos) > 0
}

/// Changes the block at `pos` to `id`, turned as it was, if it is not already.
fn swap(world: &mut ChunkMap, pos: IVec3, block: BlockData, id: BlockId) {
    if block.id != id {
        world.set_block(pos, BlockData { id, ..block });
    }
}

/// The energy the generator at `pos` can give now: what is left of the fuel burning, and of
/// the next one in its fuel slot.
fn generator_energy(world: &ChunkMap, pos: IVec3) -> u64 {
    let Some(furnace) = world.furnace(pos) else {
        return 0;
    };
    let work = world.power_cell(pos).map_or(0, |cell| cell.work);
    let burning = (u64::from(furnace.burn_left) * FUEL_MJ_PER_TICK).saturating_sub(work);
    let next = furnace
        .fuel
        .and_then(|fuel| fuel_ticks(fuel.item_id))
        .map_or(0, |ticks| u64::from(ticks) * FUEL_MJ_PER_TICK);
    burning + next
}

/// Burns `used` of the fuel of `furnace`, `work` the energy already given of its current tick
/// of fuel, lighting the next fuel when one is out.
fn burn(furnace: &mut Furnace, work: &mut u64, mut used: u64) {
    *work = (*work).min(FUEL_MJ_PER_TICK - 1);
    while used > 0 {
        if furnace.burn_left == 0 {
            *work = 0;
            if !furnace.light_fuel() {
                break;
            }
        }
        let rest_of_tick = FUEL_MJ_PER_TICK - *work;
        if used >= rest_of_tick {
            used -= rest_of_tick;
            *work = 0;
            furnace.burn_left -= 1;
        } else {
            *work += used;
            used = 0;
        }
    }
}

/// What the induction furnace at `pos` wants this tick: the rest of the cost of the item it
/// smelts, at most its rate; nothing when it is stopped, has nothing it can smelt, or costs
/// nothing (no power field), which smelts nothing.
fn induction_want(world: &ChunkMap, pos: IVec3, block: &BlockData, stopped: bool) -> u64 {
    let props = block.id.power_props();
    let Some(furnace) = world.furnace(pos) else {
        return 0;
    };
    if stopped || props.cost == 0 || !furnace.can_make(Station::Induction) {
        return 0;
    }
    let work = world.power_cell(pos).map_or(0, |cell| cell.work);
    props.rate.min(props.cost.saturating_sub(work))
}

/// Sets the `LIVE` bit of every cable of `net` to `on`.
fn set_cables(world: &mut ChunkMap, net: &Net, on: bool) {
    for &pos in &net.nodes {
        let Some(block) = world.get_block(pos).copied() else {
            continue;
        };
        if block.id != BlockId::PowerCable {
            continue;
        }
        let level = if on {
            block.level | state::LIVE
        } else {
            block.level & !state::LIVE
        };
        if level != block.level {
            world.set_block(pos, BlockData { level, ..block });
        }
    }
}

/// The cables of `net` follow whether it `moved` energy this tick: live as soon as it moves,
/// out after `LIVE_OFF_TICKS` without, but never sooner than `LIVE_HOLD_TICKS` after they last
/// went live or out, so that a flow that flickers does not make them blink. A network just
/// flooded starts as live as any of its cables, and makes them all alike: that counts as going
/// live, not as going out.
fn update_live(world: &mut ChunkMap, net: &mut Net, tick: u64, moved: bool) {
    let changed = match &mut net.live {
        None => {
            let on = moved
                || net.nodes.iter().any(|&pos| {
                    world.get_block(pos).is_some_and(|block| {
                        block.id == BlockId::PowerCable && block.level & state::LIVE != 0
                    })
                });
            net.live = Some(Live::start(on, tick));
            true
        }
        Some(live) => live.step(tick, moved),
    };
    if changed {
        let on = net.live.is_some_and(|live| live.on);
        set_cables(world, net, on);
    }
}

impl Live {
    /// Lit as `on` at `tick`, as if it had just gone so.
    fn start(on: bool, tick: u64) -> Self {
        Self {
            on,
            last_flow: tick,
            since: on.then_some(tick),
        }
    }

    /// After a tick that `moved` energy or not: lit as soon as it moves, out after
    /// `LIVE_OFF_TICKS` without, but never sooner than `LIVE_HOLD_TICKS` after it last went lit
    /// or out. Whether it changed.
    fn step(&mut self, tick: u64, moved: bool) -> bool {
        if moved {
            self.last_flow = tick;
        }
        let held = self
            .since
            .is_some_and(|since| tick.saturating_sub(since) < LIVE_HOLD_TICKS);
        // a flow that comes back lights it at once
        let flip = if self.on {
            tick.saturating_sub(self.last_flow) >= LIVE_OFF_TICKS && !held
        } else {
            moved
        };
        if flip {
            self.on = !self.on;
            self.since = Some(tick);
        }
        flip
    }
}

/// Sets the bit `bit` of the block of the device at `pos` to `on`, if it is not already.
fn set_state(world: &mut ChunkMap, pos: IVec3, block: BlockData, bit: u8, on: bool) {
    let level = if on {
        block.level | bit
    } else {
        block.level & !bit
    };
    if level != block.level {
        world.set_block(pos, BlockData { level, ..block });
    }
}

/// A network too big moves nothing: its cables, its induction furnaces, its drills, its air
/// regenerators, its plugs and its sockets go out, once.
pub(super) fn settle_too_big(world: &mut ChunkMap, net: &mut Net, tick: u64) {
    if net.live.is_none() {
        for &pos in net.consumers.iter().chain(&net.producers) {
            let Some(block) = device(world, pos) else {
                continue;
            };
            match block.id.power() {
                Some(PowerKind::Induction) => induce(world, pos, block, 0, 0),
                Some(PowerKind::Drill | PowerKind::Regenerator) => {
                    set_state(world, pos, block, state::WORKING, false)
                }
                Some(PowerKind::Plug | PowerKind::Socket) => {
                    set_state(world, pos, block, state::LIVE, false);
                }
                _ => {}
            }
        }
        net.live = Some(Live {
            on: false,
            last_flow: tick,
            since: None,
        });
        set_cables(world, net, false);
    }
}

/// Why the device `block` does nothing where it stands, if it does nothing there: a device of
/// the world only aboard (`PowerKind::works_aboard`), or one of vehicles in the world
/// (`PowerKind::works_in_world`).
fn out_of_place(block: &BlockData, aboard: bool) -> Option<PowerStatus> {
    let kind = block.id.power()?;
    if aboard && !kind.works_aboard() {
        Some(PowerStatus::NotOnVehicles)
    } else if !aboard && !kind.works_in_world() {
        Some(PowerStatus::OnlyOnVehicles)
    } else {
        None
    }
}

/// A device out of its place (`out_of_place`): it shows itself at rest, and says `why`.
fn rest(
    world: &mut ChunkMap,
    devices: &mut HashMap<IVec3, DeviceState>,
    pos: IVec3,
    block: BlockData,
    why: PowerStatus,
) {
    match block.id.power() {
        Some(PowerKind::Induction) => swap(world, pos, block, BlockId::InductionFurnace),
        Some(PowerKind::Drill | PowerKind::Regenerator) => {
            set_state(world, pos, block, state::WORKING, false)
        }
        Some(PowerKind::Plug | PowerKind::Socket) => {
            set_state(world, pos, block, state::LIVE, false);
        }
        _ => {}
    }
    record(devices, pos, why, 0);
}

/// One tick of `net`: what its devices offer, want, take and give, the balance, and what each
/// does with its share. On a vehicle's grid when `aboard`.
pub(super) fn step_net(
    world: &mut ChunkMap,
    ctx: &PowerContext,
    net: &mut Net,
    devices: &mut HashMap<IVec3, DeviceState>,
    effects: &mut PowerEffects,
    aboard: Option<&Aboard>,
) {
    let mut supply = Supply::default();
    // what is left in the vehicle's tank for its generators, the networks stepped before this
    // one served: none for a tank that burns for free
    let mut tank = aboard
        .and_then(|aboard| aboard.tank)
        .map(|tank| tank.saturating_sub(effects.burnt));
    // in the order of their lists in `supply`
    let mut generators = Vec::new();
    let mut free = Vec::new();
    let mut plugs = Vec::new();
    for &pos in &net.producers {
        let Some(block) = device(world, pos) else {
            continue;
        };
        if let Some(why) = out_of_place(&block, aboard.is_some()) {
            rest(world, devices, pos, block, why);
            continue;
        }
        let stopped = stopped(world, pos);
        match block.id.power() {
            Some(PowerKind::Generator) => {
                let rate = block.id.power_props().rate;
                let offer = if stopped {
                    0
                } else if aboard.is_some() {
                    // the tank it offers is kept for it until the balance says what it burnt
                    let offer = tank.map_or(rate, |left| rate.min(left));
                    if let Some(left) = &mut tank {
                        *left -= offer;
                    }
                    offer
                } else {
                    rate.min(generator_energy(world, pos))
                };
                generators.push((pos, block, stopped));
                supply.fuel.push(offer);
            }
            Some(kind) if kind.is_free() => {
                // a free producer stopped reads nothing around it
                let around = (!stopped)
                    .then(|| surroundings(world, devices, pos, &block, kind, ctx.tick, aboard));
                let sun = Sun::on(world, pos, aboard);
                let offer = around.map_or(0, |around| free_offer(&block, pos, around, sun, ctx));
                free.push((pos, around, sun));
                supply.free.push(offer);
            }
            // what the shore put in its buffer, plugged or no longer: energy aboard; kept for it
            // until the balance says what its network used
            Some(PowerKind::Plug) => {
                let plugged = aboard.is_some_and(|aboard| aboard.plugged.contains(&pos));
                let buffer = world.power_cell(pos).map_or(0, |cell| cell.energy);
                let offer = if !stopped {
                    block.id.power_props().rate.min(buffer)
                } else {
                    0
                };
                plugs.push((pos, block, stopped, plugged));
                supply.shore.push(offer);
            }
            // a lightning rod gives its strikes, outside the balance: it says whether it may take
            // one, and works while it glows from the last
            _ => {
                let status = if stopped {
                    PowerStatus::StoppedBySignal
                } else {
                    match surroundings(
                        world,
                        devices,
                        pos,
                        &block,
                        PowerKind::Rod,
                        ctx.tick,
                        aboard,
                    ) {
                        Surroundings::Sky(false) => PowerStatus::NoSky,
                        _ if block.id == BlockId::HotLightningRod => PowerStatus::Working,
                        _ => PowerStatus::Idle,
                    }
                };
                record(devices, pos, status, 0);
            }
        }
    }
    // the drive the networks stepped before left to the motors, shared by the running ones of
    // this one (A9): a motor a lever holds, or one on a network that cannot feed it, leaves it
    // to the others
    let drive_share = aboard.map_or(0.0, |aboard| {
        let running = net
            .consumers
            .iter()
            .filter(|&&pos| {
                world
                    .get_block(pos)
                    .is_some_and(|block| block.id.power() == Some(PowerKind::Motor))
                    && !stopped(world, pos)
            })
            .count();
        let left = (aboard.drive - effects.motors_got).max(0.0);
        if running == 0 {
            0.0
        } else {
            (left / running as f32).min(1.0)
        }
    });
    let mut consumers = Vec::new();
    for &pos in &net.consumers {
        let Some(block) = device(world, pos) else {
            continue;
        };
        if let Some(why) = out_of_place(&block, aboard.is_some()) {
            rest(world, devices, pos, block, why);
            continue;
        }
        let stopped = stopped(world, pos);
        let mut job = None;
        let want = match block.id.power() {
            Some(PowerKind::Induction) => induction_want(world, pos, &block, stopped),
            Some(PowerKind::Drill) => {
                let device = devices
                    .entry(pos)
                    .or_insert_with(|| DeviceState::new(PowerStatus::Idle));
                let found = drill_job(world, pos, &block, ctx, &mut device.job);
                let want = drill_want(world, pos, &block, &found, stopped);
                job = Some(found);
                want
            }
            Some(PowerKind::Tesla) => tesla_want(world, pos, &block, stopped),
            Some(PowerKind::Regenerator) => {
                let rate = block.id.power_props().rate;
                let asked = world
                    .power_cell(pos)
                    .map_or(Err(PowerStatus::NotSealed), |cell| regen::want(cell, rate));
                // why it asks nothing, as a drill says why it digs nothing
                job = asked.err().map(Err);
                if stopped {
                    0
                } else {
                    asked.unwrap_or(0)
                }
            }
            // the room of the buffer of the plug resting against it, if one does
            Some(PowerKind::Socket) => match ctx.sockets.get(&pos) {
                None => {
                    job = Some(Err(PowerStatus::Unplugged));
                    0
                }
                Some(&room) => {
                    // its ship takes no more
                    if room == 0 {
                        job = Some(Err(PowerStatus::Full));
                    }
                    if stopped {
                        0
                    } else {
                        block.id.power_props().rate.min(room)
                    }
                }
            },
            // its share of what its vehicle's drive asked: nothing in the world
            Some(PowerKind::Motor) if !stopped => {
                (block.id.power_props().rate as f64 * f64::from(drive_share)).round() as u64
            }
            // what its vehicle's throttle asked of it (`Aboard::asked`): nothing in the world
            Some(PowerKind::IonThruster) => match aboard {
                Some(aboard) if !stopped => aboard.asked(pos, block.id.power_props().rate),
                _ => 0,
            },
            _ => 0,
        };
        consumers.push((pos, block, stopped, job));
        supply.wants.push(want);
    }
    let mut batteries = Vec::new();
    for &pos in &net.storages {
        let Some(block) = device(world, pos) else {
            continue;
        };
        let props = block.id.power_props();
        let energy = world
            .power_cell(pos)
            .map_or(0, |cell| cell.energy)
            .min(props.capacity);
        batteries.push((pos, block, energy));
        supply
            .can_take
            .push(props.rate.min(props.capacity - energy));
        supply.can_give.push(props.rate.min(energy));
    }

    let flow = balance(&supply);

    for (k, &(pos, block, stopped)) in generators.iter().enumerate() {
        let (offer, used) = (supply.fuel[k], flow.fuel_used[k]);
        if aboard.is_some() {
            // it burnt the vehicle's tank, lit while it gives by the rule of the cables: a drive
            // that comes and goes does not make it blink
            effects.burnt += used;
            let device = devices
                .entry(pos)
                .or_insert_with(|| DeviceState::new(PowerStatus::Idle));
            let lit = block.id == BlockId::LitCombustionGenerator;
            let id = if follow_live(&mut device.live, ctx.tick, used > 0, lit) {
                BlockId::LitCombustionGenerator
            } else {
                BlockId::CombustionGenerator
            };
            swap(world, pos, block, id);
        } else if let Some(before) = world.furnace(pos).cloned() {
            let mut furnace = before.clone();
            let cell = world.power_cell(pos).copied().unwrap_or_default();
            let mut work = cell.work;
            burn(&mut furnace, &mut work, used);
            let lit = furnace.is_lit();
            if furnace != before {
                if let Some(stored) = world.furnace_mut(pos) {
                    *stored = furnace;
                }
            }
            if work != cell.work {
                if let Some(cell) = world.power_cell_mut(pos) {
                    cell.work = work;
                }
            }
            let id = if lit {
                BlockId::LitCombustionGenerator
            } else {
                BlockId::CombustionGenerator
            };
            swap(world, pos, block, id);
        }
        let status = if stopped {
            PowerStatus::StoppedBySignal
        } else if offer == 0 {
            PowerStatus::NoFuel
        } else if used > 0 {
            PowerStatus::Working
        } else {
            PowerStatus::Idle
        };
        record(devices, pos, status, mj(used));
    }
    for (k, &(pos, block, stopped, plugged)) in plugs.iter().enumerate() {
        let used = flow.shore_used[k];
        if used > 0 {
            if let Some(cell) = world.power_cell_mut(pos) {
                cell.energy -= used;
            }
        }
        let device = devices
            .entry(pos)
            .or_insert_with(|| DeviceState::new(PowerStatus::Idle));
        let lit = block.level & state::LIVE != 0;
        let on = follow_live(&mut device.live, ctx.tick, used > 0, lit);
        set_state(world, pos, block, state::LIVE, on);
        let status = if stopped {
            PowerStatus::StoppedBySignal
        } else if !plugged {
            PowerStatus::Unplugged
        } else if used > 0 {
            PowerStatus::Working
        } else {
            PowerStatus::Idle
        };
        record(devices, pos, status, mj(used));
    }
    for (k, &(pos, around, sun)) in free.iter().enumerate() {
        let (offer, used) = (supply.free[k], flow.free_used[k]);
        let status = around.map_or(PowerStatus::StoppedBySignal, |around| {
            free_status(around, sun, ctx, offer, used)
        });
        // what it makes, whether used or lost
        record(devices, pos, status, mj(offer));
    }

    for (k, (pos, block, stopped, job)) in consumers.into_iter().enumerate() {
        let (want, got) = (supply.wants[k], flow.got[k]);
        match block.id.power() {
            Some(PowerKind::Induction) => induce(world, pos, block, want, got),
            Some(PowerKind::Drill) => {
                let device = devices
                    .entry(pos)
                    .or_insert_with(|| DeviceState::new(PowerStatus::Idle));
                dig(
                    world,
                    pos,
                    block,
                    job,
                    got,
                    ctx.tick,
                    &mut device.live,
                    effects,
                );
            }
            Some(PowerKind::Tesla) => charge_coil(world, pos, block, got, stopped, effects),
            Some(PowerKind::Regenerator) => {
                regen::deliver(world, pos, got);
                let device = devices
                    .entry(pos)
                    .or_insert_with(|| DeviceState::new(PowerStatus::Idle));
                let lit = block.level & state::WORKING != 0;
                let on = follow_live(&mut device.live, ctx.tick, got > 0, lit);
                set_state(world, pos, block, state::WORKING, on);
            }
            // what it got goes into its plug's buffer
            Some(PowerKind::Socket) => {
                if got > 0 {
                    effects.socketed.push((pos, got));
                }
                let device = devices
                    .entry(pos)
                    .or_insert_with(|| DeviceState::new(PowerStatus::Idle));
                let lit = block.level & state::LIVE != 0;
                let on = follow_live(&mut device.live, ctx.tick, got > 0, lit);
                set_state(world, pos, block, state::LIVE, on);
            }
            // its vehicle's physics drives or pushes with it until the next tick
            Some(PowerKind::Motor | PowerKind::IonThruster) if aboard.is_some() => {
                let rate = block.id.power_props().rate;
                let share = if rate > 0 {
                    (got as f64 / rate as f64) as f32
                } else {
                    0.0
                };
                effects.fed.push((pos, share));
                // the motors' drive is counted asked whole, by the vehicle (`step_vehicle`)
                if block.id.power() == Some(PowerKind::Motor) {
                    effects.motors_got += share;
                } else {
                    effects.drive_asked += want;
                }
                effects.drive_got += got;
            }
            _ => {}
        }
        let status = match job {
            _ if stopped => PowerStatus::StoppedBySignal,
            Some(Err(why)) => why,
            // a drill whose work is done digs without asking
            Some(Ok(_)) if want == 0 => PowerStatus::Working,
            _ if want == 0 => PowerStatus::Idle,
            _ if got < want => PowerStatus::Starved,
            _ => PowerStatus::Working,
        };
        record(devices, pos, status, -mj(got));
    }

    for (k, &(pos, block, energy)) in batteries.iter().enumerate() {
        let (charged, discharged) = (flow.charged[k], flow.discharged[k]);
        let props = block.id.power_props();
        let after = energy + charged - discharged;
        let fullness = battery_fullness(world, pos);
        if world.power_cell(pos).map(|cell| cell.energy) != Some(after) {
            if let Some(cell) = world.power_cell_mut(pos) {
                cell.energy = after;
            }
        }
        if battery_fullness(world, pos) != fullness {
            effects.gauges.push(pos);
        }
        let bars = battery_bars(after, props.capacity, block.level & state::BARS);
        if bars != block.level & state::BARS {
            let level = (block.level & !state::BARS) | bars;
            world.set_block(pos, BlockData { level, ..block });
        }
        let status = if charged > 0 {
            PowerStatus::Charging
        } else if discharged > 0 {
            PowerStatus::Discharging
        } else if after >= props.capacity {
            PowerStatus::Full
        } else {
            PowerStatus::Idle
        };
        record(devices, pos, status, mj(discharged) - mj(charged));
    }

    let sum = |values: &[u64]| values.iter().sum::<u64>();
    let tick = NetTick {
        made: sum(&supply.free) + sum(&flow.shore_used) + sum(&flow.fuel_used),
        asked: sum(&supply.wants),
        delivered: sum(&flow.got),
        charged: sum(&flow.charged),
        discharged: sum(&flow.discharged),
        lost: flow.lost,
    };
    push_window(&mut net.history, tick);
    let moved = flow.got.iter().chain(&flow.charged).any(|&mj| mj > 0);
    update_live(world, net, ctx.tick, moved);
}

/// `energy` mJ as a rate that may be taken (−): no device moves the 9 EJ a tick it overflows at.
fn mj(energy: u64) -> i64 {
    i64::try_from(energy).unwrap_or(i64::MAX)
}

/// The progress an induction furnace shows, over `INDUCTION_COOK_TICKS`, with `work` done of an
/// item that costs `cost`, more than 0.
fn cook_of(work: u64, cost: u64) -> u16 {
    (u128::from(work.min(cost)) * u128::from(INDUCTION_COOK_TICKS) / u128::from(cost)) as u16
}

/// The induction furnace at `pos` that wanted `want` got `got`: its work goes on, an item made
/// once its cost is spent; it loses its progress when it has nothing it can smelt. Lit while it
/// gets energy.
fn induce(world: &mut ChunkMap, pos: IVec3, block: BlockData, want: u64, got: u64) {
    let Some(before) = world.furnace(pos).cloned() else {
        return;
    };
    let cost = block.id.power_props().cost;
    let mut furnace = before.clone();
    let cell = world.power_cell(pos).copied().unwrap_or_default();
    let mut work = cell.work;
    if cost > 0 && furnace.can_make(Station::Induction) {
        // the dialog sets the cook back when another input is put in: that one starts afresh,
        // as in a furnace
        if furnace.cook != cook_of(work, cost) {
            work = 0;
        }
        work += got;
        if work >= cost && furnace.make_one(Station::Induction) {
            work -= cost;
        }
        furnace.cook = cook_of(work, cost);
    } else {
        work = 0;
        furnace.cook = 0;
    }
    furnace.burn_left = if want > 0 {
        (u128::from(got) * u128::from(SATISFACTION_SCALE) / u128::from(want)) as u16
    } else {
        0
    };
    furnace.burn_total = SATISFACTION_SCALE;
    if furnace != before {
        if let Some(stored) = world.furnace_mut(pos) {
            *stored = furnace;
        }
    }
    if work != cell.work {
        if let Some(cell) = world.power_cell_mut(pos) {
            cell.work = work;
        }
    }
    let id = if got > 0 {
        BlockId::LitInductionFurnace
    } else {
        BlockId::InductionFurnace
    };
    swap(world, pos, block, id);
}

/// What a drill does this tick: the cell it digs and what that costs, or why it digs none.
type DrillJob = Result<(IVec3, u64), PowerStatus>;

/// The cell the drill `block` at `pos` digs this tick and its cost, or why it digs none: its
/// layer found from its pipe (walked down once a second, else from where it was last), its next
/// cell there, and room for what that drops. What it found last (`known`) holds but once a
/// second and when its work is about to pay for its cell: a drill waiting or at work looks at
/// the blocks around it no more often, and afresh when it digs (`dig` looks again at what the
/// other drills of the tick changed). None while the world forbids drilling, which it looks at
/// every tick.
fn drill_job(
    world: &ChunkMap,
    pos: IVec3,
    block: &BlockData,
    ctx: &PowerContext,
    known: &mut Option<DrillJob>,
) -> DrillJob {
    if !ctx.drilling {
        return Err(PowerStatus::ForbiddenByRule);
    }
    let props = block.id.power_props();
    let cell = world.power_cell(pos).copied().unwrap_or_default();
    // a pipe broken above where the drill digs is found again within a second
    let walk = ctx.tick % crate::TICKS_PER_SECOND == first_wait(pos, crate::TICKS_PER_SECOND) - 1;
    let due = match *known {
        Some(Ok((_, cost))) => cell.work.saturating_add(props.rate) >= cost,
        Some(Err(_)) => false,
        None => true,
    };
    if let Some(job) = known.filter(|_| !walk && !due) {
        return job;
    }
    let job = look_for_job(world, pos, props, cell.depth, walk, ctx);
    *known = Some(job);
    job
}

/// `drill_job` looked for, for a drill of `props` at `pos` that was `depth` layers down, its
/// pipe walked down if `walk`.
fn look_for_job(
    world: &ChunkMap,
    pos: IVec3,
    props: super::specs::PowerProps,
    depth: u16,
    walk: bool,
    ctx: &PowerContext,
) -> DrillJob {
    let y = if walk {
        drill::layer(world, pos)
    } else {
        drill::layer_from(world, pos, depth)
    };
    let at = drill::next_cell_in(world, pos, y, &ctx.shields)?;
    let cost = match world.get_block(at) {
        Some(target) if drill::outputs_full(world, pos, target) => {
            return Err(PowerStatus::Full);
        }
        Some(target) => drill::cost(props, target),
        // the pipe laid where nothing is
        None => props.cost,
    };
    // a cell of no cost would be dug each tick for nothing
    if cost == 0 {
        return Err(PowerStatus::Idle);
    }
    Ok((at, cost))
}

/// What the drill at `pos` wants for `job`: the rest of its cost, at most its rate.
fn drill_want(
    world: &ChunkMap,
    pos: IVec3,
    block: &BlockData,
    job: &DrillJob,
    stopped: bool,
) -> u64 {
    let Ok((_, cost)) = *job else {
        return 0;
    };
    if stopped {
        return 0;
    }
    let work = world.power_cell(pos).map_or(0, |cell| cell.work);
    block.id.power_props().rate.min(cost.saturating_sub(work))
}

/// The drill at `pos`, given `got` for `job`: its work goes on, and the cell is dug once its cost
/// is spent, the centre of a layer turned into pipe; then where its layer is. It shows that it
/// works by the rule of the cables, `live`.
#[allow(clippy::too_many_arguments)]
fn dig(
    world: &mut ChunkMap,
    pos: IVec3,
    block: BlockData,
    job: Option<DrillJob>,
    got: u64,
    tick: u64,
    live: &mut Option<Live>,
    effects: &mut PowerEffects,
) {
    let Some(before) = world.power_cell(pos).copied() else {
        return;
    };
    let mut cell = before;
    if let Some(Ok((at, cost))) = job {
        cell.work = cell.work.saturating_add(got);
        let found = world.get_block(at).copied();
        let centre = at.x == pos.x && at.z == pos.z;
        // since its job was found, another drill of the tick dug the cell or laid its pipe
        // there, or filled the outputs: the work waits for its next job
        let gone = !centre && found.is_none_or(|found| found.id == BlockId::DrillPipe);
        let full = found.is_some_and(|found| drill::outputs_full(world, pos, &found));
        if cell.work >= cost && !gone && !full {
            cell.work = 0;
            // as a player breaks it: its other half goes with it, and what it held falls
            let mut dug = Vec::new();
            if let Some(found) = found {
                remove_broken_block(world, at, &found);
                dug.push((at, found));
                dug.extend(fall_held_blocks(world, at));
            }
            if centre {
                let pipe = BlockData::new(BlockId::DrillPipe, crate::world::BlockDirection::Front);
                world.set_block(at, pipe);
            }
            for (at, block) in dug {
                let left = drill::deliver(world, pos, &block);
                effects.dug.push(Dug {
                    drill: pos,
                    at,
                    block,
                    left,
                });
            }
        }
    }
    cell.depth = drill::depth_of(pos, drill::layer_from(world, pos, cell.depth));
    if cell != before {
        if let Some(stored) = world.power_cell_mut(pos) {
            *stored = cell;
        }
    }
    let lit = block.level & state::WORKING != 0;
    let on = follow_live(live, tick, got > 0, lit);
    set_state(world, pos, block, state::WORKING, on);
}

/// Whether a device that shows it works by the rule of the cables, `live`, shows it after a tick
/// it worked or not (`worked`); `lit`, whether it shows it now, starts the rule.
fn follow_live(live: &mut Option<Live>, tick: u64, worked: bool, lit: bool) -> bool {
    match live {
        Some(live) => {
            live.step(tick, worked);
            live.on
        }
        None => {
            let on = worked || lit;
            *live = Some(Live::start(on, tick));
            on
        }
    }
}

/// What the Tesla coil at `pos` wants: what its buffer lacks, at most its rate; nothing when
/// it is stopped.
fn tesla_want(world: &ChunkMap, pos: IVec3, block: &BlockData, stopped: bool) -> u64 {
    if stopped {
        return 0;
    }
    let props = block.id.power_props();
    let energy = world.power_cell(pos).map_or(0, |cell| cell.energy);
    props.rate.min(props.capacity.saturating_sub(energy))
}

/// The Tesla coil at `pos` given `got`: its buffer charges, its countdown runs; ready once both
/// are done, unless the signal stops it.
fn charge_coil(
    world: &mut ChunkMap,
    pos: IVec3,
    block: BlockData,
    got: u64,
    stopped: bool,
    effects: &mut PowerEffects,
) {
    let Some(before) = world.power_cell(pos).copied() else {
        return;
    };
    let capacity = block.id.power_props().capacity;
    let mut cell = before;
    cell.energy = cell.energy.saturating_add(got).min(capacity);
    cell.timer = cell.timer.saturating_sub(1);
    if cell != before {
        if let Some(stored) = world.power_cell_mut(pos) {
            *stored = cell;
        }
    }
    if !stopped && capacity > 0 && cell.energy >= capacity && cell.timer == 0 {
        effects.tesla_ready.push(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::power::msg::READING_TICKS;
    use crate::world::power::{NetReading, PowerProps, PowerReading, PowerSim};
    use crate::world::signal::state as signal_state;
    use crate::world::{smelting_result, BlockDirection, ItemId, ItemStack};

    /// An empty world whose chunks span the blocks -16..48 along x and -16..16 along y and z.
    fn world() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-16, -16, -16), IVec3::new(47, 15, 15))
    }

    /// Places `id` at `pos` as a player does: with its furnace and its cell.
    fn put(world: &mut ChunkMap, pos: IVec3, id: BlockId) {
        world.set_block(pos, BlockData::new(id, BlockDirection::Front));
        if id.holds_furnace() {
            world.insert_furnace(pos, Furnace::default());
        }
        if id.holds_power_cell() {
            world.insert_power_cell(pos, PowerCell::default());
        }
    }

    fn stack(item_id: ItemId, nb: u32) -> ItemStack {
        ItemStack {
            item_id,
            item_type: item_id.get_default_type(),
            nb,
        }
    }

    fn props(id: BlockId) -> PowerProps {
        id.power_props()
    }

    fn energy(world: &ChunkMap, pos: IVec3) -> u64 {
        world.power_cell(pos).map_or(0, |cell| cell.energy)
    }

    fn set_energy(world: &mut ChunkMap, pos: IVec3, energy: u64) {
        world.power_cell_mut(pos).unwrap().energy = energy;
    }

    fn furnace(world: &ChunkMap, pos: IVec3) -> &Furnace {
        world.furnace(pos).unwrap()
    }

    /// A world and its sim, ticking as the server does: the blocks changed are notified, the
    /// networks rebuilt, then the step.
    struct Run {
        world: ChunkMap,
        sim: PowerSim,
        tick: u64,
        effects: PowerEffects,
        /// The daylight and the weather of the ticks to come: noon under a clear sky.
        daylight: u8,
        weather: WeatherKind,
        /// Whether the drills may dig (`WorldRules::drilling`).
        drilling: bool,
    }

    impl Run {
        fn new(world: ChunkMap) -> Self {
            Self::with_sim(world, PowerSim::default())
        }

        fn with_sim(world: ChunkMap, mut sim: PowerSim) -> Self {
            let mut chunks: Vec<IVec3> = world.chunk_positions().collect();
            chunks.sort_by_key(|c| (c.x, c.y, c.z));
            for chunk in chunks {
                sim.load_chunk(&world, chunk);
            }
            Self {
                world,
                sim,
                tick: 0,
                effects: PowerEffects::default(),
                daylight: signal::MAX_POWER,
                weather: WeatherKind::Clear,
                drilling: true,
            }
        }

        fn ticks(&mut self, n: u64) {
            for _ in 0..n {
                for pos in self.world.take_changed_blocks() {
                    self.sim.notify(&self.world, pos);
                }
                self.sim.rebuild(&self.world);
                self.tick += 1;
                let ctx = PowerContext {
                    tick: self.tick,
                    day: self.tick,
                    daylight: self.daylight,
                    weather: self.weather,
                    shields: Vec::new(),
                    drilling: self.drilling,
                    sockets: Default::default(),
                };
                let effects = self.sim.step(&mut self.world, &ctx);
                self.effects.gauges.extend(effects.gauges);
                self.effects.dug.extend(effects.dug);
                self.effects.drills_gone.extend(effects.drills_gone);
                self.effects.tesla_ready.extend(effects.tesla_ready);
            }
        }
    }

    /// A generator at the origin holding `coal` coal, a cable, and a battery at x = 2.
    fn generator_and_battery(coal: u32) -> ChunkMap {
        let mut world = world();
        put(&mut world, IVec3::ZERO, BlockId::CombustionGenerator);
        world.furnace_mut(IVec3::ZERO).unwrap().fuel =
            (coal > 0).then(|| stack(ItemId::Coal, coal));
        put(&mut world, IVec3::X, BlockId::PowerCable);
        put(&mut world, IVec3::new(2, 0, 0), BlockId::Battery);
        world
    }

    const BATTERY: IVec3 = IVec3::new(2, 0, 0);

    /// The energy the generator at the origin burnt, from what is left of its fuel.
    fn burnt(world: &ChunkMap, coal_before: u32) -> u64 {
        let furnace = furnace(world, IVec3::ZERO);
        let coal_ticks = u64::from(fuel_ticks(ItemId::Coal).unwrap());
        let left = furnace.fuel.map_or(0, |fuel| fuel.nb);
        let lit = u64::from(coal_before - left);
        let work = world.power_cell(IVec3::ZERO).unwrap().work;
        lit * coal_ticks * FUEL_MJ_PER_TICK
            - (u64::from(furnace.burn_left) * FUEL_MJ_PER_TICK - work)
    }

    #[test]
    fn a_generator_with_coal_charges_a_battery_and_burns_only_what_is_used() {
        let mut run = Run::new(generator_and_battery(2));
        run.ticks(10);
        let charged = energy(&run.world, BATTERY);
        assert!(charged > 0);
        assert_eq!(
            charged,
            burnt(&run.world, 2),
            "every millijoule burnt is stored"
        );
        assert_eq!(
            run.world.get_block(IVec3::ZERO).unwrap().id,
            BlockId::LitCombustionGenerator
        );
        assert_eq!(run.sim.status(IVec3::ZERO), Some(PowerStatus::Working));
        assert_eq!(run.sim.status(BATTERY), Some(PowerStatus::Charging));
        assert!(run.effects.gauges.contains(&BATTERY), "the gauges read it");

        // the battery full, the flame waits
        let capacity = props(BlockId::Battery).capacity;
        set_energy(&mut run.world, BATTERY, capacity);
        run.ticks(1);
        let burn_left = furnace(&run.world, IVec3::ZERO).burn_left;
        run.ticks(20);
        assert_eq!(furnace(&run.world, IVec3::ZERO).burn_left, burn_left);
        assert!(burn_left > 0);
        assert_eq!(energy(&run.world, BATTERY), capacity);
        assert_eq!(run.sim.status(IVec3::ZERO), Some(PowerStatus::Idle));
        assert_eq!(run.sim.status(BATTERY), Some(PowerStatus::Full));
        assert_eq!(
            run.world.get_block(IVec3::ZERO).unwrap().id,
            BlockId::LitCombustionGenerator,
            "paused, still lit"
        );
    }

    /// The energy one coal gives through the generator at the origin to a bank of batteries
    /// that takes `load` a tick: the room of each is set again before each tick, so that the
    /// bank never fills, and what they took is counted until the coal is out.
    fn energy_of_a_coal(load: u64) -> u64 {
        let battery = props(BlockId::Battery);
        let generator = props(BlockId::CombustionGenerator);
        // enough batteries to take the generator's whole rate, in the plane x = 2
        let each = battery.rate.min(battery.capacity);
        let count = generator.rate.div_ceil(each).max(1);
        assert!(
            count <= 16 * 16,
            "{count} batteries do not fit the test's plane"
        );
        let bank: Vec<IVec3> = (0..count as i32)
            .map(|k| IVec3::new(2, k / 16, k % 16))
            .collect();
        let mut world = generator_and_battery(1);
        for &at in &bank[1..] {
            put(&mut world, at, BlockId::Battery);
        }
        let mut run = Run::new(world);
        let coal = u64::from(fuel_ticks(ItemId::Coal).unwrap()) * FUEL_MJ_PER_TICK;
        let mut taken = 0;
        for _ in 0..2 * coal.div_ceil(load.max(1)) + 10 {
            let mut room = load;
            for &at in &bank {
                let here = room.min(each);
                room -= here;
                set_energy(&mut run.world, at, battery.capacity - here);
            }
            let before: u64 = bank.iter().map(|&at| energy(&run.world, at)).sum();
            run.ticks(1);
            let after: u64 = bank.iter().map(|&at| energy(&run.world, at)).sum();
            taken += after - before;
            let furnace = furnace(&run.world, IVec3::ZERO);
            if furnace.fuel.is_none() && furnace.burn_left == 0 {
                return taken;
            }
        }
        panic!("the coal never burnt out");
    }

    #[test]
    fn a_coal_yields_the_same_energy_at_any_load() {
        let rate = props(BlockId::CombustionGenerator).rate;
        let full_load = energy_of_a_coal(rate);
        let half_load = energy_of_a_coal(rate / 2);
        assert_eq!(full_load, half_load);
        let coal = u64::from(fuel_ticks(ItemId::Coal).unwrap()) * FUEL_MJ_PER_TICK;
        assert_eq!(full_load, coal);
    }

    #[test]
    fn a_battery_never_holds_more_than_its_capacity_nor_takes_more_than_its_rate() {
        let battery = props(BlockId::Battery);
        let generator = props(BlockId::CombustionGenerator);
        let mut world = generator_and_battery(64);
        // enough generators to give more than the battery takes
        for z in 1..=(battery.rate / generator.rate + 1) as i32 {
            put(
                &mut world,
                IVec3::new(0, 0, z),
                BlockId::CombustionGenerator,
            );
            world.furnace_mut(IVec3::new(0, 0, z)).unwrap().fuel = Some(stack(ItemId::Coal, 64));
        }
        let mut run = Run::new(world);
        run.ticks(1);
        set_energy(
            &mut run.world,
            BATTERY,
            battery.capacity - 3 * battery.rate / 2,
        );
        let mut before = energy(&run.world, BATTERY);
        for _ in 0..5 {
            run.ticks(1);
            let now = energy(&run.world, BATTERY);
            assert!(now <= battery.capacity);
            assert!(now - before <= battery.rate, "{before} to {now}");
            before = now;
        }
        assert_eq!(before, battery.capacity);
    }

    /// `generators` generators full of coal, and `furnaces` induction furnaces full of sand, on
    /// one cable along x: how many items the furnaces made in `ticks`.
    fn smelted(generators: i32, furnaces: i32, ticks: u64) -> (u32, PowerSim) {
        let mut world = world();
        let len = generators.max(furnaces);
        for x in 0..len {
            put(&mut world, IVec3::new(x, 0, 0), BlockId::PowerCable);
        }
        for x in 0..generators {
            let at = IVec3::new(x, 1, 0);
            put(&mut world, at, BlockId::CombustionGenerator);
            world.furnace_mut(at).unwrap().fuel = Some(stack(ItemId::Coal, 64));
        }
        for x in 0..furnaces {
            let at = IVec3::new(x, -1, 0);
            put(&mut world, at, BlockId::InductionFurnace);
            world.furnace_mut(at).unwrap().input = Some(stack(ItemId::Sand, 64));
        }
        let mut run = Run::new(world);
        run.ticks(ticks);
        let made = (0..furnaces)
            .map(|x| {
                run.world
                    .furnace(IVec3::new(x, -1, 0))
                    .unwrap()
                    .output
                    .map_or(0, |s| s.nb)
            })
            .sum();
        (made, run.sim)
    }

    #[test]
    fn a_starved_induction_furnace_smelts_slower_than_a_fed_one() {
        let generator = props(BlockId::CombustionGenerator).rate;
        let induction = props(BlockId::InductionFurnace).rate;
        // more furnaces than one generator runs, and enough generators for them
        let furnaces = (generator / induction + 1) as i32;
        let generators = (furnaces as u64 * induction).div_ceil(generator) as i32;
        let (_, sim) = smelted(1, furnaces, 1);
        assert_eq!(sim.status(IVec3::new(0, -1, 0)), Some(PowerStatus::Starved));
        let (_, sim) = smelted(generators, furnaces, 1);
        assert_eq!(sim.status(IVec3::new(0, -1, 0)), Some(PowerStatus::Working));
        let ticks = 4 * u64::from(INDUCTION_COOK_TICKS);
        let (starved, _) = smelted(1, furnaces, ticks);
        let (fed, _) = smelted(generators, furnaces, ticks);
        assert!(starved > 0);
        assert!(starved < fed, "{starved} against {fed}");
    }

    #[test]
    fn taking_the_input_out_of_an_induction_furnace_loses_its_progress() {
        let mut world = generator_and_battery(8);
        world.remove_block(BATTERY);
        put(&mut world, BATTERY, BlockId::InductionFurnace);
        world.furnace_mut(BATTERY).unwrap().input = Some(stack(ItemId::Sand, 4));
        let mut run = Run::new(world);
        run.ticks(u64::from(INDUCTION_COOK_TICKS) / 2);
        assert!(furnace(&run.world, BATTERY).cook > 0);
        assert_eq!(
            run.world.get_block(BATTERY).unwrap().id,
            BlockId::LitInductionFurnace
        );

        let sand = run.world.furnace_mut(BATTERY).unwrap().input.take();
        run.ticks(1);
        assert_eq!(furnace(&run.world, BATTERY).cook, 0);
        assert_eq!(run.world.power_cell(BATTERY).unwrap().work, 0);
        assert_eq!(run.sim.status(BATTERY), Some(PowerStatus::Idle));
        assert_eq!(
            run.world.get_block(BATTERY).unwrap().id,
            BlockId::InductionFurnace
        );
        // put back, it starts again from nothing
        run.world.furnace_mut(BATTERY).unwrap().input = sand;
        run.ticks(1);
        let cook = furnace(&run.world, BATTERY).cook;
        assert!(cook > 0 && cook < INDUCTION_COOK_TICKS / 2, "{cook}");
    }

    #[test]
    fn the_signal_stops_a_generator_and_its_loss_starts_it() {
        let mut world = generator_and_battery(1);
        let lever = IVec3::new(0, 0, 1);
        let lever_at = |level| BlockData {
            level,
            ..BlockData::new(BlockId::Lever, BlockDirection::Front)
        };
        world.set_block(lever, lever_at(signal_state::ON));
        let mut run = Run::new(world);
        run.ticks(10);
        assert_eq!(energy(&run.world, BATTERY), 0);
        assert_eq!(
            run.sim.status(IVec3::ZERO),
            Some(PowerStatus::StoppedBySignal)
        );
        assert_eq!(furnace(&run.world, IVec3::ZERO).burn_left, 0, "unlit");

        run.world.set_block(lever, lever_at(0));
        run.ticks(10);
        assert!(energy(&run.world, BATTERY) > 0);
        assert_eq!(run.sim.status(IVec3::ZERO), Some(PowerStatus::Working));
    }

    const DRILL_AT: IVec3 = IVec3::new(0, 8, 0);

    /// A drill at `DRILL_AT` beside a full battery, over `layers` layers of dirt 3 by 3.
    fn drill_world(layers: i32) -> ChunkMap {
        let mut world = world();
        put(&mut world, DRILL_AT, BlockId::Drill);
        let battery = DRILL_AT + IVec3::X;
        put(&mut world, battery, BlockId::Battery);
        set_energy(&mut world, battery, props(BlockId::Battery).capacity);
        let below = DRILL_AT - IVec3::Y;
        world.fill_box(
            below - IVec3::new(1, layers - 1, 1),
            below + IVec3::new(1, 0, 1),
            BlockId::Dirt,
        );
        world
    }

    /// Runs `run` until `done`, at most `most` ticks: whether it came.
    fn run_until(run: &mut Run, most: u64, done: impl Fn(&Run) -> bool) -> bool {
        for _ in 0..most {
            if done(run) {
                return true;
            }
            run.ticks(1);
        }
        done(run)
    }

    #[test]
    fn a_drill_digs_its_layer_before_going_down_and_lays_its_pipe_in_the_middle() {
        use super::super::drill::RING;
        let mut run = Run::new(drill_world(2));
        let layer_cells = RING.len() + 1;
        assert!(run_until(&mut run, 2000, |run| run.effects.dug.len() > layer_cells));
        let first = DRILL_AT - IVec3::Y;
        let at: Vec<IVec3> = run.effects.dug.iter().map(|dug| dug.at).collect();
        // the whole first layer, its centre last, then the next one down
        assert!(at[..layer_cells].iter().all(|at| at.y == first.y), "{at:?}");
        assert_eq!(at[layer_cells - 1], first);
        assert_eq!(at[layer_cells].y, first.y - 1);
        let mut unique = at[..layer_cells].to_vec();
        unique.sort_by_key(|at| (at.x, at.z));
        unique.dedup();
        assert_eq!(unique.len(), layer_cells, "each cell once");
        // what was there, for the server to deliver
        assert!(run
            .effects
            .dug
            .iter()
            .all(|dug| dug.drill == DRILL_AT && dug.block.id == BlockId::Dirt));
        // the pipe in the middle, the rest of the layer empty
        assert_eq!(run.world.get_block(first).unwrap().id, BlockId::DrillPipe);
        for step in RING {
            assert!(run.world.get_block(first + step).is_none());
        }
        // working, and showing it
        assert_eq!(run.sim.status(DRILL_AT), Some(PowerStatus::Working));
        let drill = run.world.get_block(DRILL_AT).unwrap();
        assert_ne!(drill.level & state::WORKING, 0);
    }

    /// Every block a drill digs is paid for, at its cost, with what it took: none is dug for
    /// nothing, even after a pause.
    #[test]
    fn a_drill_digs_no_more_than_the_energy_it_took_pays_for_even_after_a_pause() {
        use super::super::drill;
        let lever = DRILL_AT - IVec3::Z;
        let lever_at = |level| BlockData {
            level,
            ..BlockData::new(BlockId::Lever, BlockDirection::Front)
        };
        let battery = DRILL_AT + IVec3::X;
        let full = props(BlockId::Battery).capacity;
        let mut run = Run::new(drill_world(3));
        let paid = |run: &Run| {
            let dug: u64 = run
                .effects
                .dug
                .iter()
                .map(|dug| drill::cost(props(BlockId::Drill), &dug.block))
                .sum();
            dug + run.world.power_cell(DRILL_AT).unwrap().work
        };
        assert!(run_until(&mut run, 2000, |run| run.effects.dug.len() >= 3));
        assert_eq!(full - energy(&run.world, battery), paid(&run));

        // stopped a long time, then let go
        run.world.set_block(lever, lever_at(signal_state::ON));
        run.ticks(5);
        assert_eq!(run.sim.status(DRILL_AT), Some(PowerStatus::StoppedBySignal));
        let (dug, left) = (run.effects.dug.len(), energy(&run.world, battery));
        run.ticks(500);
        assert_eq!(run.effects.dug.len(), dug);
        assert_eq!(energy(&run.world, battery), left);
        run.world.set_block(lever, lever_at(0));
        let rate = props(BlockId::Drill).rate;
        let dirt = BlockData::new(BlockId::Dirt, BlockDirection::Front);
        run.ticks(drill::cost(props(BlockId::Drill), &dirt) / rate);
        assert!(run.effects.dug.len() <= dug + 1, "no burst after the pause");
        assert_eq!(full - energy(&run.world, battery), paid(&run));
    }

    /// Two drills side by side whose job, the same tick, is the same cell: the centre of one,
    /// where it lays its pipe, in the ring of the other. Whichever digs first, the pipe stands.
    #[test]
    fn a_drill_never_digs_the_pipe_another_laid_in_the_same_tick() {
        for side in [IVec3::X, IVec3::NEG_X] {
            let (piping, other) = (DRILL_AT, DRILL_AT + side);
            let mut world = world();
            for drill in [piping, other] {
                put(&mut world, drill, BlockId::Drill);
                let battery = drill + IVec3::Y;
                put(&mut world, battery, BlockId::Battery);
                set_energy(&mut world, battery, props(BlockId::Battery).capacity);
            }
            // under them, one block: the centre of the one, in the ring of the other
            let centre = piping - IVec3::Y;
            put(&mut world, centre, BlockId::Dirt);
            let mut run = Run::new(world);
            assert!(run_until(&mut run, 2000, |run| !run.effects.dug.is_empty()));
            run.ticks(1);
            assert!(
                run.effects
                    .dug
                    .iter()
                    .all(|dug| dug.block.id != BlockId::DrillPipe),
                "{side}: {:?}",
                run.effects.dug
            );
            assert_eq!(
                run.world.get_block(centre).map(|block| block.id),
                Some(BlockId::DrillPipe),
                "{side}"
            );
        }
    }

    #[test]
    fn a_drill_that_stops_says_why_and_takes_nothing() {
        use super::super::drill::RING;
        let mut world = drill_world(1);
        let water = DRILL_AT - IVec3::Y + RING[5];
        world.set_block(water, BlockData::new(BlockId::Water, BlockDirection::Front));
        let battery = DRILL_AT + IVec3::X;
        let mut run = Run::new(world);
        run.ticks(100);
        assert!(run.effects.dug.is_empty(), "not a cell of the layer");
        assert_eq!(run.sim.status(DRILL_AT), Some(PowerStatus::Flooded));
        assert_eq!(
            energy(&run.world, battery),
            props(BlockId::Battery).capacity
        );
        let drill = run.world.get_block(DRILL_AT).unwrap();
        assert_eq!(drill.level & state::WORKING, 0);
    }

    #[test]
    fn with_drilling_off_a_drill_digs_nothing_takes_nothing_and_says_the_rule_forbids_it() {
        let battery = DRILL_AT + IVec3::X;
        let mut run = Run::new(drill_world(1));
        run.drilling = false;
        run.ticks(200);
        assert!(run.effects.dug.is_empty());
        assert_eq!(run.sim.status(DRILL_AT), Some(PowerStatus::ForbiddenByRule));
        assert_eq!(
            energy(&run.world, battery),
            props(BlockId::Battery).capacity
        );
        // the rule on again, it digs
        run.drilling = true;
        assert!(run_until(&mut run, 2000, |run| !run.effects.dug.is_empty()));
    }

    /// The bug caught: a regenerator that never shows it works, which the clients cannot hear
    /// (`client::world::power::sound`), or one that shows it works for a room that takes nothing.
    #[test]
    fn an_air_regenerator_shows_it_works_only_while_it_gets_power() {
        use super::super::regen::RegenRoom;
        let working =
            |run: &Run| run.world.get_block(IVec3::ZERO).unwrap().level & state::WORKING != 0;
        let room = |run: &mut Run, room: RegenRoom| {
            room.mark(run.world.power_cell_mut(IVec3::ZERO).unwrap());
        };
        let mut world = world();
        put(&mut world, IVec3::ZERO, BlockId::AirRegenerator);
        put(&mut world, IVec3::X, BlockId::Battery);
        set_energy(&mut world, IVec3::X, props(BlockId::Battery).capacity);
        let mut run = Run::new(world);

        run.ticks(LIVE_HOLD_TICKS);
        assert!(!working(&run), "no sealed room, it takes nothing");
        room(&mut run, RegenRoom::Takes);
        run.ticks(1);
        assert_eq!(run.sim.status(IVec3::ZERO), Some(PowerStatus::Working));
        assert!(working(&run), "at once");
        // the room full, it takes nothing and goes out, by the rule of the cables
        room(&mut run, RegenRoom::Full);
        run.ticks(LIVE_HOLD_TICKS + LIVE_OFF_TICKS);
        assert!(!working(&run));
    }

    #[test]
    fn a_broken_drill_is_reported_gone() {
        let mut run = Run::new(drill_world(1));
        run.ticks(2);
        assert!(run.effects.drills_gone.is_empty());
        run.world.remove_block(DRILL_AT);
        run.ticks(1);
        assert_eq!(run.effects.drills_gone, [DRILL_AT]);
    }

    fn live(world: &ChunkMap, pos: IVec3) -> bool {
        world.get_block(pos).unwrap().level & state::LIVE != 0
    }

    #[test]
    fn a_cable_is_live_while_its_network_moves_energy_and_goes_off_after_a_while() {
        let mut run = Run::new(generator_and_battery(8));
        assert!(!live(&run.world, IVec3::X));
        run.ticks(1);
        assert!(live(&run.world, IVec3::X), "at once");

        // the battery full, nothing moves
        let capacity = props(BlockId::Battery).capacity;
        set_energy(&mut run.world, BATTERY, capacity);
        run.ticks(LIVE_OFF_TICKS + 1);
        assert!(run.tick < LIVE_HOLD_TICKS);
        assert!(live(&run.world, IVec3::X), "held since it went live");
        run.ticks(LIVE_HOLD_TICKS + 1 - run.tick);
        assert!(!live(&run.world, IVec3::X), "out");

        // energy moves again, for long
        set_energy(&mut run.world, BATTERY, 0);
        run.ticks(LIVE_HOLD_TICKS);
        assert!(live(&run.world, IVec3::X));
        // a short stop does not put it out, a longer one does
        set_energy(&mut run.world, BATTERY, capacity);
        run.ticks(LIVE_OFF_TICKS - 1);
        assert!(live(&run.world, IVec3::X));
        run.ticks(1);
        assert!(!live(&run.world, IVec3::X));
    }

    #[test]
    fn a_battery_shows_more_bars_as_it_fills_and_does_not_flicker_at_a_boundary() {
        let capacity = props(BlockId::Battery).capacity;
        let step = capacity / 1000;
        let margin = capacity * BAR_MARGIN_PERMILLE / 1000;
        // filling, then emptying
        let mut shown = 0;
        let mut rises = Vec::new();
        for e in (0..=capacity).step_by(step as usize) {
            let bars = battery_bars(e, capacity, shown);
            assert!(bars >= shown);
            if bars > shown {
                rises.push(e);
            }
            shown = bars;
        }
        assert_eq!(shown, MAX_BARS);
        assert_eq!(rises.len(), usize::from(MAX_BARS));
        for e in (0..=capacity).rev().step_by(step as usize) {
            let bars = battery_bars(e, capacity, shown);
            assert!(bars <= shown);
            shown = bars;
        }
        assert_eq!(shown, 0);
        // just past a rise, the energy may fall back by less than two margins and the bar stays
        for (bars, &rise) in (1..).zip(&rises) {
            for e in [rise, rise - margin, rise - 2 * margin + step] {
                assert_eq!(battery_bars(e, capacity, bars), bars, "{e}");
            }
            // and just under it, it may rise by as much and stay under
            for e in [rise - step, rise - margin] {
                assert_eq!(battery_bars(e, capacity, bars - 1), bars - 1, "{e}");
            }
        }

        // the block shows them
        let mut run = Run::new(generator_and_battery(0));
        run.ticks(1);
        assert_eq!(run.world.get_block(BATTERY).unwrap().level & state::BARS, 0);
        set_energy(&mut run.world, BATTERY, capacity);
        run.ticks(1);
        assert_eq!(
            run.world.get_block(BATTERY).unwrap().level & state::BARS,
            MAX_BARS
        );
    }

    #[test]
    fn a_broken_battery_loses_its_charge_and_a_new_one_starts_empty() {
        let mut run = Run::new(generator_and_battery(8));
        run.ticks(20);
        assert!(energy(&run.world, BATTERY) > 0);

        run.world.remove_block(BATTERY);
        run.ticks(20);
        assert_eq!(run.world.power_cell(BATTERY), None, "no cell comes back");
        assert_eq!(run.sim.status(BATTERY), None);
        assert_eq!(run.sim.status(IVec3::ZERO), Some(PowerStatus::Idle));

        put(&mut run.world, BATTERY, BlockId::Battery);
        assert_eq!(energy(&run.world, BATTERY), 0, "a new one starts empty");
        run.ticks(1);
        let rate = props(BlockId::Battery).rate;
        assert!(energy(&run.world, BATTERY) <= rate, "charged one tick only");
    }

    #[test]
    fn a_device_without_a_cell_gets_one() {
        let mut world = generator_and_battery(8);
        world.remove_block(BATTERY);
        // as a command or a saved map places it
        world.set_block(
            BATTERY,
            BlockData::new(BlockId::Battery, BlockDirection::Front),
        );
        assert_eq!(world.power_cell(BATTERY), None);
        let mut run = Run::new(world);
        run.ticks(2);
        assert!(energy(&run.world, BATTERY) > 0);
    }

    #[test]
    fn a_lone_device_says_it_is_not_connected() {
        let mut world = world();
        put(&mut world, IVec3::ZERO, BlockId::CombustionGenerator);
        world.furnace_mut(IVec3::ZERO).unwrap().fuel = Some(stack(ItemId::Coal, 1));
        put(&mut world, IVec3::new(4, 0, 0), BlockId::Battery);
        let mut run = Run::new(world);
        run.ticks(5);
        assert_eq!(run.sim.status(IVec3::ZERO), Some(PowerStatus::NotConnected));
        assert_eq!(
            run.sim.status(IVec3::new(4, 0, 0)),
            Some(PowerStatus::NotConnected)
        );
        let furnace = furnace(&run.world, IVec3::ZERO);
        assert_eq!(furnace.fuel.map(|s| s.nb), Some(1), "it burns nothing");
        assert_eq!(furnace.burn_left, 0);
    }

    /// What the multimeter reads at `pos`.
    fn reading(run: &Run, pos: IVec3) -> PowerReading {
        run.sim.reading(&run.world, pos).expect("a reading")
    }

    /// What was made and given by the batteries is what was delivered, charged and lost, but
    /// for the rounding down of each average, by less than a millijoule a tick.
    fn assert_adds_up(net: &NetReading) {
        let given = net.made + net.discharged;
        let taken = net.delivered + net.charged + net.lost;
        assert!(
            given.abs_diff(taken) < 3,
            "{given} against {taken}: {net:?}"
        );
    }

    #[test]
    fn a_reading_adds_up_its_network() {
        // a generator charging a battery and running an induction furnace under its cable
        let mut world = generator_and_battery(8);
        let induction = IVec3::new(1, -1, 0);
        put(&mut world, induction, BlockId::InductionFurnace);
        world.furnace_mut(induction).unwrap().input = Some(stack(ItemId::Sand, 64));
        let mut run = Run::new(world);
        let second = READING_TICKS as u64;
        run.ticks(2 * second);

        let cable = reading(&run, IVec3::X);
        let net = cable.net.clone().expect("in a network");
        assert_adds_up(&net);
        assert!(
            net.made > 0 && net.delivered > 0 && net.charged > 0,
            "{net:?}"
        );
        assert_eq!(net.discharged, 0);
        assert_eq!(net.satisfaction, 1000);
        let nodes = run
            .sim
            .net(run.sim.net_of(IVec3::X).unwrap())
            .unwrap()
            .nodes
            .len();
        assert_eq!(
            (net.producers + net.storages + net.consumers + net.conductors) as usize,
            nodes
        );
        assert_eq!(cable.device.status, PowerStatus::Working, "a live cable");
        // the generator gives, the battery and the furnace take, the cable carries
        assert!(reading(&run, IVec3::ZERO).device.rate > 0);
        assert!(reading(&run, BATTERY).device.rate < 0);
        assert!(reading(&run, induction).device.rate < 0);
        assert_eq!(cable.device.rate, 0);
        // the network holds what its battery does
        let battery = reading(&run, BATTERY);
        assert_eq!(battery.device.stored, energy(&run.world, BATTERY));
        assert_eq!(battery.device.capacity, props(BlockId::Battery).capacity);
        assert_eq!(net.stored, battery.device.stored);
        assert_eq!(net.capacity, battery.device.capacity);
        assert_eq!(battery.device.status, PowerStatus::Charging);

        // the generator out, the battery runs the furnace
        let fire = run.world.furnace_mut(IVec3::ZERO).unwrap();
        fire.fuel = None;
        fire.burn_left = 0;
        run.world.power_cell_mut(IVec3::ZERO).unwrap().work = 0;
        run.ticks(second);
        let net = reading(&run, IVec3::X).net.unwrap();
        assert_adds_up(&net);
        assert_eq!(net.made, 0);
        assert!(net.discharged > 0, "{net:?}");
        assert!(reading(&run, BATTERY).device.rate > 0, "it gives");
        assert_eq!(
            reading(&run, IVec3::ZERO).device.status,
            PowerStatus::NoFuel
        );
    }

    #[test]
    fn a_reading_of_a_starved_network_says_so() {
        let generator = props(BlockId::CombustionGenerator).rate;
        let induction = props(BlockId::InductionFurnace).rate;
        // more furnaces than one generator runs, under its cable
        let furnaces = (generator / induction + 1) as i32;
        let mut world = world();
        put(
            &mut world,
            IVec3::new(0, 1, 0),
            BlockId::CombustionGenerator,
        );
        world.furnace_mut(IVec3::new(0, 1, 0)).unwrap().fuel = Some(stack(ItemId::Coal, 64));
        for x in 0..furnaces {
            put(&mut world, IVec3::new(x, 0, 0), BlockId::PowerCable);
            let at = IVec3::new(x, -1, 0);
            put(&mut world, at, BlockId::InductionFurnace);
            world.furnace_mut(at).unwrap().input = Some(stack(ItemId::Sand, 64));
        }
        let mut run = Run::new(world);
        run.ticks(READING_TICKS as u64);

        let furnace = reading(&run, IVec3::new(0, -1, 0));
        assert_eq!(furnace.device.status, PowerStatus::Starved);
        let net = furnace.net.unwrap();
        assert!(net.satisfaction > 0 && net.satisfaction < 1000, "{net:?}");
        assert!(net.delivered < net.asked);
        assert_adds_up(&net);
    }

    #[test]
    fn nothing_is_read_where_no_device_stands() {
        let mut world = generator_and_battery(8);
        world.set_block(
            IVec3::new(0, 2, 0),
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let mut run = Run::new(world);
        run.ticks(5);
        assert_eq!(
            run.sim.reading(&run.world, IVec3::new(0, 1, 0)),
            None,
            "air"
        );
        assert_eq!(
            run.sim.reading(&run.world, IVec3::new(0, 2, 0)),
            None,
            "stone"
        );
        assert_eq!(
            run.sim.reading(&run.world, IVec3::new(0, 1000, 0)),
            None,
            "unloaded"
        );
        assert!(run.sim.reading(&run.world, IVec3::X).is_some());
    }

    #[test]
    fn an_open_breaker_is_read_open_and_in_no_network() {
        let mut world = generator_and_battery(8);
        let breaker = IVec3::X;
        world.set_block(
            breaker,
            BlockData {
                level: state::MANUAL_OPEN,
                ..BlockData::new(BlockId::Breaker, BlockDirection::Front)
            },
        );
        let mut run = Run::new(world);
        run.ticks(5);
        let read = reading(&run, breaker);
        assert_eq!(read.device.kind, PowerKind::Breaker);
        assert_eq!(read.device.status, PowerStatus::Open);
        assert_eq!(read.net, None);
    }

    #[test]
    fn another_input_in_an_induction_furnace_starts_from_nothing() {
        let sand_makes = smelting_result(ItemId::Sand).unwrap();
        let other = ItemId::all()
            .find(|&item| smelting_result(item).is_some_and(|made| made != sand_makes))
            .expect("two inputs that smelt into two things");
        let mut world = generator_and_battery(8);
        world.remove_block(BATTERY);
        put(&mut world, BATTERY, BlockId::InductionFurnace);
        world.furnace_mut(BATTERY).unwrap().input = Some(stack(other, 4));
        let mut run = Run::new(world);
        // most of an item cooked
        let most = INDUCTION_COOK_TICKS * 9 / 10;
        for _ in 0..10 * u64::from(INDUCTION_COOK_TICKS) {
            if furnace(&run.world, BATTERY).cook >= most {
                break;
            }
            run.ticks(1);
        }
        assert!(furnace(&run.world, BATTERY).cook >= most);
        assert_eq!(furnace(&run.world, BATTERY).output, None);

        // swapped for sand in the dialog, which starts the cook again (`lend_furnace`)
        let swapped = run.world.furnace_mut(BATTERY).unwrap();
        swapped.input = Some(stack(ItemId::Sand, 4));
        swapped.cook = 0;
        // the sand takes the whole cost of an item, at full power at most
        let induction = props(BlockId::InductionFurnace);
        let whole = induction.cost.div_ceil(induction.rate);
        run.ticks(whole - 1);
        assert_eq!(
            furnace(&run.world, BATTERY).output,
            None,
            "made of what the other input had cooked"
        );
        for _ in 0..10 * whole {
            if furnace(&run.world, BATTERY).output.is_some() {
                break;
            }
            run.ticks(1);
        }
        let made = furnace(&run.world, BATTERY).output.map(|s| s.item_id);
        assert_eq!(made, Some(sand_makes));
    }

    #[test]
    fn a_generator_placed_without_its_furnace_gets_one_and_burns() {
        let mut world = generator_and_battery(0);
        world.remove_block(IVec3::ZERO);
        // as a command, a saved map or a mod places it: the block alone
        world.set_block(
            IVec3::ZERO,
            BlockData::new(BlockId::CombustionGenerator, BlockDirection::Front),
        );
        assert_eq!(world.furnace(IVec3::ZERO), None);
        let mut run = Run::new(world);
        run.ticks(1);
        let fire = run
            .world
            .furnace_mut(IVec3::ZERO)
            .expect("a fuel slot to fill");
        fire.fuel = Some(stack(ItemId::Coal, 1));
        run.ticks(10);
        assert!(energy(&run.world, BATTERY) > 0);
    }

    #[test]
    fn an_induction_furnace_whose_network_grows_too_big_goes_out() {
        let cap = 20;
        let mut world = generator_and_battery(8);
        world.remove_block(BATTERY);
        put(&mut world, BATTERY, BlockId::InductionFurnace);
        world.furnace_mut(BATTERY).unwrap().input = Some(stack(ItemId::Sand, 64));
        let mut run = Run::with_sim(world, PowerSim::with_cap(cap));
        run.ticks(5);
        assert_eq!(
            run.world.get_block(BATTERY).unwrap().id,
            BlockId::LitInductionFurnace
        );
        assert!(furnace(&run.world, BATTERY).burn_left > 0);

        // a line of cables past the cap joins its network
        for x in 1..=2 * cap as i32 {
            put(&mut run.world, BATTERY + IVec3::X * x, BlockId::PowerCable);
        }
        run.ticks(5);
        assert_eq!(run.sim.status(BATTERY), Some(PowerStatus::NetworkTooBig));
        assert_eq!(
            run.world.get_block(BATTERY).unwrap().id,
            BlockId::InductionFurnace
        );
        assert_eq!(furnace(&run.world, BATTERY).burn_left, 0, "no power shown");
    }

    #[test]
    fn a_flickering_flow_puts_the_cables_out_at_most_once_a_hold() {
        let mut run = Run::new(generator_and_battery(64));
        let capacity = props(BlockId::Battery).capacity;
        // energy moves for a tick, then not for as long as cables stay live without it
        let period = LIVE_OFF_TICKS + 1;
        let mut shown = live(&run.world, IVec3::X);
        // each change, and whether it put them live
        let mut flips = Vec::new();
        for t in 0..5 * LIVE_HOLD_TICKS {
            let room = if t % period == 0 { capacity } else { 0 };
            set_energy(&mut run.world, BATTERY, capacity - room);
            run.ticks(1);
            if live(&run.world, IVec3::X) != shown {
                shown = !shown;
                flips.push((run.tick, shown));
            }
        }
        let outs = flips.iter().filter(|&&(_, on)| !on).count();
        assert!(outs > 1, "{flips:?}");
        // out no sooner than a hold after they last went live
        for pair in flips.windows(2) {
            let ((went, _), (out, on)) = (pair[0], pair[1]);
            if !on {
                assert!(out - went >= LIVE_HOLD_TICKS, "{flips:?}");
            }
        }
    }

    #[test]
    fn a_network_whose_flow_restarts_lights_its_cables_at_once() {
        let mut run = Run::new(generator_and_battery(64));
        let capacity = props(BlockId::Battery).capacity;
        run.ticks(1);
        assert!(live(&run.world, IVec3::X));
        // nothing moves until the cables are out
        set_energy(&mut run.world, BATTERY, capacity);
        run.ticks(LIVE_HOLD_TICKS + LIVE_OFF_TICKS);
        assert!(!live(&run.world, IVec3::X));
        // and it moves again a tick after
        set_energy(&mut run.world, BATTERY, 0);
        run.ticks(1);
        assert!(live(&run.world, IVec3::X), "at once");
    }

    #[test]
    fn a_device_whose_chunk_is_gone_takes_no_part_before_its_network_is_rebuilt() {
        // the generator in the chunk at x = -1, the battery in the chunk at x = 0
        let mut world = generator_and_battery(8);
        world.remove_block(IVec3::ZERO);
        world.remove_block(IVec3::X);
        put(&mut world, IVec3::NEG_X, BlockId::CombustionGenerator);
        world.furnace_mut(IVec3::NEG_X).unwrap().fuel = Some(stack(ItemId::Coal, 8));
        put(&mut world, IVec3::ZERO, BlockId::PowerCable);
        put(&mut world, IVec3::X, BlockId::PowerCable);
        let mut run = Run::new(world);
        run.ticks(5);
        let charged = energy(&run.world, BATTERY);
        assert!(charged > 0);

        // gone before the sim checks: nothing is read or written there, nothing flows
        run.world.remove_chunk(IVec3::new(-1, 0, 0));
        run.ticks(5);
        assert_eq!(energy(&run.world, BATTERY), charged);
        assert_eq!(run.world.power_cell(IVec3::NEG_X), None);
    }

    /// The height at which a turbine gets the whole wind.
    const HIGH: i32 = crate::world::SEA_LEVEL + super::super::world::WIND_FULL_HEIGHT;

    /// An empty world whose chunks span the blocks -16..48 along x, from under the sea's height
    /// to above `HIGH`, and -16..32 along z.
    fn tall_world() -> ChunkMap {
        ChunkMap::with_loaded_region(
            IVec3::new(-16, crate::world::SEA_LEVEL - 16, -16),
            IVec3::new(47, HIGH + 15, 31),
        )
    }

    fn put_facing(world: &mut ChunkMap, pos: IVec3, id: BlockId, direction: BlockDirection) {
        world.set_block(pos, BlockData::new(id, direction));
    }

    fn falling_water(world: &mut ChunkMap, pos: IVec3) {
        let water = BlockData {
            level: crate::world::liquid::FALLING_LEVEL,
            ..BlockData::new(BlockId::Water, BlockDirection::Front)
        };
        world.set_block(pos, water);
    }

    #[test]
    fn a_free_producer_says_why_it_makes_nothing() {
        use super::super::world::ROTOR_RADIUS;
        let mut world = tall_world();
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        // each with a battery of its own, under it or behind it
        let panel = IVec3::new(0, HIGH, 0);
        let roofed = IVec3::new(4, HIGH, 0);
        world.set_block(roofed + IVec3::Y * 3, stone);
        let turbine = IVec3::new(10, HIGH, 0);
        let blocked = IVec3::new(24, HIGH, 0);
        let low = IVec3::new(36, crate::world::SEA_LEVEL, 0);
        for pos in [panel, roofed] {
            put(&mut world, pos, BlockId::SolarPanel);
        }
        let north = BlockDirection::Front;
        for pos in [turbine, blocked, low] {
            put_facing(&mut world, pos, BlockId::WindTurbine, north);
        }
        // a block at the tip of a blade
        world.set_block(blocked + north.offset() + IVec3::Y * ROTOR_RADIUS, stone);
        let mut under = vec![panel, roofed, turbine, blocked, low];
        // the wheels' batteries behind them, out of their water
        let dry = IVec3::new(40, HIGH, 0);
        let wet = IVec3::new(44, HIGH, 0);
        for pos in [dry, wet] {
            put_facing(&mut world, pos, BlockId::WaterWheel, north);
            put(&mut world, pos - north.offset(), BlockId::Battery);
        }
        for pos in &under {
            put(&mut world, *pos - IVec3::Y, BlockId::Battery);
        }
        for x in -1..=1 {
            for y in -1..=1 {
                if (x, y) != (0, 0) {
                    falling_water(&mut world, wet + IVec3::new(x, y, 0));
                }
            }
        }
        let battery_of = |pos: IVec3| {
            if pos == dry || pos == wet {
                pos - north.offset()
            } else {
                pos - IVec3::Y
            }
        };
        under.extend([dry, wet]);

        let mut run = Run::new(world);
        run.ticks(20);
        let status = |run: &Run, pos| run.sim.status(pos);
        for (pos, why) in [
            (roofed, PowerStatus::NoSky),
            (blocked, PowerStatus::Blocked),
            (low, PowerStatus::NoWind),
            (dry, PowerStatus::NoWater),
        ] {
            assert_eq!(status(&run, pos), Some(why), "{pos}");
            assert_eq!(energy(&run.world, battery_of(pos)), 0, "{why:?}");
            assert_eq!(reading(&run, pos).device.rate, 0, "{why:?}");
        }
        for pos in [panel, turbine, wet] {
            assert_eq!(status(&run, pos), Some(PowerStatus::Working), "{pos}");
            assert!(energy(&run.world, battery_of(pos)) > 0, "{pos}");
        }

        // at night
        run.daylight = 0;
        let charged = energy(&run.world, battery_of(panel));
        run.ticks(5);
        assert_eq!(status(&run, panel), Some(PowerStatus::Night));
        assert_eq!(energy(&run.world, battery_of(panel)), charged);
        assert_eq!(status(&run, roofed), Some(PowerStatus::NoSky));
    }

    /// What a panel on a battery charges it with in a second, a few ticks in, in `world` at
    /// `daylight` in `weather`; and what the panel says.
    fn panel_gain(world: ChunkMap, daylight: u8, weather: WeatherKind) -> (u64, PowerStatus) {
        let mut world = world;
        put(&mut world, IVec3::Y, BlockId::SolarPanel);
        put(&mut world, IVec3::ZERO, BlockId::Battery);
        let mut run = Run::new(world);
        (run.daylight, run.weather) = (daylight, weather);
        run.ticks(5);
        let before = energy(&run.world, IVec3::ZERO);
        run.ticks(READING_TICKS as u64);
        let gain = energy(&run.world, IVec3::ZERO) - before;
        (gain, run.sim.status(IVec3::Y).unwrap())
    }

    /// `docs/rfcs/electricity-aboard.md`, A5: a base above the vault has no night nor weather.
    #[test]
    fn a_panel_in_the_void_gives_twice_its_noon_power_at_night_in_a_storm() {
        use super::super::world::VOID_SUN_FACTOR;
        let (noon, _) = panel_gain(world(), signal::MAX_POWER, WeatherKind::Clear);
        assert!(noon > 0);
        let mut void = world();
        // the Void from the floor of the world up
        void.set_vault(crate::world::Vault::new(-16, 0));
        let (in_the_void, status) = panel_gain(void, 0, WeatherKind::Thunder);
        assert!(
            (in_the_void as f32 - noon as f32 * VOID_SUN_FACTOR).abs() <= READING_TICKS as f32,
            "{in_the_void} in the Void against {noon} at noon on the ground"
        );
        assert_eq!(status, PowerStatus::Working, "no night there");
        // under the vault, the night is the night
        let mut vaulted = world();
        vaulted.set_vault(crate::world::Vault::new(100, 200));
        assert_eq!(panel_gain(vaulted, 0, WeatherKind::Clear).0, 0);
    }

    #[test]
    fn a_roof_or_a_block_in_a_rotor_is_seen_within_its_cadence() {
        use super::super::world::{ROTOR_CHECK_TICKS, SKY_REFRESH_TICKS};
        let mut world = tall_world();
        let panel = IVec3::new(0, HIGH, 0);
        put(&mut world, panel, BlockId::SolarPanel);
        put(&mut world, panel - IVec3::Y, BlockId::Battery);
        let turbine = IVec3::new(20, HIGH, 0);
        let north = BlockDirection::Front;
        put_facing(&mut world, turbine, BlockId::WindTurbine, north);
        put(&mut world, turbine - IVec3::Y, BlockId::Battery);
        let mut run = Run::new(world);
        run.ticks(2);
        assert_eq!(run.sim.status(panel), Some(PowerStatus::Working));
        assert_eq!(run.sim.status(turbine), Some(PowerStatus::Working));

        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        run.world.set_block(panel + IVec3::Y * 2, stone);
        run.world.set_block(turbine + north.offset(), stone);
        run.ticks(ROTOR_CHECK_TICKS);
        assert_eq!(run.sim.status(turbine), Some(PowerStatus::Blocked));
        run.ticks(SKY_REFRESH_TICKS);
        assert_eq!(run.sim.status(panel), Some(PowerStatus::NoSky));

        // and taken away, they work again
        run.world.remove_block(panel + IVec3::Y * 2);
        run.world.remove_block(turbine + north.offset());
        run.ticks(SKY_REFRESH_TICKS.max(ROTOR_CHECK_TICKS));
        assert_eq!(run.sim.status(panel), Some(PowerStatus::Working));
        assert_eq!(run.sim.status(turbine), Some(PowerStatus::Working));
    }

    /// The turbines of a farm flooded together do not all look at their rotors again on the
    /// same tick, then each looks again at its cadence.
    #[test]
    fn producers_flooded_together_look_around_again_on_ticks_of_their_own() {
        use super::super::world::ROTOR_CHECK_TICKS;
        let mut world = tall_world();
        let north = BlockDirection::Front;
        let farm: Vec<IVec3> = (0..8).map(|i| IVec3::new(i * 6, HIGH, 0)).collect();
        for &at in &farm {
            put_facing(&mut world, at, BlockId::WindTurbine, north);
        }
        let mut devices = HashMap::new();
        let tick = 1000;
        let until = |devices: &HashMap<IVec3, DeviceState>, at: IVec3| {
            devices[&at].seen.expect("it looked").1
        };
        for &at in &farm {
            let block = *world.get_block(at).unwrap();
            surroundings(
                &world,
                &mut devices,
                at,
                &block,
                PowerKind::Wind,
                tick,
                None,
            );
            let next = until(&devices, at);
            assert!((tick + 1..=tick + ROTOR_CHECK_TICKS).contains(&next));
        }
        let first: std::collections::HashSet<u64> =
            farm.iter().map(|&at| until(&devices, at)).collect();
        assert!(first.len() > 1, "they all look again on one tick");
        for &at in &farm {
            let block = *world.get_block(at).unwrap();
            let next = until(&devices, at);
            surroundings(
                &world,
                &mut devices,
                at,
                &block,
                PowerKind::Wind,
                next,
                None,
            );
            assert_eq!(until(&devices, at), next + ROTOR_CHECK_TICKS);
        }
    }

    #[test]
    fn a_rod_says_whether_it_may_take_a_strike_and_glows_after_one() {
        use crate::world::power::HOT_ROD_TICKS;
        let mut world = world();
        let (open, roofed) = (IVec3::ZERO, IVec3::new(10, 0, 0));
        for rod in [open, roofed] {
            put(&mut world, rod, BlockId::LightningRod);
            put(&mut world, rod + IVec3::X, BlockId::Battery);
        }
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        world.set_block(roofed + IVec3::Y * 2, stone);
        let mut run = Run::new(world);
        run.ticks(2);
        assert_eq!(run.sim.status(open), Some(PowerStatus::Idle));
        assert_eq!(run.sim.status(roofed), Some(PowerStatus::NoSky));

        assert!(run.sim.strike(&mut run.world, open) > 0);
        run.ticks(1);
        assert_eq!(run.sim.status(open), Some(PowerStatus::Working));
        run.ticks(u64::from(HOT_ROD_TICKS));
        assert_eq!(run.world.get_block(open).unwrap().id, BlockId::LightningRod);
        assert_eq!(run.sim.status(open), Some(PowerStatus::Idle));
    }

    /// No weather comes through a veil: a rod under one, though near the strike, takes none,
    /// and the next nearest does.
    #[test]
    fn a_rod_under_a_veil_takes_no_strike_and_the_next_nearest_does() {
        use crate::world::{SkyWell, Veil};
        use bevy::math::IVec2;
        let mut world = world();
        let (veiled, open) = (IVec3::ZERO, IVec3::new(20, 0, 0));
        for rod in [veiled, open] {
            put(&mut world, rod, BlockId::LightningRod);
            put(&mut world, rod + IVec3::Z, BlockId::Battery);
        }
        let mut run = Run::new(world);
        run.ticks(1);
        // a well about the near rod, the top of its clouds above it
        let well = SkyWell {
            min: IVec2::splat(-8),
            size: IVec2::splat(2),
            surfaces: vec![-10; 4],
            veil: Some(Veil {
                top: 8,
                bottom: 0,
                flock: 0,
            }),
            zones: Vec::new(),
        };
        assert!(crate::world::under_a_veil(
            std::slice::from_ref(&well),
            veiled
        ));
        let at = veiled + IVec3::new(2, 0, 2);
        let reach = 64.0;
        assert_eq!(
            run.sim.nearest_rod(&run.world, at, reach, &[]),
            Some(veiled)
        );
        assert_eq!(
            run.sim.nearest_rod(&run.world, at, reach, &[well]),
            Some(open)
        );
    }

    #[test]
    fn a_strike_fills_the_batteries_of_its_network_in_proportion_to_their_room() {
        let rod = IVec3::ZERO;
        let (empty, half) = (IVec3::X, IVec3::NEG_X);
        let mut world = world();
        put(&mut world, rod, BlockId::LightningRod);
        put(&mut world, empty, BlockId::Battery);
        put(&mut world, half, BlockId::Battery);
        let capacity = props(BlockId::Battery).capacity;
        set_energy(&mut world, half, capacity / 2);
        let mut run = Run::new(world);
        run.ticks(1);

        let stored = run.sim.strike(&mut run.world, rod);
        let strike = props(BlockId::LightningRod).capacity;
        let room = capacity + capacity / 2;
        assert_eq!(stored, strike.min(room), "all it can, the rest lost");
        let (to_empty, to_half) = (
            energy(&run.world, empty),
            energy(&run.world, half) - capacity / 2,
        );
        assert_eq!(to_empty + to_half, stored, "no millijoule made or lost");
        // in proportion to their room, to a millijoule
        let (a, b) = (u128::from(to_empty), u128::from(to_half));
        let (room_a, room_b) = (u128::from(capacity), u128::from(capacity / 2));
        assert!((a * room_b).abs_diff(b * room_a) <= room_a.max(room_b));
        assert!(energy(&run.world, empty) <= capacity);
        // the gauges beside them read them again
        run.ticks(1);
        assert!(run.effects.gauges.contains(&empty));
    }

    /// The bug caught: a device of vehicles in the world (an electric motor, an ion thruster, a
    /// ship plug) that says it idles or is not connected, as if something it could do waited,
    /// or that moves energy, a plug's buffer full given away included.
    #[test]
    fn every_device_of_vehicles_says_so_in_the_world_and_moves_nothing() {
        let vehicles_only: Vec<BlockId> = BlockId::ENGINE
            .into_iter()
            .filter(|id| id.power().is_some_and(|kind| !kind.works_in_world()))
            .collect();
        assert!(vehicles_only.contains(&BlockId::ElectricMotor));
        let half = props(BlockId::Battery).capacity / 2;
        let alone = IVec3::new(8, 0, 0);
        for id in vehicles_only {
            // beside a battery half full, which neither charges nor gives, and alone, what it
            // holds full
            let mut world = world();
            put(&mut world, IVec3::ZERO, id);
            put(&mut world, IVec3::X, BlockId::Battery);
            set_energy(&mut world, IVec3::X, half);
            put(&mut world, alone, id);
            let held = props(id).capacity;
            for at in [IVec3::ZERO, alone] {
                if id.holds_power_cell() {
                    set_energy(&mut world, at, held);
                }
            }
            let mut run = Run::new(world);
            run.ticks(20);
            for at in [IVec3::ZERO, alone] {
                let status = run.sim.status(at);
                assert_eq!(status, Some(PowerStatus::OnlyOnVehicles), "{id:?} at {at}");
                if id.holds_power_cell() {
                    assert_eq!(energy(&run.world, at), held, "{id:?} at {at}");
                }
            }
            assert_eq!(energy(&run.world, IVec3::X), half, "{id:?}");
        }
    }
}
