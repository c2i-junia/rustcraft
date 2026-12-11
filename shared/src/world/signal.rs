//! The signal: copper wires that carry a power from 0 to 15, the sources that give it (a lever,
//! the buttons, a pressure plate, a daylight sensor), the components it goes through (a relay, an
//! inverter, a gauge) and what it moves (a lamp, the rams, an ejector, and the doors, trapdoors
//! and fence gates of the palette).
//!
//! The state of each block is in the block itself, in its `BlockData::level` (see `state`): it is
//! saved with its chunk and reaches the clients as any change of a block. Only the server
//! simulates the signal, with a `SignalSim`: a block that changes wakes the signal blocks around
//! it, which are evaluated in order from a queue, at most `MAX_SIGNAL_UPDATES` per tick; what is
//! left waits for the next tick. A relay, an inverter, a gauge, a ram and an ejector act after a
//! delay, as events kept by their tick.
//!
//! The rules, simpler than they could be:
//! - a wire takes the highest power around it, a wire beside it giving one less; it climbs a
//!   block up or down beside it, and gives its power to the components beside it and to the
//!   block it lies on;
//! - a source gives 15 (a daylight sensor its own level) to its six neighbours, and charges the
//!   block it is fixed on, as a relay, an inverter or a gauge charges the block it points to;
//! - a charged whole block gives that power to its neighbours, wires included; a block a wire
//!   lies on gives the wire's power to the components around it, but not to wires.
//!
//! `power_at` is what any block at a position receives: the powered rails and the logistics to
//! come read the signal through it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use bevy::math::{bounding::Aabb3d, IVec3, Vec3, Vec3A};

use super::liquid::{is_source, Liquid};
use super::{
    global_block_to_chunk_pos, to_global_pos, BlockData, BlockDirection, BlockHitbox, BlockId,
    BlockTransparency, ChunkMap, Form, ItemId, ItemStack,
};
use crate::DAY_DURATION_IN_TICKS;

/// The highest power: what a source gives, and a wire beside it carries.
pub const MAX_POWER: u8 = 15;
/// The most blocks a ram pushes.
pub const MAX_PUSHED: usize = 12;
/// The server ticks of a tick of the signal, the unit of the delays of the components.
pub const SIGNAL_TICK: u64 = 2;
/// The most blocks evaluated and events run in a tick of the server: the rest waits for the
/// next tick, so that a large machine, or a loop, never stalls the server.
pub const MAX_SIGNAL_UPDATES: usize = 4096;
/// How long a button stays pressed, in server ticks: one of wood longer than one of stone.
pub const WOODEN_BUTTON_TICKS: u64 = 30;
pub const STONE_BUTTON_TICKS: u64 = 20;
/// How long a plate stays pressed once nothing stands on it any more, in server ticks.
pub const PLATE_RELEASE_TICKS: u64 = 10;
/// How often the daylight sensors look at the sky, in server ticks.
pub const SENSOR_TICKS: u64 = 20;
/// The slots of an ejector, the first of its container.
pub const EJECTOR_SLOTS: usize = 9;

/// What a block of the signal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalKind {
    Wire,
    Lever,
    Button {
        wooden: bool,
    },
    PressurePlate,
    /// Gives the light of the day, or, inverted, the dark of the night.
    LightSensor {
        inverted: bool,
    },
    /// Gives 15 forward while the power behind it is on, after its delay of 1 to 4 ticks.
    Relay,
    /// Gives 15 forward while the power behind it is off.
    Inverter,
    /// Compares the power behind it, or how full the chest behind it is, with the highest at
    /// its sides: it gives the first if not lower, or, subtracting, the difference.
    Gauge,
    Lamp {
        lit: bool,
    },
    Ram {
        grappling: bool,
    },
    RamHead {
        grappling: bool,
    },
    Ejector,
    /// A rail (`crate::world::rails`): it falls without the block under it, and a powered one
    /// follows the signal it receives.
    Rail {
        powered: bool,
    },
    /// A funnel (`crate::world::logistics`): the signal stops it.
    Funnel,
    /// A conveyor: the signal stops it.
    Conveyor,
    /// A harvester: it reaps the ripe crops in front of it as an ejector throws.
    Harvester,
    /// A gravity crystal (`crate::world::crystals`), held on any face of a block: the signal
    /// puts it out.
    GravityCrystal {
        lit: bool,
    },
}

/// A block of the signal: its kind, the plain block it breaks and sounds like, and the item it
/// drops, none for the head of a ram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalBlock {
    pub kind: SignalKind,
    pub base: BlockId,
    pub item: Option<ItemId>,
}

/// The meaning of the bits of `BlockData::level` for each kind of block.
pub mod state {
    /// A lever on, a button or a plate pressed; a door, a trapdoor or a gate powered.
    pub const ON: u8 = 1;
    /// A door hinged on its right, which swings open onto its right side: the other door of a
    /// double door (`palette::double_door_partner`).
    pub const HINGE_RIGHT: u8 = 2;
    /// A lever or a button fixed on a wall, toward its direction, rather than on the floor.
    pub const ON_WALL: u8 = 2;
    /// Where a ram, its head or an ejector faces when it does not face its horizontal
    /// direction: up or down. A gravity crystal faces the block holding it.
    pub const VERTICAL: u8 = 3;
    pub const UP: u8 = 1;
    pub const DOWN: u8 = 2;
    /// A ram whose head is out.
    pub const EXTENDED: u8 = 4;
    /// An ejector or a harvester that has acted for the power it receives.
    pub const TRIGGERED: u8 = 4;
    /// A funnel or a conveyor the signal stops.
    pub const LOCKED: u8 = 4;
    /// A relay or an inverter that gives its power.
    pub const OUTPUT: u8 = 4;
    /// The delay of a relay, minus one.
    pub const DELAY: u8 = 3;
    /// The power a gauge gives, in its low four bits, and its mode.
    pub const GAUGE_POWER: u8 = 15;
    pub const SUBTRACT: u8 = 16;
}

/// The box from `a` to `b`, in sixteenths of a block.
const fn sixteenths(a: [f32; 3], b: [f32; 3]) -> Aabb3d {
    Aabb3d {
        min: Vec3A::new(a[0] / 16.0, a[1] / 16.0, a[2] / 16.0),
        max: Vec3A::new(b[0] / 16.0, b[1] / 16.0, b[2] / 16.0),
    }
}

/// The boxes of the blocks of the signal, turned to the front: what lies on a wall lies against
/// the front of its cell, toward -Z, as a vine.
pub const WIRE: Aabb3d = sixteenths([0.0, 0.0, 0.0], [16.0, 1.0, 16.0]);
pub const LEVER: Aabb3d = sixteenths([4.0, 0.0, 3.0], [12.0, 10.0, 13.0]);
pub const WALL_LEVER: Aabb3d = sixteenths([4.0, 3.0, 0.0], [12.0, 13.0, 10.0]);
pub const BUTTON: Aabb3d = sixteenths([5.0, 0.0, 6.0], [11.0, 2.0, 10.0]);
pub const WALL_BUTTON: Aabb3d = sixteenths([5.0, 6.0, 0.0], [11.0, 10.0, 2.0]);
pub const PLATE: Aabb3d = sixteenths([1.0, 0.0, 1.0], [15.0, 1.0, 15.0]);
pub const SENSOR: Aabb3d = sixteenths([0.0, 0.0, 0.0], [16.0, 6.0, 16.0]);
pub const DIODE: Aabb3d = sixteenths([0.0, 0.0, 0.0], [16.0, 2.0, 16.0]);

impl SignalKind {
    /// Whether it lies on a block, or for a lever or a button on a wall, and falls without it.
    pub fn needs_support(self) -> bool {
        matches!(
            self,
            Self::Wire
                | Self::Lever
                | Self::Button { .. }
                | Self::PressurePlate
                | Self::Relay
                | Self::Inverter
                | Self::Gauge
                | Self::Rail { .. }
                | Self::GravityCrystal { .. }
        )
    }

    /// Whether it is fixed on a wall when placed against the side of a block.
    pub fn goes_on_walls(self) -> bool {
        matches!(self, Self::Lever | Self::Button { .. })
    }

    /// Whether it is held by the block it is placed against, whatever face: the block it faces.
    pub fn goes_on_any_face(self) -> bool {
        matches!(self, Self::GravityCrystal { .. })
    }

    /// Whether a signal goes through it one way, from its back to its front.
    pub fn is_diode(self) -> bool {
        matches!(self, Self::Relay | Self::Inverter | Self::Gauge)
    }

    /// Whether it faces up or down as well as along the four horizontal directions.
    pub fn faces_six_ways(self) -> bool {
        matches!(
            self,
            Self::Ram { .. }
                | Self::RamHead { .. }
                | Self::Ejector
                | Self::Funnel
                | Self::GravityCrystal { .. }
        )
    }
}

