//! Electricity on the server (`docs/rfcs/electricity.md`): the server runs the power networks
//! of the world (`shared::world::power::PowerSim`) once per world tick, after the funnels have fed
//! the generators and before the TNT. It feeds the sim the chunks loaded and the blocks changed,
//! and wakes the gauges beside the batteries whose fullness changed. What the sim changes (a
//! generator lit, a cable live, a battery's bars, a furnace's items) reaches the clients as block
//! updates and with the open furnace, and is saved with its chunk. What the drills dig goes into
//! their containers, and a drill broken takes its pipe away (`drill`); the Tesla coils charged
//! strike the hostile mobs near them (`tesla`). The overhead lines of a pole gone are cut, those
//! tied to no pole in a chunk loaded dropped, and the clients told of the lines (`lines`). At the end of the tick it answers the multimeters
//! that aimed at a block (`PowerMsg::Probe`) with what they read, of the world or aboard a
//! vehicle.
//!
//! Each vehicle's grid has networks of its own, stepped right after the world's (`aboard`). A
//! ship plug resting against a shore socket carries the socket's power into its vehicle's
//! networks (`plug`).

pub mod aboard;
pub mod drill;
pub mod lines;
pub mod plug;
pub mod strikes;
pub mod tesla;

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::{ids, FeatureCodec};
use shared::messages::{FeatureMessage, ServerToClientMessage};
use shared::players::blocks::INTERACTION_DISTANCE;
use shared::vehicles::VehicleId;
use shared::world::power::{PowerContext, PowerMsg, PowerReading, PowerSim};
use shared::world::signal::daylight;
use shared::world::WorldRules;
use shared::TICKS_PER_SECOND;

use super::data::ServerWorldMap;
use super::flow::LiquidFlow;
use super::signal::Signal;
use super::weather::ServerWeather;
use crate::init::ServerTime;
use crate::modules::{gate_sets, ServerModule};
use crate::network::dispatcher::FeatureSet;
use crate::network::extensions::SendGameMessageExtension;

/// How far from a player's eyes the centre of a block its multimeter reads may be: the reach of
/// its hands, and a block more for one who moved since it aimed.
const PROBE_REACH: f32 = INTERACTION_DISTANCE + 1.0;

/// The power networks of the world being played.
#[derive(Resource, Default)]
pub struct Power {
    pub sim: PowerSim,
    /// The networks of each vehicle's grid (`docs/rfcs/electricity-aboard.md`, A1), stepped by
    /// `aboard::vehicle_power_system`: dropped with their vehicle, never saved.
    pub vehicles: HashMap<VehicleId, PowerSim>,
    /// The multimeters aiming at a block, by client, to answer at the end of the tick: the last
    /// probe of each client only, with the vehicle whose grid holds the block, if one.
    pub probes: Vec<(u64, Option<VehicleId>, IVec3)>,
    /// Where the pipes of drills broken go on down into a chunk not loaded: they are taken away
    /// once it is (`drill::pull_pipe`). Not saved.
    pub pulls: Vec<IVec3>,
    /// The ship plugs plugged into a shore socket this tick (`plug::links`), found before the
    /// world's step and stepped with their vehicles'; the next tick's are found from them.
    pub links: Vec<plug::PlugLink>,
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

    fn handle_feature_message(
        &self,
        client_id: u64,
        msg: &FeatureMessage,
        world: &mut World,
    ) -> bool {
        if msg.feature != PowerMsg::FEATURE {
            return false;
        }
        match PowerMsg::decode(msg) {
            Ok(PowerMsg::Probe { at, vehicle }) => {
                if let Some(mut power) = world.get_resource_mut::<Power>() {
                    // a client that sends many in a tick is answered once
                    power.probes.retain(|&(id, ..)| id != client_id);
                    power.probes.push((client_id, vehicle, at));
                }
            }
            Ok(_) => debug!("Client {client_id} sent a power message only the server sends"),
            Err(err) => debug!("Client {client_id}: {err}"),
        }
        true
    }
}

