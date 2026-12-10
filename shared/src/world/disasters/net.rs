//! What the server tells the clients of the disasters: the feature message
//! `rustcraft:disasters`, sent to the players within `MESSAGE_RANGE` of one.

use serde::{Deserialize, Serialize};

use super::debris::DebrisLaunch;
use super::tsunami::GRID;
use super::{DisasterId, DisasterSpec};
use crate::features::FeatureCodec;

pub const DISASTERS_FEATURE: &str = "rustcraft:disasters";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DisasterMsg {
    /// A disaster starts, or runs when the player comes within reach of it.
    Begin(DisasterSpec),
    /// Blocks it threw.
    Debris(Vec<DebrisLaunch>),
    /// The ground of a tsunami's domain, sent once after its `Begin` (`pack_bed`).
    TsunamiBed {
        id: DisasterId,
        sea_level: i16,
        bed: Vec<u8>,
    },
    /// The water of a tsunami at the real-time tick `tick` (`pack_depths`), twice a second.
    TsunamiKeyframe {
        id: DisasterId,
        tick: u64,
        depth: Vec<u8>,
    },
    /// It is over: it ended, or it was settled at once (`/disaster stop`).
    End { id: DisasterId, settled: bool },
}

impl FeatureCodec for DisasterMsg {
    const FEATURE: &'static str = DISASTERS_FEATURE;
}

/// The heights of the ground of a domain, one per cell, packed: whole blocks, compressed.
pub fn pack_bed(bed: &[f32]) -> Vec<u8> {
    let raw: Vec<u8> = bed
        .iter()
        .flat_map(|&height| (height.round() as i16).to_le_bytes())
        .collect();
    lz4::block::compress(&raw, None, true).unwrap_or_default()
}

pub fn unpack_bed(packed: &[u8]) -> Option<Vec<f32>> {
    let raw = lz4::block::decompress(packed, None).ok()?;
    (raw.len() == GRID * GRID * 2).then(|| {
        raw.as_chunks::<2>()
            .0
            .iter()
            .map(|pair| f32::from(i16::from_le_bytes(*pair)))
            .collect()
    })
}

/// The depths of the water of a domain, one per cell, packed: quarters of a block up to 63.75,
/// compressed (most cells are dry or level sea).
pub fn pack_depths(depth: &[f32]) -> Vec<u8> {
    let raw: Vec<u8> = depth
        .iter()
        .map(|&depth| (depth * 4.0).round().clamp(0.0, 255.0) as u8)
        .collect();
    lz4::block::compress(&raw, None, true).unwrap_or_default()
}

pub fn unpack_depths(packed: &[u8]) -> Option<Vec<f32>> {
    let raw = lz4::block::decompress(packed, None).ok()?;
    (raw.len() == GRID * GRID).then(|| raw.iter().map(|&q| f32::from(q) / 4.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bed_and_depths_read_back_within_their_step() {
        let bed: Vec<f32> = (0..GRID * GRID).map(|i| (i % 97) as f32 - 20.0).collect();
        assert_eq!(unpack_bed(&pack_bed(&bed)).unwrap(), bed);
        let depth: Vec<f32> = (0..GRID * GRID).map(|i| (i % 50) as f32 * 0.3).collect();
        let back = unpack_depths(&pack_depths(&depth)).unwrap();
        assert!(back.iter().zip(&depth).all(|(a, b)| (a - b).abs() <= 0.125));
    }

    #[test]
    fn the_messages_read_back() {
        let msg = DisasterMsg::End {
            id: DisasterId(3),
            settled: true,
        };
        assert_eq!(DisasterMsg::decode(&msg.encode().unwrap()).unwrap(), msg);
    }
}