impl BlockId {
    /// What the block is, if it is one of the signal.
    pub fn signal(self) -> Option<SignalBlock> {
        use SignalKind as K;
        let (kind, base, item) = match self {
            Self::CopperWire => (K::Wire, Self::CopperBlock, Some(ItemId::CopperWire)),
            Self::Lever => (K::Lever, Self::Cobblestone, Some(ItemId::Lever)),
            Self::WoodenButton => (
                K::Button { wooden: true },
                Self::OakPlanks,
                Some(ItemId::WoodenButton),
            ),
            Self::StoneButton => (
                K::Button { wooden: false },
                Self::Stone,
                Some(ItemId::StoneButton),
            ),
            Self::PressurePlate => (K::PressurePlate, Self::Stone, Some(ItemId::PressurePlate)),
            Self::LightSensor => (
                K::LightSensor { inverted: false },
                Self::OakPlanks,
                Some(ItemId::LightSensor),
            ),
            Self::InvertedLightSensor => (
                K::LightSensor { inverted: true },
                Self::OakPlanks,
                Some(ItemId::LightSensor),
            ),
            Self::Relay => (K::Relay, Self::Stone, Some(ItemId::Relay)),
            Self::Inverter => (K::Inverter, Self::Stone, Some(ItemId::Inverter)),
            Self::Gauge => (K::Gauge, Self::Stone, Some(ItemId::Gauge)),
            Self::SignalLamp => (
                K::Lamp { lit: false },
                Self::Glass,
                Some(ItemId::SignalLamp),
            ),
            Self::LitSignalLamp => (K::Lamp { lit: true }, Self::Glass, Some(ItemId::SignalLamp)),
            Self::Ram => (
                K::Ram { grappling: false },
                Self::Cobblestone,
                Some(ItemId::Ram),
            ),
            Self::GrapplingRam => (
                K::Ram { grappling: true },
                Self::Cobblestone,
                Some(ItemId::GrapplingRam),
            ),
            Self::RamHead => (K::RamHead { grappling: false }, Self::Cobblestone, None),
            Self::GrapplingRamHead => (K::RamHead { grappling: true }, Self::Cobblestone, None),
            Self::Ejector => (K::Ejector, Self::Cobblestone, Some(ItemId::Ejector)),
            Self::Rail => (
                K::Rail { powered: false },
                Self::IronBlock,
                Some(ItemId::Rail),
            ),
            Self::PoweredRail => (
                K::Rail { powered: true },
                Self::GoldBlock,
                Some(ItemId::PoweredRail),
            ),
            Self::Funnel => (K::Funnel, Self::IronBlock, Some(ItemId::Funnel)),
            Self::Conveyor => (K::Conveyor, Self::OakPlanks, Some(ItemId::Conveyor)),
            Self::Harvester => (K::Harvester, Self::Cobblestone, Some(ItemId::Harvester)),
            Self::GravityCrystal => (
                K::GravityCrystal { lit: true },
                Self::Glass,
                Some(ItemId::GravityCrystal),
            ),
            Self::GravityCrystalOut => (
                K::GravityCrystal { lit: false },
                Self::Glass,
                Some(ItemId::GravityCrystal),
            ),
            _ => return None,
        };
        Some(SignalBlock { kind, base, item })
    }

    pub fn signal_kind(self) -> Option<SignalKind> {
        self.signal().map(|signal| signal.kind)
    }

    /// Whether the signal acts on this block: a block of the signal, or a door, a trapdoor or a
    /// fence gate, which it opens and shuts.
    pub fn takes_signal(self) -> bool {
        self.signal().is_some() || self.form().is_some_and(Form::opens)
    }
}

/// The direction opposite to `direction`.
pub fn opposite(direction: BlockDirection) -> BlockDirection {
    match direction {
        BlockDirection::Front => BlockDirection::Back,
        BlockDirection::Right => BlockDirection::Left,
        BlockDirection::Back => BlockDirection::Front,
        BlockDirection::Left => BlockDirection::Right,
    }
}

/// The step toward the side a block faces: its front for a ram, its head or an ejector, which
/// may face up or down, the side it gives its power to for a relay, an inverter or a gauge.
pub fn facing(block: &BlockData) -> IVec3 {
    let six_ways = block
        .id
        .signal_kind()
        .is_some_and(SignalKind::faces_six_ways);
    match block.level & state::VERTICAL {
        state::UP if six_ways => IVec3::Y,
        state::DOWN if six_ways => IVec3::NEG_Y,
        _ => block.direction.offset(),
    }
}

/// The step from a block to the block that holds it, if it needs one.
pub fn support(block: &BlockData) -> Option<IVec3> {
    let kind = block.id.signal_kind().filter(|kind| kind.needs_support())?;
    Some(if kind.goes_on_any_face() {
        facing(block)
    } else if kind.goes_on_walls() && block.level & state::ON_WALL != 0 {
        block.direction.offset()
    } else {
        IVec3::NEG_Y
    })
}

/// Whether `block` holds a block of the signal on it: a whole block.
pub fn holds(block: Option<&BlockData>) -> bool {
    block.is_some_and(|block| matches!(block.get_hitbox(), BlockHitbox::FullBlock))
}

/// Whether a block passes the power of what charges it to its neighbours: a whole, solid block
/// that is not itself of the signal.
pub fn conducts(block: Option<&BlockData>) -> bool {
    block.is_some_and(|block| {
        block.id.signal().is_none()
            && block.id.get_visibility() == BlockTransparency::Solid
            && matches!(block.id.get_hitbox(), BlockHitbox::FullBlock)
    })
}

/// Whether a lever, a button or a plate is on.
fn is_on(block: &BlockData) -> bool {
    block.level & state::ON != 0
}

/// The power a diode gives forward.
fn diode_output(block: &BlockData) -> u8 {
    match block.id.signal_kind() {
        Some(SignalKind::Relay | SignalKind::Inverter) if block.level & state::OUTPUT != 0 => {
            MAX_POWER
        }
        Some(SignalKind::Gauge) => block.level & state::GAUGE_POWER,
        _ => 0,
    }
}

/// The power the block at `from` gives to its neighbour at `from + toward`. `to_wire` is for a
/// wire, which a block a wire lies on gives nothing to, and which takes the power of the wires
/// beside it itself.
fn power_from(world: &ChunkMap, from: IVec3, toward: IVec3, to_wire: bool) -> u8 {
    let Some(block) = world.get_block(from) else {
        return 0;
    };
    match block.id.signal_kind() {
        // beside it and below it, not above
        Some(SignalKind::Wire) if !to_wire && toward.y <= 0 => block.level,
        Some(SignalKind::Lever | SignalKind::Button { .. } | SignalKind::PressurePlate)
            if is_on(block) =>
        {
            MAX_POWER
        }
        Some(SignalKind::LightSensor { .. }) => block.level.min(MAX_POWER),
        Some(kind) if kind.is_diode() && facing(block) == toward => diode_output(block),
        Some(_) => 0,
        None if conducts(Some(block)) => charge(world, from, from + toward, to_wire),
        None => 0,
    }
}

/// The power that charges the whole block at `at`, given to its neighbour `receiver`: that of the
/// sources fixed on it, of the diodes that point into it, and, unless for a wire, of the wire
/// that lies on it.
fn charge(world: &ChunkMap, at: IVec3, receiver: IVec3, to_wire: bool) -> u8 {
    let mut best = 0;
    for step in SIDES {
        let next = at + step;
        if next == receiver {
            continue;
        }
        let Some(block) = world.get_block(next) else {
            continue;
        };
        let power = match block.id.signal_kind() {
            Some(SignalKind::Lever | SignalKind::Button { .. } | SignalKind::PressurePlate)
                if is_on(block) && support(block) == Some(-step) =>
            {
                MAX_POWER
            }
            Some(kind) if kind.is_diode() && facing(block) == -step => diode_output(block),
            Some(SignalKind::Wire) if !to_wire && step == IVec3::Y => block.level,
            _ => 0,
        };
        best = best.max(power);
    }
    best
}

/// The six steps to the neighbours of a block, in a fixed order.
pub const SIDES: [IVec3; 6] = [
    IVec3::NEG_Y,
    IVec3::Y,
    IVec3::NEG_Z,
    IVec3::Z,
    IVec3::NEG_X,
    IVec3::X,
];

/// The four horizontal steps, in a fixed order.
pub const HORIZONTAL: [IVec3; 4] = [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// The power a block at `pos` receives from its six neighbours: what a lamp, a door, a ram or an
/// ejector there acts upon. The signal's API for whatever else reads it, as powered rails.
pub fn power_at(world: &ChunkMap, pos: IVec3) -> u8 {
    received(world, pos, None)
}

/// The power `pos` receives from every side but `except`.
fn received(world: &ChunkMap, pos: IVec3, except: Option<IVec3>) -> u8 {
    SIDES
        .into_iter()
        .filter(|&step| Some(step) != except)
        .map(|step| power_from(world, pos + step, -step, false))
        .max()
        .unwrap_or(0)
}

/// Whether `block` is a copper wire.
fn is_wire(block: Option<&BlockData>) -> bool {
    block.is_some_and(|block| block.id == BlockId::CopperWire)
}

/// The wires a wire at `pos` is linked to, with the steps to them: beside it, and a block up
/// beside it unless a block covers it, or a block down beside it unless a block stands beside it.
fn linked_wires(world: &ChunkMap, pos: IVec3) -> impl Iterator<Item = (IVec3, BlockData)> + '_ {
    let covered = conducts(world.get_block(pos + IVec3::Y));
    HORIZONTAL.into_iter().flat_map(move |side| {
        let walled = conducts(world.get_block(pos + side));
        [
            Some(side),
            (!covered).then_some(side + IVec3::Y),
            (!walled).then_some(side - IVec3::Y),
        ]
        .into_iter()
        .flatten()
        .filter_map(move |step| {
            let block = world.get_block(pos + step).filter(|b| is_wire(Some(b)))?;
            Some((step, *block))
        })
    })
}

