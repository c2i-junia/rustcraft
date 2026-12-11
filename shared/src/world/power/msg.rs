//! The messages of electricity (`PowerMsg`, in the envelope of the features), and what the
//! multimeter reads (`PowerSim::reading`): a device and its network, as the server answers a
//! player who aims one at an electrical block.

use bevy::math::{IVec3, Vec3};
use serde::{Deserialize, Serialize};

use super::{PowerKind, PowerLine, PowerStatus};
use crate::features::{ids, FeatureCodec};
use crate::vehicles::VehicleId;

/// The id of the messages of electricity: the module's.
pub const POWER_FEATURE: &str = ids::ELECTRICITY;

/// A message of electricity. Its variants were all declared at once, at version 1; version 2
/// names the vehicle of a probe and of a reading (`docs/rfcs/electricity-aboard.md`, A7).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum PowerMsg {
    /// Client to server: a multimeter aims at the block `at`, a cell of the grid of `vehicle`
    /// when it names one. Answered by a `Reading` when the player is within reach of an
    /// electrical block there, else dropped.
    Probe {
        at: IVec3,
        vehicle: Option<VehicleId>,
    },
    /// Server to client: what the multimeter reads.
    Reading(PowerReading),
    /// Server to client: every overhead line of the world, at join and when one changes.
    Lines(Vec<PowerLine>),
    /// Server to client: a Tesla coil's arc, from its top to what it struck.
    Arc { from: Vec3, to: Vec3 },
}

impl FeatureCodec for PowerMsg {
    const FEATURE: &'static str = POWER_FEATURE;
    const VERSION: u16 = 2;
}

/// What the multimeter reads of the electrical block at `at`, a cell of the grid of `vehicle`
/// when it names one: the device, and its network if it is in one (an open breaker, or a block
/// not flooded yet, is in none).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PowerReading {
    pub at: IVec3,
    pub vehicle: Option<VehicleId>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_power_message_reads_back_as_written() {
        let reading = PowerReading {
            at: IVec3::new(-3, 64, 12),
            vehicle: Some(VehicleId(7)),
            device: DeviceReading {
                kind: PowerKind::Battery,
                status: PowerStatus::Discharging,
                rate: -40_000,
                stored: 12_345,
                capacity: 400_000_000,
            },
            net: Some(NetReading {
                made: 75_000,
                asked: 40_000,
                satisfaction: 1000,
                storages: 1,
                too_big: true,
                ..Default::default()
            }),
        };
        let messages = [
            PowerMsg::Probe {
                at: IVec3::new(1, -2, 3),
                vehicle: None,
            },
            PowerMsg::Probe {
                at: IVec3::new(1, -2, 3),
                vehicle: Some(VehicleId(u64::MAX)),
            },
            PowerMsg::Reading(reading.clone()),
            PowerMsg::Reading(PowerReading {
                net: None,
                ..reading
            }),
            PowerMsg::Lines(vec![PowerLine {
                a: IVec3::ZERO,
                b: IVec3::new(30, 2, -7),
            }]),
            PowerMsg::Lines(Vec::new()),
            PowerMsg::Arc {
                from: Vec3::new(0.5, 66.0, 0.5),
                to: Vec3::new(-4.25, 64.5, 3.0),
            },
        ];
        for msg in messages {
            let envelope = msg.encode().unwrap();
            assert_eq!(envelope.feature, POWER_FEATURE);
            assert_eq!(PowerMsg::decode(&envelope).unwrap(), msg);
        }
    }
}
