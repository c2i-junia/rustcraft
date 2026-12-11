//! The ergol of a ship (`docs/rfcs/space-living.md`, 5.2): its rocket nozzles burn it from its
//! ergol tanks, each of which holds `TANK_ERGOL`. Ergol is poured into a tank by a right click
//! with an ergol in the hand, as fuel is poured into an engine (`fuel`), and weighs: each tank
//! weighs its block's mass plus its share of the ergol aboard (`mass::mass_report`).

use super::parts::PartKind;
use super::Vehicle;
use crate::players::Player;
use crate::world::{BlockId, ItemId};

/// The ergol one ergol item pours into a tank.
pub const ERGOL_PER_ITEM: f32 = 400.0;
/// The ergol one tank holds: ten ergol items.
pub const TANK_ERGOL: f32 = 4000.0;
/// What the ergol of a full tank weighs, in blocks of water: a full tank is far heavier than an
/// empty one.
pub const TANK_FULL_MASS: f32 = 20.0;

/// Whether a block of a vehicle holds ergol: an ergol tank.
pub fn is_tank(id: BlockId) -> bool {
    PartKind::of(id) == Some(PartKind::Tank)
}

/// How many ergol tanks `vehicle` has.
pub fn tanks(vehicle: &Vehicle) -> usize {
    vehicle
        .blocks()
        .filter(|(_, block)| is_tank(block.id))
        .count()
}

/// The most ergol `vehicle` holds: `TANK_ERGOL` a tank.
pub fn capacity(vehicle: &Vehicle) -> f32 {
    tanks(vehicle) as f32 * TANK_ERGOL
}

/// What `ergol` weighs, in blocks of water.
pub fn mass_of(ergol: f32) -> f32 {
    ergol.max(0.0) / TANK_ERGOL * TANK_FULL_MASS
}

/// Pours the ergol in the slot `slot` of `player` into the tanks of `vehicle`, when it fits
/// under their capacity: it leaves the slot, but for a player in Creative. Returns whether it
/// poured.
pub fn pour(vehicle: &mut Vehicle, player: &mut Player, slot: u32) -> bool {
    let Some(stack) = player.inventory.inner.get(&slot).copied() else {
        return false;
    };
    if stack.item_id != ItemId::Ergol || vehicle.ergol() + ERGOL_PER_ITEM > capacity(vehicle) {
        return false;
    }
    vehicle.set_ergol(vehicle.ergol() + ERGOL_PER_ITEM);
    if !player.game_mode.is_creative() {
        player.inventory.remove_item_from_stack(slot, 1);
    }
    true
}

#[cfg(test)]
mod tests {
    use bevy::math::IVec3;

    use super::*;
    use crate::players::game_mode::GameMode;
    use crate::vehicles::VehiclePose;
    use crate::world::{BlockData, BlockDirection, ItemStack};

    fn tank_ship(tanks: i32) -> Vehicle {
        Vehicle::from_blocks(
            (0..tanks).map(|x| {
                (
                    IVec3::new(x, 0, 0),
                    BlockData::new(BlockId::ErgolTank, BlockDirection::Front),
                )
            }),
            VehiclePose::default(),
        )
    }

    fn holding(item: ItemId, nb: u32) -> Player {
        let mut player = Player {
            game_mode: GameMode::Survival,
            ..Default::default()
        };
        player.inventory.inner.insert(
            0,
            ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb,
            },
        );
        player
    }

    /// The bugs caught: ergol poured past what the tanks hold, or that weighs nothing.
    #[test]
    fn ergol_poured_fills_the_tanks_up_to_their_capacity_and_weighs() {
        let mut ship = tank_ship(1);
        let dry = ship.mass().mass;
        let mut player = holding(ItemId::Ergol, 64);
        let mut poured = 0;
        while pour(&mut ship, &mut player, 0) {
            poured += 1;
            assert!(poured < 1000, "the tank never fills");
        }
        assert!(poured > 0);
        assert!(ship.ergol() <= capacity(&ship));
        assert_eq!(player.inventory.inner[&0].nb, 64 - poured);
        assert!(ship.mass().mass > dry, "the full tank weighs more");
        // two tanks hold twice as much
        let mut twice = tank_ship(2);
        let mut player = holding(ItemId::Ergol, 64);
        let mut more = 0;
        while pour(&mut twice, &mut player, 0) {
            more += 1;
        }
        assert_eq!(more, poured * 2);
    }

    #[test]
    fn what_is_not_ergol_or_a_ship_without_a_tank_takes_none() {
        let mut ship = tank_ship(1);
        let mut player = holding(ItemId::Coal, 1);
        assert!(!pour(&mut ship, &mut player, 0));
        let mut bare = tank_ship(0);
        let mut player = holding(ItemId::Ergol, 1);
        assert!(!pour(&mut bare, &mut player, 0));
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }
}