/// The power a wire at `pos` carries: the highest it receives, a wire it is linked to giving
/// one less than its own.
pub fn wire_power(world: &ChunkMap, pos: IVec3) -> u8 {
    let from_wires = linked_wires(world, pos)
        .map(|(_, wire)| wire.level.saturating_sub(1))
        .max()
        .unwrap_or(0);
    let direct = SIDES
        .into_iter()
        .filter(|&step| !is_wire(world.get_block(pos + step)))
        .map(|step| power_from(world, pos + step, -step, true))
        .max()
        .unwrap_or(0);
    from_wires.max(direct).min(MAX_POWER)
}

/// Whether a wire at `pos` reaches toward the horizontal `side`, as it is drawn: to a wire it is
/// linked to, or to a block of the signal beside it.
pub fn wire_reaches(world: &ChunkMap, pos: IVec3, side: IVec3) -> bool {
    let beside = world.get_block(pos + side);
    if beside.is_some_and(|block| {
        block.id.signal().is_some()
            && block.id.signal_kind() != Some(SignalKind::Rail { powered: false })
    }) {
        return true;
    }
    linked_wires(world, pos).any(|(step, _)| step.x == side.x && step.z == side.z)
}

/// What a ram at `pos` with `block` is powered by: every side but its front.
fn ram_power(world: &ChunkMap, pos: IVec3, block: &BlockData) -> u8 {
    received(world, pos, Some(facing(block)))
}

/// The power that comes into a diode from behind it.
fn diode_input(world: &ChunkMap, pos: IVec3, block: &BlockData) -> u8 {
    let ahead = facing(block);
    power_from(world, pos - ahead, ahead, false)
}

/// How full the container at `pos` is, as a power: 0 when empty, 1 to 15 else. A battery is
/// as full as the energy it holds (`power::battery_fullness`).
pub fn fullness(world: &ChunkMap, pos: IVec3) -> Option<u8> {
    if let Some(fullness) = super::power::battery_fullness(world, pos) {
        return Some(fullness);
    }
    let container = world.container(pos)?;
    let slots = if world
        .get_block(pos)
        .is_some_and(|b| b.id == BlockId::Ejector)
    {
        EJECTOR_SLOTS
    } else {
        container.slots.len()
    };
    let filled: f32 = container.slots[..slots]
        .iter()
        .flatten()
        .map(|stack| stack.nb as f32 / stack.item_id.get_max_stack().max(1) as f32)
        .sum();
    if filled <= 0.0 {
        return Some(0);
    }
    Some(1 + (filled / slots as f32 * 14.0) as u8)
}

/// The power a gauge at `pos` gives: the power behind it, or the fullness of the container behind
/// it, compared with or diminished by the highest at its sides.
pub fn gauge_power(world: &ChunkMap, pos: IVec3, block: &BlockData) -> u8 {
    let ahead = facing(block);
    let behind = pos - ahead;
    let rear = fullness(world, behind).unwrap_or_else(|| diode_input(world, pos, block));
    let across = IVec3::new(ahead.z, 0, -ahead.x);
    let side = [across, -across]
        .into_iter()
        .map(|step| power_from(world, pos + step, -step, false))
        .max()
        .unwrap_or(0);
    if block.level & state::SUBTRACT != 0 {
        rear.saturating_sub(side)
    } else if rear >= side {
        rear
    } else {
        0
    }
}

/// The power of the daylight at `tick` of the day, for a sensor under the open sky: none at
/// night, rising at dawn to 15 for the middle of the day, falling at dusk.
pub fn daylight(tick: u64) -> u8 {
    let day = DAY_DURATION_IN_TICKS / 2;
    let time = tick % DAY_DURATION_IN_TICKS;
    // the night is the first half of the cycle
    let Some(into_day) = time.checked_sub(day) else {
        return 0;
    };
    let from_edge = into_day.min(day - into_day);
    ((from_edge * 60 / day) as u8).min(MAX_POWER)
}

/// Whether nothing above `pos` stops the light of the sky, within 64 blocks.
fn sees_sky(world: &ChunkMap, pos: IVec3) -> bool {
    (1..=64).all(|dy| {
        world
            .get_block(pos + IVec3::Y * dy)
            .is_none_or(|block| block.id.light_opacity().is_some())
    })
}

/// The power of a sensor at `pos` in the `daylight`.
pub fn sensor_power(world: &ChunkMap, pos: IVec3, inverted: bool, daylight: u8) -> u8 {
    let light = if sees_sky(world, pos) { daylight } else { 0 };
    if inverted {
        MAX_POWER - light
    } else {
        light
    }
}

/// Whether a block breaks when a ram pushes it, instead of moving: what has no collision, the
/// doors but those nothing breaks (a vault's, of `server::world::generation::dungeon::great`,
/// stops a ram), and the blocks of the signal that lie on another.
fn is_fragile(block: &BlockData) -> bool {
    matches!(block.get_hitbox(), BlockHitbox::None)
        || (matches!(block.id.form(), Some(Form::Door { .. })) && block.id.get_hardness().is_some())
        || block
            .id
            .signal_kind()
            .is_some_and(SignalKind::needs_support)
}

/// Whether a ram moves a block: not the bedrock or obsidian, nor a block that holds something
/// by its position (a chest, a furnace, an alembic, an electrical device that keeps a state, an
/// ejector, a sign, a frame, a pot, a banner, a painting), nor a ram that is out or its head.
fn is_pushable(block: &BlockData) -> bool {
    use super::DecorKind;
    let id = block.id;
    let held = id.is_container()
        || id.holds_furnace()
        || id.holds_power_cell()
        || matches!(id, BlockId::Sign | BlockId::MapFrame | BlockId::Obsidian)
        || matches!(
            id.decor_kind(),
            Some(
                DecorKind::FlowerPot
                    | DecorKind::ItemFrame
                    | DecorKind::Banner
                    | DecorKind::Painting { .. }
            )
        );
    let out = match id.signal_kind() {
        Some(SignalKind::Ram { .. }) => block.level & state::EXTENDED != 0,
        Some(SignalKind::RamHead { .. }) => true,
        _ => false,
    };
    id.get_hardness().is_some() && !held && !out
}

/// What an ejector throws out: an item that flies, or an arrow that it shoots.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ejection {
    /// The middle of the face it throws from.
    pub from: Vec3,
    pub toward: IVec3,
    pub stack: ItemStack,
    pub shot: bool,
}

/// What a tick of the signal did that the server acts upon.
#[derive(Debug, Default, PartialEq)]
pub struct SignalEffects {
    /// The blocks that fell, their support gone, or that a ram crushed: the server drops their
    /// items.
    pub broken: Vec<(IVec3, BlockId)>,
    pub ejected: Vec<Ejection>,
    /// The cells a ram pushed a block into, with the step it was pushed by: what stands there is
    /// carried along, as a player on a lift.
    pub pushed: Vec<(IVec3, IVec3)>,
    /// The crops a harvester reaped: the server rolls their drops, keeps a seed for the sprout
    /// already planted again, and puts the rest in the container behind the harvester.
    pub harvested: Vec<Harvest>,
}

/// A crop a harvester reaped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Harvest {
    /// Where the crop stood: its sprout, or a bush without its berries, stands there now.
    pub at: IVec3,
    /// The ripe crop that was there.
    pub crop: BlockId,
    pub harvester: IVec3,
    /// The cell behind the harvester, where a container takes what it reaped.
    pub behind: IVec3,
}

/// What the world around the signal is at a tick: where the players, the mobs and the items
/// stand, for the plates, and the light of the day, for the sensors.
#[derive(Debug, Default, Clone)]
pub struct SignalContext {
    pub feet: Vec<Vec3>,
    pub daylight: u8,
}

/// What a block of the signal does after its delay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// A relay or an inverter gives its power or not, a gauge this power.
    Output(u8),
    /// A button springs back.
    Release,
    Extend,
    Retract,
    Eject,
    Harvest,
}

/// The simulation of the signal, which the server keeps: the blocks to evaluate, in order, and
/// the actions to come, by tick. Nothing of it is saved: the state is in the blocks, and a chunk
/// loaded has its blocks of the signal evaluated again (`load_chunk`).
#[derive(Debug)]
pub struct SignalSim {
    tick: u64,
    queue: VecDeque<IVec3>,
    queued: HashSet<IVec3>,
    /// By tick, then by the order they were planned in.
    events: BTreeMap<(u64, u64), (IVec3, Action)>,
    /// The key of the event each position waits for: one at a time.
    pending: HashMap<IVec3, (u64, u64)>,
    next_event: u64,
    sensors: BTreeSet<[i32; 3]>,
    /// The plates pressed, and the last tick something stood on each.
    plates: BTreeMap<[i32; 3], u64>,
    /// The most updates of a tick.
    pub max_updates: usize,
    /// How many there were in the last tick.
    pub updates: usize,
}