/// A world tick of the power networks: the chunks loaded and the blocks changed since the last
/// one, the networks they reach flooded again, then the balance of every network; and the
/// answers to the multimeters.
pub fn power_system(
    mut power: ResMut<Power>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    weather: Res<ServerWeather>,
    mut signal: Option<ResMut<Signal>>,
    mut flow: Option<ResMut<LiquidFlow>>,
    rules: Option<Res<WorldRules>>,
    mut server: ResMut<RenetServer>,
) {
    shared::perf_scope!("server.power");
    let map = &mut *world_map;
    let chunks = &mut map.chunks;
    let power = &mut *power;
    let sim = &mut power.sim;
    // A world just loaded: its chunks loaded so far are looked at, those to come as they come
    if !chunks.keeps_power_loaded_chunks() {
        *sim = PowerSim::default();
        power.pulls.clear();
        power.vehicles.clear();
        power.links.clear();
        chunks.keep_power_loaded_chunks();
        let mut loaded: Vec<IVec3> = chunks.chunk_positions().collect();
        loaded.sort_by_key(|c| (c.x, c.y, c.z));
        lines::drop_loose_power_lines(chunks, &loaded);
        for chunk_pos in loaded {
            sim.load_chunk(chunks, chunk_pos);
        }
    }
    let loaded = chunks.take_power_loaded_chunks();
    lines::drop_loose_power_lines(chunks, &loaded);
    for chunk_pos in loaded {
        sim.load_chunk(chunks, chunk_pos);
    }
    let changed = chunks.take_power_changed_blocks();
    // the lines of a pole gone, whatever took it away, each giving its spool back
    let cut = lines::cut_power_lines(chunks, &changed);
    lines::drop_spools(&cut, &mut map.dropped_items, &mut rand::thread_rng());
    for pos in changed {
        sim.notify(chunks, pos);
    }
    // there is no hook for a chunk unloaded
    if time.0.is_multiple_of(TICKS_PER_SECOND) {
        sim.check_unloaded(chunks);
    }
    sim.rebuild(chunks);
    // a drill digs no more than a blast breaks: nothing while blasts break nothing
    let shields = if rules.as_ref().is_none_or(|rules| rules.blast_breaking) {
        map.tnt.shields.clone()
    } else {
        vec![(IVec3::MIN, IVec3::MAX)]
    };
    let drilling = rules.is_none_or(|rules| rules.drilling);
    let mut context = context(map, &time, &weather, shields, drilling);
    // the ship plugs resting against a shore socket: each socket asks for the room of its plug's
    // buffer, and what it is delivered goes there, for the vehicles' step right after
    power.links = plug::links(&map.chunks, &power.vehicles, &power.links);
    context.sockets = plug::rooms(&map.chunks, &power.links);
    let effects = power.sim.step(&mut map.chunks, &context);
    plug::deliver(&mut map.chunks, &power.links, &effects.socketed);
    let chunks = &mut map.chunks;
    if let Some(signal) = signal.as_mut() {
        for &pos in &effects.gauges {
            signal.sim.notify_container(chunks, pos);
        }
    }
    for dug in &effects.dug {
        drill::deliver(map, dug);
        // the drill filled its containers after the signal read those of the tick
        if let Some(signal) = signal.as_mut() {
            for step in shared::world::power::drill::OUTPUTS {
                signal.sim.notify_container(&map.chunks, dug.drill + step);
            }
        }
    }
    let mut pulls = std::mem::take(&mut power.pulls);
    pulls.extend(effects.drills_gone.iter().map(|&gone| gone - IVec3::Y));
    power.pulls = pulls
        .into_iter()
        .filter_map(|from| drill::pull_pipe(map, from))
        .collect();
    if !effects.tesla_ready.is_empty() {
        let targets = tesla::targets(map);
        let mut rng = rand::thread_rng();
        for &coil in effects.tesla_ready.iter().take(tesla::MOST_LOOKS) {
            tesla::zap(map, &mut server, coil, &targets, &mut rng);
        }
    }
    // The liquids and the signal ran before it, and the blocks changed are broadcast and
    // forgotten at the end of the tick: what it changed (a cell dug, pipe laid or taken away, a
    // device lit) is told to them, for a shaft dug beside water to fill
    let changed = map.chunks.power_changed_blocks();
    if let Some(flow) = flow.as_mut() {
        flow.wake(&map.chunks, changed.iter().copied());
    }
    if let Some(signal) = signal.as_mut() {
        for &pos in &changed {
            signal.sim.notify(&map.chunks, pos);
        }
    }
    answer_probes(power, map, &mut server);
}

/// What the world is like this world tick for the power networks of `map`, the drills kept out
/// of `shields`.
fn context(
    map: &ServerWorldMap,
    time: &ServerTime,
    weather: &ServerWeather,
    shields: Vec<(IVec3, IVec3)>,
    drilling: bool,
) -> PowerContext {
    let day = map.day_frozen_at.unwrap_or(time.0);
    PowerContext {
        tick: time.0,
        day,
        daylight: daylight(day),
        weather: weather.kind,
        shields,
        drilling,
        sockets: Default::default(),
    }
}

/// Sends each multimeter that aimed at a block this tick what it reads there, when its player is
/// within `PROBE_REACH` of an electrical block of the world, or of the grid of the vehicle it
/// names (as its networks were at their last step); drops the others. The client never reads
/// its own.
fn answer_probes(power: &mut Power, map: &ServerWorldMap, server: &mut RenetServer) {
    for (client_id, vehicle, at) in std::mem::take(&mut power.probes) {
        let Some(player) = map.players.get(&client_id) else {
            continue;
        };
        let centre = at.as_vec3() + Vec3::splat(0.5);
        let read = match vehicle {
            None => Some((centre, power.sim.reading(&map.chunks, at))),
            Some(id) => map.chunks.vehicles().get(id).map(|aboard| {
                let reading = power
                    .vehicles
                    .get(&id)
                    .and_then(|sim| sim.reading(&aboard.grid, at))
                    .map(|reading| PowerReading {
                        vehicle: Some(id),
                        ..reading
                    });
                (aboard.pose.to_world(centre), reading)
            }),
        };
        let Some((centre, reading)) = read else {
            continue;
        };
        if player.eye_position().distance(centre) > PROBE_REACH {
            continue;
        }
        let Some(reading) = reading else {
            continue;
        };
        match PowerMsg::Reading(reading).encode() {
            Ok(msg) => server.send_game_message(client_id, ServerToClientMessage::Feature(msg)),
            Err(err) => error!("{err}"),
        }
    }
}
