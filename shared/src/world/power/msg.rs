//! What the multimeter reads (`PowerSim::reading`): a device and its network, as the server
//! answers a player who aims one at an electrical block.

use bevy::math::IVec3;
use serde::{Deserialize, Serialize};

use super::{PowerKind, PowerStatus};

/// What the multimeter reads of the electrical block at `at`: the device, and its network if it
/// is in one (an open breaker, or a block not flooded yet, is in none).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PowerReading {
    pub at: IVec3,
    pub device: DeviceReading,
    pub net: Option<NetReading>,
}

/// A device: what it is, what it is doing, and what it moved over the last second.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DeviceReading {
    pub kind: PowerKind,
    pub status: PowerStatus,
    /// mJ per tick over the last second, as its network sees it: what it gave (+) or took (−). A
    /// battery that charges takes, one that discharges gives.
    pub rate: i64,
    /// mJ held, of a battery or a Tesla coil.
    pub stored: u64,
    /// The most it holds: 0 for a device that holds no energy.
    pub capacity: u64,
}

/// A network over the last second: its rates in mJ per tick, averaged over the ticks it ran
/// since it was flooded, up to `READING_TICKS`. What was made and given by its batteries is what
/// was delivered, charged and lost: `made + discharged == delivered + charged + lost`, but for
/// the rounding of the averages.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct NetReading {
    /// What its producers made, the free energy nobody used included.
    pub made: u64,
    /// What its consumers asked for.
    pub asked: u64,
    /// What its consumers got.
    pub delivered: u64,
    pub charged: u64,
    pub discharged: u64,
    /// The free energy nobody used (a turbine turning for nothing).
    pub lost: u64,
    /// mJ held by its batteries now, and the most they hold.
    pub stored: u64,
    pub capacity: u64,
    /// What its consumers got of what they asked for, in thousandths: 1000 when they asked
    /// nothing.
    pub satisfaction: u16,
    pub producers: u32,
    pub storages: u32,
    pub consumers: u32,
    pub conductors: u32,
    /// Over `MAX_NET_NODES`: nothing moves in it.
    pub too_big: bool,
}

/// The ticks a reading averages over: a second.
pub const READING_TICKS: usize = crate::TICKS_PER_SECOND as usize;