impl Default for SignalSim {
    fn default() -> Self {
        Self {
            tick: 0,
            queue: VecDeque::new(),
            queued: HashSet::new(),
            events: BTreeMap::new(),
            pending: HashMap::new(),
            next_event: 0,
            sensors: BTreeSet::new(),
            plates: BTreeMap::new(),
            max_updates: MAX_SIGNAL_UPDATES,
            updates: 0,
        }
    }
}

/// The steps to the cells within two steps of a block, itself included, in a fixed order: those
/// a change can reach, through a whole block or a climbing wire.
fn reach() -> impl Iterator<Item = IVec3> {
    (-2..=2_i32).flat_map(|x| {
        (-2..=2_i32).flat_map(move |y| {
            (-2..=2_i32)
                .map(move |z| IVec3::new(x, y, z))
                .filter(|step| step.abs().element_sum() <= 2)
        })
    })
}

impl SignalSim {
    /// The blocks waiting to be evaluated.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The actions waiting for their tick.
    pub fn pending(&self) -> usize {
        self.events.len()
    }

    fn enqueue(&mut self, pos: IVec3) {
        if self.queued.insert(pos) {
            self.queue.push_back(pos);
        }
    }

    /// The block at `pos` changed: the blocks the signal acts on within its reach are evaluated.
    pub fn notify(&mut self, world: &ChunkMap, pos: IVec3) {
        for step in reach() {
            let at = pos + step;
            if world
                .get_block(at)
                .is_some_and(|block| block.id.takes_signal())
            {
                self.enqueue(at);
            }
        }
    }

    /// What the container at `pos` holds changed: the gauges beside it look at it again.
    pub fn notify_container(&mut self, world: &ChunkMap, pos: IVec3) {
        for step in SIDES {
            let at = pos + step;
            if world.get_block(at).is_some_and(|b| b.id == BlockId::Gauge) {
                self.enqueue(at);
            }
        }
    }

    /// The chunk at `chunk_pos` was loaded: its blocks of the signal are evaluated, its sensors
    /// and its pressed plates followed, and its pressed buttons spring back in time.
    pub fn load_chunk(&mut self, world: &ChunkMap, chunk_pos: IVec3) {
        let Some(chunk) = world.chunk(chunk_pos) else {
            return;
        };
        if !chunk.may_hold(|block| block.is_some_and(|b| b.id.takes_signal())) {
            return;
        }
        for (local, block) in chunk.iter() {
            if !block.id.takes_signal() {
                continue;
            }
            let pos = to_global_pos(&chunk_pos, &local);
            match block.id.signal_kind() {
                Some(SignalKind::LightSensor { .. }) => {
                    self.sensors.insert(pos.to_array());
                }
                Some(SignalKind::PressurePlate) if is_on(block) => {
                    self.plates.insert(pos.to_array(), self.tick);
                }
                _ => {}
            }
            self.enqueue(pos);
        }
    }

    /// Plans `action` at `pos` in `delay` ticks of the server, unless it waits for one already.
    fn schedule(&mut self, pos: IVec3, delay: u64, action: Action) {
        if self.pending.contains_key(&pos) {
            return;
        }
        let key = (self.tick + delay.max(1), self.next_event);
        self.next_event += 1;
        self.events.insert(key, (pos, action));
        self.pending.insert(pos, key);
    }

    /// Stores `block` at `pos` and wakes what is around it.
    fn set(&mut self, world: &mut ChunkMap, pos: IVec3, block: BlockData) {
        world.set_block(pos, block);
        self.notify(world, pos);
    }

    fn remove(&mut self, world: &mut ChunkMap, pos: IVec3) {
        world.remove_block(pos);
        self.notify(world, pos);
    }

    /// One tick of the server: the plates and the sensors, then the actions whose tick came,
    /// then the blocks waiting, up to `max_updates` together.
    pub fn step(&mut self, world: &mut ChunkMap, context: &SignalContext) -> SignalEffects {
        self.tick += 1;
        let mut effects = SignalEffects::default();
        let mut budget = self.max_updates;
        self.press_plates(world, context);
        if self.tick.is_multiple_of(SENSOR_TICKS) {
            self.watch_sky(world, context.daylight);
        }
        while budget > 0 {
            let Some((&key, &(pos, action))) = self.events.first_key_value() else {
                break;
            };
            if key.0 > self.tick {
                break;
            }
            self.events.remove(&key);
            if self.pending.get(&pos) == Some(&key) {
                self.pending.remove(&pos);
            }
            budget -= 1;
            self.act(world, pos, action, &mut effects);
        }
        while budget > 0 {
            let Some(pos) = self.queue.pop_front() else {
                break;
            };
            self.queued.remove(&pos);
            budget -= 1;
            self.evaluate(world, pos, context, &mut effects);
        }
        self.updates = self.max_updates - budget;
        effects
    }

    /// Presses the plates something stands on, and lets go of those nothing stood on for
    /// `PLATE_RELEASE_TICKS`.
    fn press_plates(&mut self, world: &mut ChunkMap, context: &SignalContext) {
        for foot in &context.feet {
            let cell = (*foot + Vec3::Y * 0.01).floor().as_ivec3();
            let Some(block) = world.get_block(cell).copied() else {
                continue;
            };
            if block.id != BlockId::PressurePlate {
                continue;
            }
            self.plates.insert(cell.to_array(), self.tick);
            if !is_on(&block) {
                let pressed = BlockData {
                    level: block.level | state::ON,
                    ..block
                };
                self.set(world, cell, pressed);
            }
        }
        let released: Vec<IVec3> = self
            .plates
            .iter()
            .filter(|(_, &last)| self.tick - last >= PLATE_RELEASE_TICKS)
            .map(|(&pos, _)| IVec3::from_array(pos))
            .collect();
        for pos in released {
            self.plates.remove(&pos.to_array());
            if let Some(block) = world.get_block(pos).copied() {
                if block.id == BlockId::PressurePlate && is_on(&block) {
                    let released = BlockData {
                        level: block.level & !state::ON,
                        ..block
                    };
                    self.set(world, pos, released);
                }
            }
        }
    }

    /// Gives each sensor the power of the daylight it sees.
    fn watch_sky(&mut self, world: &mut ChunkMap, daylight: u8) {
        let sensors: Vec<IVec3> = self.sensors.iter().map(|&p| IVec3::from_array(p)).collect();
        for pos in sensors {
            let Some(block) = world.get_block(pos).copied() else {
                // not loaded, or gone
                self.sensors.remove(&pos.to_array());
                continue;
            };
            let Some(SignalKind::LightSensor { inverted }) = block.id.signal_kind() else {
                self.sensors.remove(&pos.to_array());
                continue;
            };
            let power = sensor_power(world, pos, inverted, daylight);
            if power != block.level {
                self.set(
                    world,
                    pos,
                    BlockData {
                        level: power,
                        ..block
                    },
                );
            }
        }
    }

