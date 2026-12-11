//! The air regenerator (`docs/rfcs/electricity-aboard.md`, A12): a consumer that turns power
//! into the air of the sealed room it breathes into (`rooms::generator_cell`: its front first),
//! slower than an air generator burns ice. Its cell (`PowerCell`) is shared by the two passes of
//! a world tick: the power step delivers energy into it (`energy`), then the rooms, after every
//! block change of the tick (`server::world::rooms`), turn that energy into air and note what
//! they found of the room (`timer`, a `RegenRoom`), which the next tick's want reads. What the
//! room cannot take stays in the cell for later: nothing is lost. `depth` keeps the air of its
//! room, rounded, for a room found anew, as an air generator's `Furnace::cook` does, and `work`
//! the cell it breathed into then (`kept_air`).

use bevy::math::IVec3;

use super::{PowerCell, PowerStatus};
use crate::world::rooms::AIR_PER_TICK;
use crate::world::ChunkMap;

/// The cells' worth of air a regenerator adds to its room per tick at its full rate: half of
/// what an air generator burning ice adds, so that ice stays worth fetching.
pub const REGEN_AIR_PER_TICK: f32 = AIR_PER_TICK / 2.0;

/// What the rooms found of a regenerator's room, kept in its cell's `timer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegenRoom {
    /// No sealed room: walled in, under the open air that is breathed, in a room open to the
    /// void, or not looked at yet.
    NotSealed,
    /// A sealed room that takes air.
    Takes,
    /// A sealed room full of air.
    Full,
}

impl RegenRoom {
    /// What `cell` says of its regenerator's room.
    pub fn of(cell: &PowerCell) -> Self {
        match cell.timer {
            1 => Self::Takes,
            2 => Self::Full,
            _ => Self::NotSealed,
        }
    }

    /// Notes it in `cell`.
    pub fn mark(self, cell: &mut PowerCell) {
        cell.timer = match self {
            Self::NotSealed => 0,
            Self::Takes => 1,
            Self::Full => 2,
        };
    }
}

/// What a regenerator of `rate` whose cell is `cell` asks this tick, or why it asks nothing:
/// while its room takes air, its rate less the energy it holds not yet turned into air.
pub fn want(cell: &PowerCell, rate: u64) -> Result<u64, PowerStatus> {
    match RegenRoom::of(cell) {
        RegenRoom::NotSealed => Err(PowerStatus::NotSealed),
        RegenRoom::Full => Err(PowerStatus::Full),
        RegenRoom::Takes => Ok(rate.saturating_sub(cell.energy)),
    }
}

/// Keeps in the cell of the regenerator at `pos` the energy `got` it was delivered, for the
/// rooms to turn into air.
pub(super) fn deliver(world: &mut ChunkMap, pos: IVec3, got: u64) {
    if got == 0 {
        return;
    }
    if let Some(cell) = world.power_cell_mut(pos) {
        cell.energy = cell.energy.saturating_add(got);
    }
}

/// The air a regenerator's `cell` kept of its room, for that room found anew through `vent`:
/// none when it was kept through another cell, as when its vent was walled up and it now
/// breathes into another room, or its cell was carried elsewhere.
pub fn kept_air(cell: &PowerCell, vent: IVec3) -> f32 {
    if cell.work == vent_key(vent) {
        f32::from(cell.depth)
    } else {
        0.0
    }
}

/// Keeps in a regenerator's `cell` `air`, the air of the room it breathes into through `vent`.
pub fn keep_air(cell: &mut PowerCell, vent: IVec3, air: f32) {
    cell.depth = air.round() as u16;
    cell.work = vent_key(vent);
}

/// What a regenerator's cell keeps of its vent: the low 21 bits of each coordinate, and a bit
/// set, so that no two vents less than two million blocks apart share it and a cell that kept
/// nothing (0) matches none.
fn vent_key(vent: IVec3) -> u64 {
    const BITS: u32 = 21;
    let [x, y, z] = vent
        .to_array()
        .map(|c| u64::from(c as u32) & ((1 << BITS) - 1));
    1 << 63 | x | y << BITS | z << (2 * BITS)
}

