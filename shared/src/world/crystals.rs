//! The gravity crystals (`docs/superpowers/specs/2026-12-04-gravity-crystals-design.md`).
//!
//! A crystal in the cell `c` is held by the block it faces, and pulls toward it. `ChunkMap`
//! indexes the crystals of its chunks.

use bevy::math::IVec3;

use super::signal::{facing, SignalKind};
use super::BlockData;
use crate::gravity::Gravity;

/// A gravity crystal of the world, as `ChunkMap` indexes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Crystal {
    pub cell: IVec3,
    /// Toward the block that holds it.
    pub pull: Gravity,
    /// Out while it receives a signal: then it has no field.
    pub lit: bool,
}

impl Crystal {
    /// The crystal `block` is, at `cell`, if it is one.
    pub fn of_block(cell: IVec3, block: &BlockData) -> Option<Self> {
        let Some(SignalKind::GravityCrystal { lit }) = block.id.signal_kind() else {
            return None;
        };
        let pull = Gravity::from_pull(facing(block))?;
        Some(Self { cell, pull, lit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::signal::state;
    use crate::world::{BlockDirection, BlockId};

    /// A crystal block held by the block a `pull` away from it.
    fn crystal_block(pull: Gravity, lit: bool) -> BlockData {
        let id = if lit {
            BlockId::GravityCrystal
        } else {
            BlockId::GravityCrystalOut
        };
        let (direction, level) = match pull {
            Gravity::Down => (BlockDirection::Front, state::DOWN),
            Gravity::Up => (BlockDirection::Front, state::UP),
            _ => (BlockDirection::toward(pull.pull()).unwrap(), 0),
        };
        BlockData {
            level,
            ..BlockData::new(id, direction)
        }
    }

    #[test]
    fn a_crystal_block_reads_as_its_pull_and_its_light() {
        for pull in Gravity::ALL {
            for lit in [true, false] {
                let cell = IVec3::new(1, 2, 3);
                assert_eq!(
                    Crystal::of_block(cell, &crystal_block(pull, lit)),
                    Some(Crystal { cell, pull, lit }),
                    "{pull:?}"
                );
            }
        }
        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
        assert_eq!(Crystal::of_block(IVec3::ZERO, &stone), None);
    }
}
