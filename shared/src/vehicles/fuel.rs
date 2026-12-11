//! The fuel of a vehicle (`docs/rfcs/vehicles.md`, Fuel): its engines and thrusters burn what
//! a furnace burns, an engine at a furnace's rate at full power, and so do its combustion
//! generators, for what their networks use (`docs/rfcs/electricity-aboard.md`, A6); a right
//! click on one of them with a fuel in the hand pours it into the vehicle's tank.

use super::parts::PartKind;
use super::Vehicle;
use crate::players::Player;
use crate::world::furnace::{fuel_remains, fuel_ticks};
use crate::world::{BlockId, ItemStack};

/// The most fuel a vehicle holds, in ticks of a furnace's burning: twenty coals.
pub const MAX_FUEL: f32 = 32_000.0;

/// Whether a block of a vehicle burns fuel, and takes it in: an engine, a thruster or a
/// combustion generator.
pub fn is_burner(id: BlockId) -> bool {
    matches!(
        PartKind::of(id),
        Some(PartKind::Engine | PartKind::Thruster)
    ) || id.power() == Some(crate::world::power::PowerKind::Generator)
}

/// Whether `vehicle` has a block that burns fuel.
pub fn burns_fuel(vehicle: &Vehicle) -> bool {
    vehicle.blocks().any(|(_, block)| is_burner(block.id))
}

/// Pours one of the fuel in the slot `slot` of `player` into the tank of `vehicle`, when it
/// fits under `MAX_FUEL`: it leaves the slot, but for a player in Creative, and a lava bucket
/// leaves its bucket there. Returns whether it poured.
pub fn pour(vehicle: &mut Vehicle, player: &mut Player, slot: u32) -> bool {
    let Some(stack) = player.inventory.inner.get(&slot).copied() else {
        return false;
    };
    let Some(ticks) = fuel_ticks(stack.item_id) else {
        return false;
    };
    let ticks = f32::from(ticks);
    if vehicle.fuel + ticks > MAX_FUEL {
        return false;
    }
    vehicle.fuel += ticks;
    if !player.game_mode.is_creative() {
        player.inventory.remove_item_from_stack(slot, 1);
        if let Some(remains) = fuel_remains(stack.item_id) {
            player.inventory.inner.insert(
                slot,
                ItemStack {
                    item_id: remains,
                    item_type: remains.get_default_type(),
                    nb: 1,
                },
            );
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use bevy::math::IVec3;

    use super::*;
    use crate::players::game_mode::GameMode;
    use crate::vehicles::VehiclePose;
    use crate::world::{BlockData, BlockDirection, ItemId};

    fn engine() -> Vehicle {
        Vehicle::from_blocks(
            [(
                IVec3::ZERO,
                BlockData::new(BlockId::VehicleEngine, BlockDirection::Front),
            )],
            VehiclePose::default(),
        )
    }

    fn holding(item: ItemId, nb: u32, game_mode: GameMode) -> Player {
        let mut player = Player {
            game_mode,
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

    #[test]
    fn a_fuel_poured_fills_the_tank_by_its_furnace_time_and_leaves_the_hand() {
        let mut vehicle = engine();
        assert!(burns_fuel(&vehicle));
        let mut player = holding(ItemId::Coal, 2, GameMode::Survival);
        assert!(pour(&mut vehicle, &mut player, 0));
        assert_eq!(vehicle.fuel, f32::from(fuel_ticks(ItemId::Coal).unwrap()));
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }

    #[test]
    fn what_burns_nothing_or_overflows_the_tank_is_refused_and_kept() {
        let mut vehicle = engine();
        let mut player = holding(ItemId::Cobblestone, 1, GameMode::Survival);
        assert!(!pour(&mut vehicle, &mut player, 0));
        let mut player = holding(ItemId::Coal, 1, GameMode::Survival);
        vehicle.fuel = MAX_FUEL;
        assert!(!pour(&mut vehicle, &mut player, 0));
        assert_eq!(player.inventory.inner[&0].nb, 1);
        assert_eq!(vehicle.fuel, MAX_FUEL);
    }

    #[test]
    fn a_lava_bucket_poured_leaves_its_bucket_and_a_creative_player_keeps_its_fuel() {
        let mut vehicle = engine();
        let mut player = holding(ItemId::LavaBucket, 1, GameMode::Survival);
        assert!(pour(&mut vehicle, &mut player, 0));
        assert_eq!(player.inventory.inner[&0].item_id, ItemId::Bucket);
        let mut player = holding(ItemId::Coal, 1, GameMode::Creative);
        assert!(pour(&mut vehicle, &mut player, 0));
        assert_eq!(player.inventory.inner[&0].nb, 1);
    }
}