/// Turns the energy a regenerator of `rate` holds (`cell.energy`) into air for a sealed room of
/// `cells` cells that holds `air`: `REGEN_AIR_PER_TICK` for a tick's worth of its rate, as much
/// as the room has room for; the energy of the rest stays in the cell. The room's air after.
pub fn breathe(cell: &mut PowerCell, rate: u64, air: f32, cells: f32) -> f32 {
    if rate == 0 || cell.energy == 0 {
        return air;
    }
    let per_mj = REGEN_AIR_PER_TICK / rate as f32;
    let made = cell.energy as f32 * per_mj;
    let room = (cells - air).max(0.0);
    if made <= room {
        cell.energy = 0;
        return air + made;
    }
    let spent = ((room / per_mj).round() as u64).min(cell.energy);
    cell.energy -= spent;
    air + room
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u64 = 1000;

    fn holding(energy: u64, room: RegenRoom) -> PowerCell {
        let mut cell = PowerCell {
            energy,
            ..PowerCell::default()
        };
        room.mark(&mut cell);
        cell
    }

    #[test]
    fn a_regenerator_asks_only_while_its_room_takes_air_and_says_why_not() {
        assert_eq!(
            want(&holding(0, RegenRoom::NotSealed), RATE),
            Err(PowerStatus::NotSealed)
        );
        assert_eq!(
            want(&holding(0, RegenRoom::Full), RATE),
            Err(PowerStatus::Full)
        );
        assert_eq!(want(&holding(0, RegenRoom::Takes), RATE), Ok(RATE));
        // what it holds not yet turned into air is asked no more
        assert!(want(&holding(RATE / 4, RegenRoom::Takes), RATE).is_ok_and(|asked| asked < RATE));
        assert_eq!(PowerCell::default(), holding(0, RegenRoom::NotSealed));
    }

    #[test]
    fn a_regenerator_makes_air_by_the_energy_it_got_and_keeps_what_a_full_room_cannot_take() {
        // a tick at its rate, and one at half of it
        let mut fed = holding(RATE, RegenRoom::Takes);
        let mut starved = holding(RATE / 2, RegenRoom::Takes);
        let cells = 1000.0;
        let fed_air = breathe(&mut fed, RATE, 0.0, cells);
        let starved_air = breathe(&mut starved, RATE, 0.0, cells);
        assert!(starved_air > 0.0 && starved_air < fed_air);
        assert!((fed_air - 2.0 * starved_air).abs() < 1e-3);
        assert_eq!((fed.energy, starved.energy), (0, 0));
        // a room nearly full takes what it has room for, the rest stays
        let mut cell = holding(RATE, RegenRoom::Takes);
        let air = breathe(&mut cell, RATE, cells - fed_air / 4.0, cells);
        assert_eq!(air, cells);
        assert!(cell.energy > 0 && cell.energy < RATE);
        // and is turned into air once the room takes it again
        let air = breathe(&mut cell, RATE, 0.0, cells);
        assert!((air + fed_air / 4.0 - fed_air).abs() < 1e-2, "{air}");
        assert_eq!(cell.energy, 0);
    }

    #[test]
    fn a_regenerator_gives_the_air_it_kept_only_to_the_room_of_the_vent_it_kept_it_through() {
        let vent = IVec3::new(-3, 1500, 7);
        let mut cell = PowerCell::default();
        assert_eq!(kept_air(&cell, vent), 0.0);
        assert_eq!(kept_air(&cell, IVec3::ZERO), 0.0);
        keep_air(&mut cell, vent, 40.0);
        assert_eq!(kept_air(&cell, vent), 40.0);
        // through any other cell beside it, or far away
        for other in [
            vent + IVec3::X,
            vent - IVec3::Y,
            vent + IVec3::new(0, 0, 1 << 20),
        ] {
            assert_eq!(kept_air(&cell, other), 0.0, "{other}");
        }
    }
}