    /// Looks at the block at `pos` again: what the signal around it makes of it.
    fn evaluate(
        &mut self,
        world: &mut ChunkMap,
        pos: IVec3,
        context: &SignalContext,
        effects: &mut SignalEffects,
    ) {
        let Some(block) = world.get_block(pos).copied() else {
            return;
        };
        if block.id.form().is_some_and(Form::opens) {
            self.open_or_shut(world, pos, block);
            return;
        }
        let Some(kind) = block.id.signal_kind() else {
            return;
        };
        if let Some(step) = support(&block) {
            if !holds(world.get_block(pos + step)) {
                self.remove(world, pos);
                effects.broken.push((pos, block.id));
                return;
            }
        }
        let with_level = |level| BlockData { level, ..block };
        match kind {
            SignalKind::Wire => {
                let power = wire_power(world, pos);
                if power != block.level {
                    self.set(world, pos, with_level(power));
                }
            }
            SignalKind::Lever => {}
            SignalKind::Button { wooden } => {
                if is_on(&block) {
                    let ticks = if wooden {
                        WOODEN_BUTTON_TICKS
                    } else {
                        STONE_BUTTON_TICKS
                    };
                    self.schedule(pos, ticks, Action::Release);
                }
            }
            SignalKind::PressurePlate => {
                if is_on(&block) {
                    self.plates.entry(pos.to_array()).or_insert(self.tick);
                }
            }
            SignalKind::LightSensor { inverted } => {
                self.sensors.insert(pos.to_array());
                let power = sensor_power(world, pos, inverted, context.daylight);
                if power != block.level {
                    self.set(world, pos, with_level(power));
                }
            }
            SignalKind::Relay => {
                let on = diode_input(world, pos, &block) > 0;
                if on != (block.level & state::OUTPUT != 0) {
                    let delay = u64::from(block.level & state::DELAY) + 1;
                    self.schedule(pos, delay * SIGNAL_TICK, Action::Output(on as u8));
                }
            }
            SignalKind::Inverter => {
                let on = diode_input(world, pos, &block) == 0;
                if on != (block.level & state::OUTPUT != 0) {
                    self.schedule(pos, SIGNAL_TICK, Action::Output(on as u8));
                }
            }
            SignalKind::Gauge => {
                let power = gauge_power(world, pos, &block);
                if power != block.level & state::GAUGE_POWER {
                    self.schedule(pos, SIGNAL_TICK, Action::Output(power));
                }
            }
            SignalKind::Lamp { lit } => {
                let powered = power_at(world, pos) > 0;
                if powered != lit {
                    let id = if powered {
                        BlockId::LitSignalLamp
                    } else {
                        BlockId::SignalLamp
                    };
                    self.set(world, pos, BlockData { id, ..block });
                }
            }
            SignalKind::Ram { grappling } => {
                let extended = block.level & state::EXTENDED != 0;
                let head = world.get_block(pos + facing(&block)).copied();
                let head_kind = head.and_then(|head| head.id.signal_kind());
                if extended && head_kind != Some(SignalKind::RamHead { grappling }) {
                    // its head was broken
                    self.set(world, pos, with_level(block.level & !state::EXTENDED));
                    return;
                }
                let powered = ram_power(world, pos, &block) > 0;
                if powered != extended {
                    let action = if powered {
                        Action::Extend
                    } else {
                        Action::Retract
                    };
                    self.schedule(pos, SIGNAL_TICK, action);
                }
            }
            SignalKind::RamHead { grappling } => {
                let base = world.get_block(pos - facing(&block)).copied();
                let holds_it = base.is_some_and(|base| {
                    base.id.signal_kind() == Some(SignalKind::Ram { grappling })
                        && base.level & state::EXTENDED != 0
                        && facing(&base) == facing(&block)
                });
                if !holds_it {
                    self.remove(world, pos);
                }
            }
            SignalKind::Ejector => {
                let powered = power_at(world, pos) > 0;
                let triggered = block.level & state::TRIGGERED != 0;
                if powered && !triggered {
                    self.set(world, pos, with_level(block.level | state::TRIGGERED));
                    self.schedule(pos, SIGNAL_TICK, Action::Eject);
                } else if !powered && triggered {
                    self.set(world, pos, with_level(block.level & !state::TRIGGERED));
                }
            }
            SignalKind::Funnel | SignalKind::Conveyor => {
                let powered = power_at(world, pos) > 0;
                if powered != (block.level & state::LOCKED != 0) {
                    self.set(world, pos, with_level(block.level ^ state::LOCKED));
                }
            }
            SignalKind::Harvester => {
                let powered = power_at(world, pos) > 0;
                let triggered = block.level & state::TRIGGERED != 0;
                if powered && !triggered {
                    self.set(world, pos, with_level(block.level | state::TRIGGERED));
                    self.schedule(pos, SIGNAL_TICK, Action::Harvest);
                } else if !powered && triggered {
                    self.set(world, pos, with_level(block.level & !state::TRIGGERED));
                }
            }
            SignalKind::Rail { powered: false } => {}
            SignalKind::Rail { powered: true } => {
                let level = super::rails::powered_level(world, pos, &block);
                if level != block.level {
                    self.set(world, pos, with_level(level));
                }
            }
            SignalKind::GravityCrystal { lit } => {
                let powered = power_at(world, pos) > 0;
                if powered == lit {
                    let id = if powered {
                        BlockId::GravityCrystalOut
                    } else {
                        BlockId::GravityCrystal
                    };
                    self.set(world, pos, BlockData { id, ..block });
                }
            }
        }
    }

    /// Opens a door, a trapdoor or a fence gate when the power it receives comes on, and shuts it
    /// when it goes off: a player may still open or shut it meanwhile. Both halves of a door
    /// count, and turn together.
    fn open_or_shut(&mut self, world: &mut ChunkMap, pos: IVec3, block: BlockData) {
        let other = block.id.door().map(|(_, step)| pos + step).filter(|other| {
            world
                .get_block(*other)
                .is_some_and(|half| half.id.door().is_some())
        });
        let powered = power_at(world, pos) > 0 || other.is_some_and(|o| power_at(world, o) > 0);
        if powered == is_on(&block) {
            return;
        }
        let open = match block.id.form() {
            Some(Form::Door { open, .. } | Form::Trapdoor { open } | Form::FenceGate { open }) => {
                open
            }
            _ => return,
        };
        let level = |half: &BlockData| {
            if powered {
                half.level | state::ON
            } else {
                half.level & !state::ON
            }
        };
        for at in [Some(pos), other].into_iter().flatten() {
            let Some(half) = world.get_block(at).copied() else {
                continue;
            };
            // A door hinged on its right turns half a turn as it opens or shuts
            let turned = if open != powered {
                half.door_turned().unwrap_or(BlockData {
                    id: half.id.toggled().unwrap_or(half.id),
                    ..half
                })
            } else {
                half
            };
            let level = level(&half);
            self.set(world, at, BlockData { level, ..turned });
        }
    }

    /// Does what the block at `pos` planned, if it is still there to do it.
    fn act(
        &mut self,
        world: &mut ChunkMap,
        pos: IVec3,
        action: Action,
        effects: &mut SignalEffects,
    ) {
        let Some(block) = world.get_block(pos).copied() else {
            return;
        };
        let Some(kind) = block.id.signal_kind() else {
            return;
        };
        match (kind, action) {
            (SignalKind::Relay | SignalKind::Inverter, Action::Output(on)) => {
                let level = if on != 0 {
                    block.level | state::OUTPUT
                } else {
                    block.level & !state::OUTPUT
                };
                self.set(world, pos, BlockData { level, ..block });
                // what came in meanwhile
                self.enqueue(pos);
            }
            (SignalKind::Gauge, Action::Output(power)) => {
                let level = (block.level & !state::GAUGE_POWER) | power.min(MAX_POWER);
                self.set(world, pos, BlockData { level, ..block });
                self.enqueue(pos);
            }
            (SignalKind::Button { .. }, Action::Release) if is_on(&block) => {
                let level = block.level & !state::ON;
                self.set(world, pos, BlockData { level, ..block });
            }
            (SignalKind::Ram { .. }, Action::Extend) => {
                if block.level & state::EXTENDED == 0 && ram_power(world, pos, &block) > 0 {
                    self.extend(world, pos, block, effects);
                }
                self.enqueue(pos);
            }
            (SignalKind::Ram { .. }, Action::Retract) => {
                if block.level & state::EXTENDED != 0 && ram_power(world, pos, &block) == 0 {
                    self.retract(world, pos, block);
                }
                self.enqueue(pos);
            }
            (SignalKind::Ejector, Action::Eject) => self.eject(world, pos, block, effects),
            (SignalKind::Harvester, Action::Harvest) => {
                let reaped = super::logistics::harvest(world, pos, &block);
                for &(at, _) in &reaped {
                    self.notify(world, at);
                }
                effects
                    .harvested
                    .extend(reaped.into_iter().map(|(at, crop)| Harvest {
                        at,
                        crop,
                        harvester: pos,
                        behind: pos - facing(&block),
                    }));
            }
            _ => {}
        }
    }

    /// Pushes the blocks in front of the ram at `pos`, up to `MAX_PUSHED`, into the first free
    /// cell, and puts its head out. Nothing moves if a block cannot, if they are more, or if a
    /// cell is not loaded. A fragile block where the line ends breaks.
    fn extend(
        &mut self,
        world: &mut ChunkMap,
        pos: IVec3,
        block: BlockData,
        effects: &mut SignalEffects,
    ) -> bool {
        let ahead = facing(&block);
        let mut line = Vec::new();
        let mut crushed = None;
        for distance in 1..=(MAX_PUSHED as i32 + 1) {
            let at = pos + ahead * distance;
            if !world.is_chunk_loaded(global_block_to_chunk_pos(&at)) {
                return false;
            }
            match world.get_block(at).copied() {
                None => break,
                Some(next) if next.id.is_replaceable() => break,
                Some(next) if is_fragile(&next) => {
                    crushed = Some((at, next.id));
                    break;
                }
                Some(next) if !is_pushable(&next) => return false,
                Some(next) => {
                    if line.len() == MAX_PUSHED {
                        return false;
                    }
                    line.push((at, next));
                }
            }
        }
        if let Some((at, id)) = crushed {
            self.remove(world, at);
            effects.broken.push((at, id));
        }
        for &(at, moved) in line.iter().rev() {
            self.set(world, at + ahead, moved);
            effects.pushed.push((at + ahead, ahead));
        }
        let SignalKind::Ram { grappling } = block.id.signal_kind().unwrap_or(SignalKind::Wire)
        else {
            return false;
        };
        let head = BlockData {
            id: if grappling {
                BlockId::GrapplingRamHead
            } else {
                BlockId::RamHead
            },
            level: block.level & state::VERTICAL,
            ..BlockData::new(BlockId::RamHead, block.direction)
        };
        self.set(world, pos + ahead, head);
        effects.pushed.push((pos + ahead, ahead));
        let extended = BlockData {
            level: block.level | state::EXTENDED,
            ..block
        };
        self.set(world, pos, extended);
        true
    }

