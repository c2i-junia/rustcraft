//! Electricity on the server (`docs/rfcs/electricity.md`): the server runs the power networks
//! of the world (`shared::world::power::PowerSim`) once per world tick, after the funnels have fed
//! the generators and before the TNT. It feeds the sim the chunks loaded and the blocks changed,
//! and wakes the gauges beside the batteries whose fullness changed. What the sim changes (a
//! generator lit, a cable live, a battery's bars, a furnace's items) reaches the clients as block
//! updates and with the open furnace, and is saved with its chunk.

use bevy::prelude::*;
use shared::features::ids;
use shared::world::power::{PowerContext, PowerSim};
use shared::world::signal::daylight;
use shared::TICKS_PER_SECOND;

use super::data::ServerWorldMap;
use super::signal::Signal;
use super::weather::ServerWeather;
use crate::init::ServerTime;
use crate::modules::{gate_sets, ServerModule};
use crate::network::dispatcher::FeatureSet;

/// The power networks of the world being played.
#[derive(Resource, Default)]
pub struct Power {
    pub sim: PowerSim,
    /// The multimeters aiming at a block, by client, to answer at the end of the tick (lot 2).
    pub probes: Vec<(u64, IVec3)>,
}

/// Electricity: the power networks, gated by the official module `rustcraft:electricity`, which
/// needs engineering (the signal stops its devices, a gauge reads a battery).
pub struct PowerModule;

impl ServerModule for PowerModule {
    fn id(&self) -> &'static str {
        "electricity"
    }

    fn depends_on(&self) -> &'static [&'static str] {
        &["engineering"]
    }

    fn feature(&self) -> Option<&'static str> {
        Some(ids::ELECTRICITY)
    }

    fn sets(&self) -> &'static [FeatureSet] {
        &[FeatureSet::Power]
    }

    fn build(&self, app: &mut App) {
        gate_sets(app, self.sets(), self.feature());
    }
}

/// A world tick of the power networks: the chunks loaded and the blocks changed since the last
/// one, the networks they reach flooded again, then the balance of every network.
pub fn power_system(
    mut power: ResMut<Power>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    weather: Res<ServerWeather>,
    signal: Option<ResMut<Signal>>,
) {
    shared::perf_scope!("server.power");
    let map = &mut *world_map;
    let chunks = &mut map.chunks;
    let sim = &mut power.sim;
    // A world just loaded: its chunks loaded so far are looked at, those to come as they come
    if !chunks.keeps_power_loaded_chunks() {
        *sim = PowerSim::default();
        chunks.keep_power_loaded_chunks();
        let mut loaded: Vec<IVec3> = chunks.chunk_positions().collect();
        loaded.sort_by_key(|c| (c.x, c.y, c.z));
        for chunk_pos in loaded {
            sim.load_chunk(chunks, chunk_pos);
        }
    }
    for chunk_pos in chunks.take_power_loaded_chunks() {
        sim.load_chunk(chunks, chunk_pos);
    }
    for pos in chunks.take_power_changed_blocks() {
        sim.notify(chunks, pos);
    }
    // there is no hook for a chunk unloaded
    if time.0.is_multiple_of(TICKS_PER_SECOND) {
        sim.check_unloaded(chunks);
    }
    sim.rebuild(chunks);
    let context = PowerContext {
        tick: time.0,
        daylight: daylight(map.day_frozen_at.unwrap_or(time.0)),
        weather: weather.kind,
    };
    let effects = sim.step(chunks, &context);
    if let Some(mut signal) = signal {
        for pos in effects.gauges {
            signal.sim.notify_container(chunks, pos);
        }
    }
}
