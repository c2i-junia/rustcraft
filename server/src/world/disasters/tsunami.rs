//! The tsunami on the server: the sea drawn back, the wave simulated over the real land, the
//! flood, and the sea put back.

use bevy::math::{IVec3, Vec2, Vec3};
use rand::Rng;
use shared::world::disasters::net::DisasterMsg;
use shared::world::disasters::DisasterSpec;
use shared::world::ChunkMap;

use super::edits::{EditStream, Patch};
use crate::world::data::ServerWorldMap;

/// Where a tsunami strikes for a player at `feet` looking along `facing`: the open sea ahead,
/// and the way to the coast; `None` without one.
pub fn place(
    _world: &ChunkMap,
    _feet: Vec3,
    _facing: Vec2,
    _distance: Option<f32>,
) -> Option<(IVec3, Vec2)> {
    None
}

/// What a tsunami remembers.
#[derive(Debug, Default)]
pub struct TsunamiState {}

impl TsunamiState {
    pub fn new(_spec: &DisasterSpec, _world: &ChunkMap) -> Self {
        Self {}
    }

    pub fn leftovers(&self) -> Vec<Patch> {
        Vec::new()
    }

    pub fn step(
        &mut self,
        _spec: &DisasterSpec,
        _map: &mut ServerWorldMap,
        _seconds: f32,
        _now: u64,
        _edits: &mut EditStream,
        _rng: &mut impl Rng,
    ) {
    }

    /// What a player who comes within reach must be told beyond the `Begin`.
    pub fn catch_up(&self, _spec: &DisasterSpec) -> Vec<DisasterMsg> {
        Vec::new()
    }

    /// What every player who knows of it must be told this tick.
    pub fn news(&mut self, _spec: &DisasterSpec, _now: u64) -> Vec<DisasterMsg> {
        Vec::new()
    }
}