    /// Draws the head of the ram at `pos` back in; a grappling one pulls back the block in front
    /// of its head.
    fn retract(&mut self, world: &mut ChunkMap, pos: IVec3, block: BlockData) {
        let ahead = facing(&block);
        let head = pos + ahead;
        let grappling = block.id.signal_kind() == Some(SignalKind::Ram { grappling: true });
        if world
            .get_block(head)
            .is_some_and(|b| matches!(b.id.signal_kind(), Some(SignalKind::RamHead { .. })))
        {
            self.remove(world, head);
        }
        let retracted = BlockData {
            level: block.level & !state::EXTENDED,
            ..block
        };
        self.set(world, pos, retracted);
        if grappling {
            let far = head + ahead;
            if let Some(pulled) = world.get_block(far).copied() {
                if is_pushable(&pulled) && !is_fragile(&pulled) && !pulled.id.is_replaceable() {
                    self.remove(world, far);
                    self.set(world, head, pulled);
                }
            }
        }
    }

    /// Throws out the first stack of the ejector at `pos`: a bucket of water or lava is poured in
    /// front of it, an empty bucket takes a source there, an arrow is shot and any other item
    /// flies out.
    fn eject(
        &mut self,
        world: &mut ChunkMap,
        pos: IVec3,
        block: BlockData,
        effects: &mut SignalEffects,
    ) {
        let ahead = facing(&block);
        let front = pos + ahead;
        let Some(container) = world.container(pos) else {
            return;
        };
        let Some((slot, stack)) = container.slots[..EJECTOR_SLOTS]
            .iter()
            .enumerate()
            .find_map(|(slot, stack)| Some((slot, (*stack)?)))
        else {
            return;
        };
        let in_front = world.get_block(front).copied();
        let free = in_front.is_none_or(|b| b.id.is_replaceable() && !is_source(&b));
        let one_less = |stack: ItemStack| {
            (stack.nb > 1).then_some(ItemStack {
                nb: stack.nb - 1,
                ..stack
            })
        };
        let replaced = |item: ItemId| {
            Some(ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            })
        };
        // A seed or a sapling is planted on the soil in front, if it takes it
        let planted = super::logistics::planted(world, front, stack.item_id);
        let (left, placed) = match stack.item_id {
            _ if planted.is_some() => (one_less(stack), planted),
            ItemId::WaterBucket | ItemId::LavaBucket if free => {
                let liquid = if stack.item_id == ItemId::WaterBucket {
                    BlockId::Water
                } else {
                    BlockId::Lava
                };
                (replaced(ItemId::Bucket), Some(liquid))
            }
            ItemId::Bucket if in_front.is_some_and(|b| is_source(&b)) && stack.nb == 1 => {
                let full = match in_front.and_then(|b| Liquid::of(b.id)).map(|l| l.block) {
                    Some(BlockId::Lava) => ItemId::LavaBucket,
                    _ => ItemId::WaterBucket,
                };
                self.remove(world, front);
                (replaced(full), None)
            }
            item => {
                effects.ejected.push(Ejection {
                    from: pos.as_vec3() + Vec3::splat(0.5) + ahead.as_vec3() * 0.6,
                    toward: ahead,
                    stack: ItemStack { nb: 1, ..stack },
                    shot: matches!(item, ItemId::Arrow | ItemId::Bolt),
                });
                (one_less(stack), None)
            }
        };
        if let Some(placed) = placed {
            self.set(world, front, BlockData::new(placed, BlockDirection::Front));
        }
        if let Some(container) = world.container_mut(pos) {
            container.slots[slot] = left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ItemType;

    /// A floor of stone at y = 0 from x = -4 to 40, z = -4 to 4, and a simulation.
    fn floor() -> (ChunkMap, SignalSim) {
        let mut world = ChunkMap::with_loaded_region(IVec3::new(-8, -8, -8), IVec3::new(48, 24, 8));
        world.fill_box(IVec3::new(-4, 0, -4), IVec3::new(40, 0, 4), BlockId::Stone);
        world.take_changed_blocks();
        (world, SignalSim::default())
    }

    fn put(world: &mut ChunkMap, sim: &mut SignalSim, pos: IVec3, block: BlockData) {
        world.set_block(pos, block);
        sim.notify(world, pos);
    }

    fn block(id: BlockId, direction: BlockDirection, level: u8) -> BlockData {
        BlockData {
            level,
            ..BlockData::new(id, direction)
        }
    }

    fn run(world: &mut ChunkMap, sim: &mut SignalSim, ticks: u32) -> SignalEffects {
        let mut all = SignalEffects::default();
        for _ in 0..ticks {
            let effects = sim.step(world, &SignalContext::default());
            all.broken.extend(effects.broken);
            all.ejected.extend(effects.ejected);
            all.pushed.extend(effects.pushed);
            all.harvested.extend(effects.harvested);
        }
        all
    }

    fn level(world: &ChunkMap, pos: IVec3) -> u8 {
        world.get_block(pos).map(|b| b.level).unwrap_or(0)
    }

    fn id(world: &ChunkMap, pos: IVec3) -> Option<BlockId> {
        world.get_block(pos).map(|b| b.id)
    }

    const FRONT: BlockDirection = BlockDirection::Front;
    /// Toward +X.
    const EAST: BlockDirection = BlockDirection::Right;

    /// A lever at x = 0 and a line of wires from x = 1 to `length`, all at y = 1.
    fn lever_and_wires(length: i32, on: bool) -> (ChunkMap, SignalSim) {
        let (mut world, mut sim) = floor();
        let lever = block(BlockId::Lever, FRONT, on as u8);
        put(&mut world, &mut sim, IVec3::new(0, 1, 0), lever);
        for x in 1..=length {
            let wire = block(BlockId::CopperWire, FRONT, 0);
            put(&mut world, &mut sim, IVec3::new(x, 1, 0), wire);
        }
        (world, sim)
    }

    #[test]
    fn the_power_of_a_wire_falls_by_one_at_each_block_down_to_nothing() {
        let (mut world, mut sim) = lever_and_wires(20, true);
        run(&mut world, &mut sim, 1);
        for x in 1..=20 {
            let expected = (16 - x).max(0) as u8;
            assert_eq!(level(&world, IVec3::new(x, 1, 0)), expected, "x = {x}");
        }
        // the lever pulled off, every wire goes out within the tick
        let pos = IVec3::new(0, 1, 0);
        put(&mut world, &mut sim, pos, block(BlockId::Lever, FRONT, 0));
        run(&mut world, &mut sim, 1);
        assert!((1..=20).all(|x| level(&world, IVec3::new(x, 1, 0)) == 0));
        assert_eq!(sim.queued(), 0);
    }

    #[test]
    fn a_wire_climbs_a_block_beside_it() {
        let (mut world, mut sim) = lever_and_wires(1, true);
        world.set_block(IVec3::new(2, 1, 0), BlockData::new(BlockId::Stone, FRONT));
        put(
            &mut world,
            &mut sim,
            IVec3::new(2, 2, 0),
            block(BlockId::CopperWire, FRONT, 0),
        );
        run(&mut world, &mut sim, 1);
        assert_eq!(level(&world, IVec3::new(2, 2, 0)), 14);
        assert!(wire_reaches(&world, IVec3::new(1, 1, 0), IVec3::X));
        assert!(!wire_reaches(&world, IVec3::new(1, 1, 0), IVec3::Z));
    }

    #[test]
    fn a_relay_gives_15_again_after_its_delay() {
        let (mut world, mut sim) = lever_and_wires(15, false);
        // the 15th wire would carry 1: a relay after it, then a wire
        let relay = IVec3::new(16, 1, 0);
        put(&mut world, &mut sim, relay, block(BlockId::Relay, EAST, 3));
        put(
            &mut world,
            &mut sim,
            IVec3::new(17, 1, 0),
            block(BlockId::CopperWire, FRONT, 0),
        );
        run(&mut world, &mut sim, 1);
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::Lever, FRONT, state::ON),
        );
        run(&mut world, &mut sim, 1);
        assert_eq!(level(&world, IVec3::new(15, 1, 0)), 1);
        // a delay of four ticks of the signal
        run(&mut world, &mut sim, 4 * SIGNAL_TICK as u32 - 2);
        assert_eq!(level(&world, IVec3::new(17, 1, 0)), 0);
        run(&mut world, &mut sim, 2);
        assert_eq!(level(&world, IVec3::new(17, 1, 0)), MAX_POWER);
        assert_ne!(level(&world, relay) & state::OUTPUT, 0);
    }

    #[test]
    fn a_relay_gives_nothing_backward() {
        let (mut world, mut sim) = floor();
        // the relay points west, toward the lever: the wire behind it stays off
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::Lever, FRONT, state::ON),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 0),
            block(BlockId::Relay, BlockDirection::Left, 0),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(2, 1, 0),
            block(BlockId::CopperWire, FRONT, 0),
        );
        run(&mut world, &mut sim, 10);
        assert_eq!(level(&world, IVec3::new(2, 1, 0)), 0);
    }

    #[test]
    fn an_inverter_lights_a_lamp_while_its_input_is_off() {
        let (mut world, mut sim) = lever_and_wires(1, false);
        put(
            &mut world,
            &mut sim,
            IVec3::new(2, 1, 0),
            block(BlockId::Inverter, EAST, 0),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(3, 1, 0),
            block(BlockId::SignalLamp, FRONT, 0),
        );
        run(&mut world, &mut sim, 3);
        assert_eq!(
            id(&world, IVec3::new(3, 1, 0)),
            Some(BlockId::LitSignalLamp)
        );
        assert_eq!(BlockId::LitSignalLamp.light_emission(), 15);
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::Lever, FRONT, state::ON),
        );
        run(&mut world, &mut sim, 3);
        assert_eq!(id(&world, IVec3::new(3, 1, 0)), Some(BlockId::SignalLamp));
    }

    #[test]
    fn a_lever_on_a_block_powers_a_lamp_through_it() {
        let (mut world, mut sim) = floor();
        let wall = IVec3::new(0, 1, 0);
        world.set_block(wall, BlockData::new(BlockId::Stone, FRONT));
        // fixed on the west side of the stone, the lamp on its east side
        let lever = block(BlockId::Lever, EAST, state::ON | state::ON_WALL);
        put(&mut world, &mut sim, IVec3::new(-1, 1, 0), lever);
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 0),
            block(BlockId::SignalLamp, FRONT, 0),
        );
        run(&mut world, &mut sim, 1);
        assert_eq!(
            id(&world, IVec3::new(1, 1, 0)),
            Some(BlockId::LitSignalLamp)
        );
        assert_eq!(power_at(&world, IVec3::new(1, 1, 0)), MAX_POWER);
        // its wall gone, the lever falls
        world.remove_block(wall);
        sim.notify(&world, wall);
        let effects = run(&mut world, &mut sim, 1);
        assert_eq!(effects.broken, vec![(IVec3::new(-1, 1, 0), BlockId::Lever)]);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::SignalLamp));
    }

    #[test]
    fn a_tick_updates_no_more_than_its_ceiling_and_the_rest_waits() {
        let (mut world, mut sim) = lever_and_wires(30, true);
        sim.max_updates = 10;
        run(&mut world, &mut sim, 1);
        assert_eq!(sim.updates, 10);
        assert!(sim.queued() > 0);
        run(&mut world, &mut sim, 20);
        assert_eq!(sim.queued(), 0);
        assert_eq!(level(&world, IVec3::new(1, 1, 0)), MAX_POWER);
        assert_eq!(level(&world, IVec3::new(10, 1, 0)), 6);
    }

    #[test]
    fn a_button_springs_back_after_its_time() {
        let (mut world, mut sim) = floor();
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::StoneButton, FRONT, state::ON),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 0),
            block(BlockId::CopperWire, FRONT, 0),
        );
        run(&mut world, &mut sim, 1);
        assert_eq!(level(&world, IVec3::new(1, 1, 0)), MAX_POWER);
        run(&mut world, &mut sim, STONE_BUTTON_TICKS as u32);
        assert_eq!(level(&world, IVec3::new(0, 1, 0)) & state::ON, 0);
        assert_eq!(level(&world, IVec3::new(1, 1, 0)), 0);
    }

    #[test]
    fn a_plate_is_pressed_while_something_stands_on_it() {
        let (mut world, mut sim) = floor();
        let plate = IVec3::new(0, 1, 0);
        put(
            &mut world,
            &mut sim,
            plate,
            block(BlockId::PressurePlate, FRONT, 0),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 0),
            block(BlockId::SignalLamp, FRONT, 0),
        );
        let standing = SignalContext {
            feet: vec![Vec3::new(0.5, 1.0, 0.5)],
            ..Default::default()
        };
        sim.step(&mut world, &standing);
        assert_eq!(
            id(&world, IVec3::new(1, 1, 0)),
            Some(BlockId::LitSignalLamp)
        );
        run(&mut world, &mut sim, PLATE_RELEASE_TICKS as u32 + 1);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::SignalLamp));
    }

    #[test]
    fn a_sensor_gives_the_daylight_it_sees_or_the_night_inverted() {
        let (mut world, sim) = floor();
        let pos = IVec3::new(0, 1, 0);
        assert_eq!(daylight(0), 0);
        let noon = DAY_DURATION_IN_TICKS * 3 / 4;
        assert_eq!(daylight(noon), MAX_POWER);
        assert_eq!(sensor_power(&world, pos, false, daylight(noon)), MAX_POWER);
        assert_eq!(sensor_power(&world, pos, true, daylight(0)), MAX_POWER);
        world.set_block(pos + IVec3::Y * 3, BlockData::new(BlockId::Stone, FRONT));
        assert_eq!(sensor_power(&world, pos, false, daylight(noon)), 0);
        drop(sim);
    }

    #[test]
    fn a_lever_opens_a_door_and_the_player_may_still_shut_it() {
        let (mut world, mut sim) = floor();
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 0),
            BlockData::new(BlockId::Door, FRONT),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 2, 0),
            BlockData::new(BlockId::DoorTop, FRONT),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::Lever, FRONT, state::ON),
        );
        run(&mut world, &mut sim, 1);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::OpenDoor));
        assert_eq!(id(&world, IVec3::new(1, 2, 0)), Some(BlockId::OpenDoorTop));
        // shut by hand, it stays shut while the power stays on
        let shut = BlockData {
            id: BlockId::Door,
            ..*world.get_block(IVec3::new(1, 1, 0)).unwrap()
        };
        put(&mut world, &mut sim, IVec3::new(1, 1, 0), shut);
        run(&mut world, &mut sim, 2);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::Door));
        // the power off then on opens it again
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::Lever, FRONT, 0),
        );
        run(&mut world, &mut sim, 1);
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::Lever, FRONT, state::ON),
        );
        run(&mut world, &mut sim, 1);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::OpenDoor));
    }

    /// A ram at x = 0 facing east, a lever behind it at x = -1, and `blocks` of dirt in front.
    fn ram_before(blocks: i32, id: BlockId) -> (ChunkMap, SignalSim) {
        let (mut world, mut sim) = floor();
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(id, EAST, 0),
        );
        for x in 1..=blocks {
            world.set_block(IVec3::new(x, 1, 0), BlockData::new(BlockId::Dirt, FRONT));
        }
        (world, sim)
    }

    fn pull(world: &mut ChunkMap, sim: &mut SignalSim, on: bool) {
        put(
            world,
            sim,
            IVec3::new(-1, 1, 0),
            block(BlockId::Lever, FRONT, on as u8),
        );
        run(world, sim, 2 * SIGNAL_TICK as u32);
    }

    #[test]
    fn a_ram_pushes_up_to_twelve_blocks_and_draws_its_head_back() {
        let (mut world, mut sim) = ram_before(12, BlockId::Ram);
        pull(&mut world, &mut sim, true);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::RamHead));
        assert!((2..=13).all(|x| id(&world, IVec3::new(x, 1, 0)) == Some(BlockId::Dirt)));
        assert_ne!(level(&world, IVec3::new(0, 1, 0)) & state::EXTENDED, 0);
        pull(&mut world, &mut sim, false);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), None);
        // a plain ram pulls nothing back
        assert_eq!(id(&world, IVec3::new(2, 1, 0)), Some(BlockId::Dirt));
        assert_eq!(level(&world, IVec3::new(0, 1, 0)) & state::EXTENDED, 0);
    }

    #[test]
    fn a_ram_moves_nothing_past_twelve_blocks_nor_the_bedrock() {
        let (mut world, mut sim) = ram_before(13, BlockId::Ram);
        pull(&mut world, &mut sim, true);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::Dirt));
        let (mut world, mut sim) = ram_before(2, BlockId::Ram);
        world.set_block(IVec3::new(3, 1, 0), BlockData::new(BlockId::Bedrock, FRONT));
        pull(&mut world, &mut sim, true);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::Dirt));
        assert_eq!(level(&world, IVec3::new(0, 1, 0)) & state::EXTENDED, 0);
    }

    #[test]
    fn a_ram_pushes_no_block_that_holds_a_furnace_or_a_power_cell() {
        for held in [
            BlockId::Alembic,
            BlockId::CombustionGenerator,
            BlockId::InductionFurnace,
            BlockId::Battery,
        ] {
            let (mut world, mut sim) = ram_before(0, BlockId::Ram);
            world.set_block(IVec3::new(1, 1, 0), BlockData::new(held, FRONT));
            pull(&mut world, &mut sim, true);
            assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(held), "{held:?}");
            assert_eq!(level(&world, IVec3::new(0, 1, 0)) & state::EXTENDED, 0);
        }
    }

    #[test]
    fn a_grappling_ram_pulls_back_the_block_in_front_of_its_head() {
        let (mut world, mut sim) = ram_before(1, BlockId::GrapplingRam);
        pull(&mut world, &mut sim, true);
        assert_eq!(
            id(&world, IVec3::new(1, 1, 0)),
            Some(BlockId::GrapplingRamHead)
        );
        assert_eq!(id(&world, IVec3::new(2, 1, 0)), Some(BlockId::Dirt));
        pull(&mut world, &mut sim, false);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::Dirt));
        assert_eq!(id(&world, IVec3::new(2, 1, 0)), None);
    }

    #[test]
    fn a_ram_facing_up_lifts_what_stands_on_it() {
        let (mut world, mut sim) = floor();
        put(
            &mut world,
            &mut sim,
            IVec3::new(0, 1, 0),
            block(BlockId::Ram, FRONT, state::UP),
        );
        world.set_block(IVec3::new(0, 2, 0), BlockData::new(BlockId::Stone, FRONT));
        pull(&mut world, &mut sim, true);
        assert_eq!(id(&world, IVec3::new(0, 2, 0)), Some(BlockId::RamHead));
        assert_eq!(id(&world, IVec3::new(0, 3, 0)), Some(BlockId::Stone));
    }

    #[test]
    fn a_gauge_reads_how_full_the_chest_behind_it_is() {
        let (mut world, mut sim) = floor();
        let chest = IVec3::new(0, 1, 0);
        world.set_block(chest, BlockData::new(BlockId::Chest, FRONT));
        let mut contents = super::super::Container::default();
        contents.slots[0] = Some(ItemStack {
            item_id: ItemId::Stone,
            item_type: ItemId::Stone.get_default_type(),
            nb: 64,
        });
        world.insert_container(chest, contents);
        assert_eq!(fullness(&world, chest), Some(1));
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 0),
            block(BlockId::Gauge, EAST, 0),
        );
        run(&mut world, &mut sim, 3);
        assert_eq!(level(&world, IVec3::new(1, 1, 0)) & state::GAUGE_POWER, 1);
    }

    #[test]
    fn an_ejector_throws_its_first_item_and_pours_a_bucket() {
        let (mut world, mut sim) = floor();
        let ejector = IVec3::new(0, 1, 0);
        world.set_block(ejector, block(BlockId::Ejector, EAST, 0));
        let stack = |item: ItemId| {
            Some(ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            })
        };
        let mut contents = super::super::Container::default();
        contents.slots[2] = stack(ItemId::Arrow);
        contents.slots[4] = stack(ItemId::WaterBucket);
        world.insert_container(ejector, contents);
        sim.notify(&world, ejector);
        pull(&mut world, &mut sim, true);
        let effects_pulse = |world: &mut ChunkMap, sim: &mut SignalSim| {
            pull(world, sim, false);
            put(
                world,
                sim,
                IVec3::new(-1, 1, 0),
                block(BlockId::Lever, FRONT, 1),
            );
            run(world, sim, 2 * SIGNAL_TICK as u32)
        };
        assert_eq!(world.container(ejector).unwrap().slots[2], None);
        effects_pulse(&mut world, &mut sim);
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::Water));
        assert_eq!(
            world.container(ejector).unwrap().slots[4].unwrap().item_id,
            ItemId::Bucket
        );
    }

    #[test]
    fn a_harvester_reaps_at_the_signal_and_a_funnel_or_a_conveyor_stops() {
        let (mut world, mut sim) = floor();
        world.fill_box(
            IVec3::new(1, 0, -1),
            IVec3::new(1, 0, 1),
            BlockId::TilledSoil,
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 0),
            block(BlockId::RipeRye, FRONT, 0),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(1, 1, 1),
            block(BlockId::RipePotatoes, FRONT, 0),
        );
        let harvester = IVec3::new(0, 1, 0);
        put(
            &mut world,
            &mut sim,
            harvester,
            block(BlockId::Harvester, EAST, 0),
        );
        put(
            &mut world,
            &mut sim,
            IVec3::new(-1, 1, 0),
            block(BlockId::Lever, FRONT, 1),
        );
        let effects = run(&mut world, &mut sim, 4 * SIGNAL_TICK as u32);
        let mut reaped: Vec<_> = effects.harvested.iter().map(|h| (h.at, h.crop)).collect();
        reaped.sort_by_key(|(at, _)| at.z);
        assert_eq!(
            reaped,
            vec![
                (IVec3::new(1, 1, 0), BlockId::RipeRye),
                (IVec3::new(1, 1, 1), BlockId::RipePotatoes)
            ]
        );
        assert!(effects
            .harvested
            .iter()
            .all(|h| h.behind == IVec3::new(-1, 1, 0)));
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::RyeSprout));
        assert_eq!(id(&world, IVec3::new(1, 1, 1)), Some(BlockId::PotatoSprout));
        // once per signal
        assert!(run(&mut world, &mut sim, 4 * SIGNAL_TICK as u32)
            .harvested
            .is_empty());

        for stopped in [BlockId::Funnel, BlockId::Conveyor] {
            put(&mut world, &mut sim, harvester, block(stopped, EAST, 0));
            run(&mut world, &mut sim, 2);
            assert_eq!(
                level(&world, harvester) & state::LOCKED,
                state::LOCKED,
                "{stopped:?}"
            );
        }
        pull(&mut world, &mut sim, false);
        assert_eq!(level(&world, harvester) & state::LOCKED, 0);
    }

    #[test]
    fn an_ejector_plants_its_seeds_on_the_tilled_soil_in_front_of_it() {
        let (mut world, mut sim) = floor();
        world.fill_box(
            IVec3::new(1, 0, 0),
            IVec3::new(1, 0, 0),
            BlockId::TilledSoil,
        );
        let ejector = IVec3::new(0, 1, 0);
        world.set_block(ejector, block(BlockId::Ejector, EAST, 0));
        let mut contents = super::super::Container::default();
        contents.slots[0] = Some(ItemStack {
            item_id: ItemId::Rye,
            item_type: ItemId::Rye.get_default_type(),
            nb: 2,
        });
        world.insert_container(ejector, contents);
        sim.notify(&world, ejector);
        let effects = {
            pull(&mut world, &mut sim, true);
            run(&mut world, &mut sim, 2 * SIGNAL_TICK as u32)
        };
        assert!(effects.ejected.is_empty());
        assert_eq!(id(&world, IVec3::new(1, 1, 0)), Some(BlockId::RyeSprout));
        assert_eq!(world.container(ejector).unwrap().slots[0].unwrap().nb, 1);
    }

    #[test]
    fn a_gravity_crystal_goes_out_with_the_signal_and_falls_without_its_support() {
        let (mut world, mut sim) = floor();
        let crystal = IVec3::new(2, 1, 0);
        let lever = IVec3::new(3, 1, 0);
        put(
            &mut world,
            &mut sim,
            crystal,
            block(BlockId::GravityCrystal, FRONT, state::DOWN),
        );
        put(&mut world, &mut sim, lever, block(BlockId::Lever, FRONT, 0));
        run(&mut world, &mut sim, 2);
        assert_eq!(id(&world, crystal), Some(BlockId::GravityCrystal));
        assert_eq!(BlockId::GravityCrystal.light_emission(), 10);
        assert_eq!(BlockId::GravityCrystalOut.light_emission(), 0);
        let lit = |world: &ChunkMap| world.crystals_of_chunk(IVec3::ZERO)[0].lit;
        assert!(lit(&world));

        put(
            &mut world,
            &mut sim,
            lever,
            block(BlockId::Lever, FRONT, state::ON),
        );
        run(&mut world, &mut sim, 2);
        assert_eq!(id(&world, crystal), Some(BlockId::GravityCrystalOut));
        assert_eq!(level(&world, crystal), state::DOWN);
        assert!(!lit(&world));

        put(&mut world, &mut sim, lever, block(BlockId::Lever, FRONT, 0));
        run(&mut world, &mut sim, 2);
        assert_eq!(id(&world, crystal), Some(BlockId::GravityCrystal));
        assert!(lit(&world));

        world.remove_block(crystal - IVec3::Y);
        sim.notify(&world, crystal - IVec3::Y);
        let effects = run(&mut world, &mut sim, 2);
        assert_eq!(id(&world, crystal), None);
        assert_eq!(effects.broken, vec![(crystal, BlockId::GravityCrystal)]);
        assert!(world.crystals_of_chunk(IVec3::ZERO).is_empty());
    }

    #[test]
    fn every_block_of_the_signal_drops_its_item_and_is_placed_by_it() {
        let mut items = 0;
        for id in BlockId::ENGINE {
            let Some(signal) = id.signal() else {
                continue;
            };
            assert!(id.get_hardness().is_some(), "{id:?}");
            match signal.item {
                Some(item) => {
                    assert_eq!(id.get_drop_table(), vec![(1, item, 1)], "{id:?}");
                    let ItemType::Block(placed) = item.get_default_type() else {
                        panic!("{item:?} places no block");
                    };
                    assert_eq!(placed.signal().unwrap().item, Some(item));
                    items += usize::from(placed == id);
                }
                None => assert!(id.get_drop_table().is_empty()),
            }
        }
        // each item of the signal places a block of its own, those of the logistics and the
        // gravity crystal included
        assert_eq!(items, 19);
    }
}
