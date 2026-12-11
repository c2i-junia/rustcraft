//! Lightning rods (`docs/rfcs/electricity.md`, D9): a strike the weather draws near a rod that
//! sees the sky lands on the rod instead, and its energy goes into the batteries of its network.

use bevy::prelude::*;
use shared::world::SkyWell;

use super::Power;
use crate::world::data::ServerWorldMap;

/// How far from where a strike was drawn a rod draws it to itself, in blocks.
pub const ROD_REACH: f32 = 64.0;
/// The sound of a strike a rod caught, heard from the rod: the spark of the spells, until
/// electricity has sounds of its own.
pub const STRIKE_SOUND: &str = "spells/spark_hit";

/// The rod a strike drawn at `at` lands on instead, if one within `ROD_REACH` of it sees the
/// sky under no veil of `wells` (`PowerSim::nearest_rod`): that rod takes it
/// (`PowerSim::strike`).
pub fn rod_takes_strike(
    map: &mut ServerWorldMap,
    power: &mut Power,
    at: IVec3,
    wells: &[SkyWell],
) -> Option<IVec3> {
    let rod = power.sim.nearest_rod(&map.chunks, at, ROD_REACH, wells)?;
    let stored = power.sim.strike(&mut map.chunks, rod);
    debug!("The lightning rod at {rod} took a strike: {stored} mJ stored");
    Some(rod)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sound the client cannot load holds one of its slots for good (`rc_audio`): the server
    /// names only sounds the game has.
    #[test]
    fn the_sound_of_a_strike_a_rod_takes_is_a_file_of_the_game() {
        let file = shared::paths::source_assets().join(format!("sounds/{STRIKE_SOUND}.ogg"));
        assert!(file.is_file(), "missing {}", file.display());
    }
}
