//! The power networks aboard the vehicles (`docs/rfcs/electricity-aboard.md`): one sim per
//! vehicle (`Power::vehicles`), stepped right after the world's in the same world tick, with the
//! world's daylight and weather, its panels reading the world at the vehicle's pose
//! (`shared::world::power::step_vehicle`). Nothing of the world's effects of a step runs for
//! them: no gauge, no liquid, no signal, no drill, no strike, no Tesla coil.

use bevy::prelude::*;

use super::{context, Power};
use crate::init::ServerTime;
use crate::world::data::ServerWorldMap;
use crate::world::weather::ServerWeather;

/// A world tick of the networks of every vehicle; the sims of the vehicles gone are dropped.
pub fn vehicle_power_system(
    mut power: ResMut<Power>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<ServerTime>,
    weather: Res<ServerWeather>,
) {
    let map = &mut *world_map;
    let power = &mut *power;
    if map.chunks.vehicles().is_empty() {
        power.vehicles.clear();
        return;
    }
    shared::perf_scope!("server.power.vehicles");
    // no drill digs aboard whatever the rule (`NotOnVehicles`), which then shows
    let context = context(map, &time, &weather, Vec::new(), true);
    // taken out of the world for the time of their step, which reads the world around them
    let mut vehicles = std::mem::take(map.chunks.vehicles_mut());
    power.vehicles.retain(|id, _| vehicles.contains(*id));
    for (id, vehicle) in vehicles.iter_mut() {
        shared::world::power::step_vehicle(&mut power.vehicles, id, vehicle, &map.chunks, &context);
    }
    *map.chunks.vehicles_mut() = vehicles;
}
