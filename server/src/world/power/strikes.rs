//! Lightning rods (`docs/rfcs/electricity.md`, D9): a strike the weather draws near a rod that
//! sees the sky lands on the rod instead, and its energy goes into the batteries of its network.

use bevy::prelude::*;

use super::Power;
use crate::world::data::ServerWorldMap;

/// How far from where a strike was drawn a rod draws it to itself, in blocks.
pub const ROD_REACH: f32 = 64.0;
/// The sound of a strike a rod caught, heard from the rod.
pub const STRIKE_SOUND: &str = "power/strike";

/// The rod a strike drawn at `at` lands on instead, if one within `ROD_REACH` of it sees the
/// sky (`PowerSim::nearest_rod`): that rod takes it (`PowerSim::strike`).
pub fn rod_takes_strike(map: &mut ServerWorldMap, power: &mut Power, at: IVec3) -> Option<IVec3> {
    let rod = power.sim.nearest_rod(&map.chunks, at, ROD_REACH)?;
    let stored = power.sim.strike(&mut map.chunks, rod);
    debug!("The lightning rod at {rod} took a strike: {stored} mJ stored");
    Some(rod)
}
