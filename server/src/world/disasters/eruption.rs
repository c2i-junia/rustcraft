//! The eruption on the server: the cone that grows, the vent, the lava, the bombs, the surges
//! and the ash.

use bevy::math::IVec3;
use rand::Rng;
use shared::world::disasters::debris::DebrisLaunch;
use shared::world::disasters::DisasterSpec;
use shared::world::ChunkMap;

use super::edits::{EditStream, Patch};
use crate::world::data::ServerWorldMap;

/// What an eruption remembers.
#[derive(Debug, Default)]
pub struct EruptionState {}

impl EruptionState {
    pub fn new(_spec: &DisasterSpec, _world: &ChunkMap) -> Self {
        Self {}
    }

    /// What must change for it to be settled now.
    pub fn leftovers(&self) -> Vec<Patch> {
        Vec::new()
    }

    /// One world tick; the column a lightning strikes, if one does.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        _spec: &DisasterSpec,
        _map: &mut ServerWorldMap,
        _seconds: f32,
        _now: u64,
        _room: usize,
        _edits: &mut EditStream,
        _thrown: &mut Vec<DebrisLaunch>,
        _launched: &mut u32,
        _rng: &mut impl Rng,
    ) -> Option<IVec3> {
        None
    }
}
