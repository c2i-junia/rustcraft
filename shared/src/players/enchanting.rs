//! The engraving table: spends the levels of a player on the enchantments of the item in its
//! slot. Only the server does it; a client sees it in the next `PlayerUpdate`.
//!
//! A table alone reaches the first level of each enchantment. The bookshelves around it, two
//! blocks away on its level or the one above, with nothing solid between them and the table,
//! raise it: `SHELVES_FOR_LEVEL` for each level, and a whole library of `LIBRARY_SHELVES` makes
//! every level a level cheaper. The rare enchantments (`Enchantment::is_rare`) are offered only to
//! a player who carries their scroll, and each level spends one.

use bevy::math::IVec3;

use super::inventory::{InventoryRefusal, ENGRAVING_SLOT};
use super::progress::Achievement;
use super::{Inventory, Player};
use crate::world::{
    enchantment_cost, BlockId, BlockTransparency, ChunkMap, Enchantment, ItemStack,
};
use crate::MAX_INVENTORY_SLOTS;

/// How far from the table, along x and z, the bookshelves that raise it stand.
pub const SHELF_REACH: i32 = 2;
/// The bookshelves a table needs to reach each level, the first at index 0.
pub const SHELVES_FOR_LEVEL: [u32; 3] = [0, 5, 12];
/// The bookshelves of a library, whose table makes each level a level cheaper.
pub const LIBRARY_SHELVES: u32 = 20;

/// Whether nothing stands in the cell at `pos` that would hide a bookshelf from the table: air,
/// or a decoration like a torch or a carpet of flowers.
fn is_open(world: &ChunkMap, pos: IVec3) -> bool {
    world
        .get_block(pos)
        .is_none_or(|block| block.id.get_visibility() == BlockTransparency::Decoration)
}

/// The bookshelves that raise the table at `table`: those of the ring `SHELF_REACH` blocks
/// around it, on its level or the one above, each with an open cell halfway to the table.
pub fn shelves_around(world: &ChunkMap, table: IVec3) -> u32 {
    let mut shelves = 0;
    for dy in 0..=1 {
        for dx in -SHELF_REACH..=SHELF_REACH {
            for dz in -SHELF_REACH..=SHELF_REACH {
                if dx.abs().max(dz.abs()) != SHELF_REACH {
                    continue;
                }
                let shelf = table + IVec3::new(dx, dy, dz);
                let halfway = table + IVec3::new(dx / 2, dy, dz / 2);
                let is_shelf = world
                    .get_block(shelf)
                    .is_some_and(|block| block.id == BlockId::Bookshelf);
                if is_shelf && is_open(world, halfway) {
                    shelves += 1;
                }
            }
        }
    }
    shelves
}

/// The highest level a table with `shelves` around it gives.
pub fn table_level(shelves: u32) -> u32 {
    SHELVES_FOR_LEVEL
        .iter()
        .filter(|&&needed| shelves >= needed)
        .count() as u32
}

/// The levels of experience bringing an enchantment to `level` costs at a table with `shelves`
/// around it: a library makes it cheaper.
pub fn engraving_cost(level: u32, shelves: u32) -> u32 {
    let cost = enchantment_cost(level);
    if shelves >= LIBRARY_SHELVES {
        cost.saturating_sub(1).max(1)
    } else {
        cost
    }
}

/// The enchantments the table offers for `stack`: every one it takes but the rare ones, which
/// need their scroll in the inventory unless the stack already has them.
pub fn offered<'a>(
    inventory: &'a Inventory,
    stack: &'a ItemStack,
) -> impl Iterator<Item = Enchantment> + 'a {
    stack.item_id.enchantments().filter(move |enchantment| {
        enchantment.scroll().is_none_or(|_| {
            has_scroll(inventory, *enchantment) || stack.enchantment_level(*enchantment) > 0
        })
    })
}

/// The slot of the inventory that holds a scroll of `enchantment`, if one does.
fn scroll_slot(inventory: &Inventory, enchantment: Enchantment) -> Option<u32> {
    let scroll = enchantment.scroll()?;
    (0..MAX_INVENTORY_SLOTS).find(|slot| {
        inventory
            .inner
            .get(slot)
            .is_some_and(|stack| stack.item_id == scroll)
    })
}

/// Whether the inventory holds a scroll of `enchantment`.
pub fn has_scroll(inventory: &Inventory, enchantment: Enchantment) -> bool {
    scroll_slot(inventory, enchantment).is_some()
}

impl Player {
    /// What raising `enchantment` by a level on the item of the engraving slot costs, at a table
    /// with `shelves` around it, if the player can: free in creative.
    pub fn enchanting_cost(
        &self,
        enchantment: Enchantment,
        shelves: u32,
    ) -> Result<u32, InventoryRefusal> {
        let stack = self.inventory.inner.get(&ENGRAVING_SLOT);
        let stack = stack.ok_or(InventoryRefusal::NothingToEnchant)?;
        if stack.enchanted(enchantment).is_none() {
            return Err(InventoryRefusal::NothingToEnchant);
        }
        if enchantment.is_rare() && !has_scroll(&self.inventory, enchantment) {
            return Err(InventoryRefusal::NoScroll);
        }
        let next = stack.enchantment_level(enchantment) + 1;
        if next > table_level(shelves) {
            let needed = SHELVES_FOR_LEVEL[next as usize - 1];
            return Err(InventoryRefusal::TooFewShelves(needed));
        }
        if self.game_mode.is_creative() {
            return Ok(0);
        }
        let cost = engraving_cost(next, shelves);
        if self.has_levels(cost) {
            Ok(cost)
        } else {
            Err(InventoryRefusal::NotEnoughLevels(cost))
        }
    }

    /// Raises `enchantment` by a level on the item of the engraving slot, for its cost and its
    /// scroll. The caller checks that the table is in reach.
    pub(super) fn enchant(
        &mut self,
        enchantment: Enchantment,
        shelves: u32,
    ) -> Result<(), InventoryRefusal> {
        let cost = self.enchanting_cost(enchantment, shelves)?;
        let stack = self.inventory.inner.get_mut(&ENGRAVING_SLOT);
        let enchanted = stack.and_then(|stack| {
            *stack = stack.enchanted(enchantment)?;
            Some(())
        });
        enchanted.ok_or(InventoryRefusal::NothingToEnchant)?;
        if let Some(slot) = scroll_slot(&self.inventory, enchantment) {
            self.inventory.remove_item_from_stack(slot, 1);
        }
        self.spend_levels(cost);
        self.earn(Achievement::Enchantment);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::PlayerFrameInput;
    use crate::players::armour::ArmourPiece;
    use crate::players::blocks::CallerType;
    use crate::players::experience::Experience;
    use crate::players::game_mode::{DamageSource, GameMode};
    use crate::players::inventory::{simulate_inventory_actions, InventoryAction};
    use crate::world::{BlockId, ChunkMap, ItemId, ItemStack, MobKind};
    use bevy::math::{IVec3, Vec3};
    use bevy::prelude::Transform;

    const TABLE: IVec3 = IVec3::new(4, 1, 4);

    /// The cells of the ring of bookshelves around `TABLE`, its level first.
    fn ring() -> Vec<IVec3> {
        let mut cells = Vec::new();
        for dy in 0..=1 {
            for dx in -SHELF_REACH..=SHELF_REACH {
                for dz in -SHELF_REACH..=SHELF_REACH {
                    if dx.abs().max(dz.abs()) == SHELF_REACH {
                        cells.push(TABLE + IVec3::new(dx, dy, dz));
                    }
                }
            }
        }
        cells
    }

    /// Puts `count` bookshelves around `TABLE`.
    fn shelve(world: &mut ChunkMap, count: usize) {
        for cell in ring().into_iter().take(count) {
            world.fill_box(cell, cell, BlockId::Bookshelf);
        }
    }

    /// A player of `level` by a table, with `item` in its first slot.
    fn engraver(item_id: ItemId, level: u32) -> (Player, ChunkMap) {
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        world.fill_box(TABLE, TABLE, BlockId::EngravingTable);
        shelve(&mut world, 12);
        let position = Vec3::new(4.5, 1.5, 6.5);
        let mut player = Player::new(1, "tester".into(), position, Transform::default());
        player.experience = Experience { level, points: 0 };
        let item_type = item_id.get_default_type();
        let stack = ItemStack {
            item_id,
            item_type,
            nb: 1,
        };
        player.inventory.inner.insert(0, stack);
        (player, world)
    }

    fn act(
        player: &mut Player,
        world: &mut ChunkMap,
        caller: CallerType,
        action: InventoryAction,
    ) -> Result<(), InventoryRefusal> {
        let input = PlayerFrameInput {
            inventory_actions: vec![action],
            ..Default::default()
        };
        simulate_inventory_actions(player, world, &input, caller)[0].result
    }

    #[test]
    fn the_table_spends_levels_on_what_takes_the_enchantment_and_refuses_the_rest() {
        use CallerType::{Client, Server};
        use InventoryAction::{Close, Enchant, LeftClickSlot, OpenEngravingTable, QuickMoveSlot};
        let sharpness = Enchant(Enchantment::Sharpness);
        let (mut player, mut world) = engraver(ItemId::IronSword, 9);
        let mut does = |caller, action| {
            let result = act(&mut player, &mut world, caller, action);
            (result, player.experience.level)
        };
        // No table open, then nothing in it
        let no_table = Err(InventoryRefusal::NoEngravingTable);
        assert_eq!(does(Server, sharpness), (no_table, 9));
        assert_eq!(
            does(Server, LeftClickSlot(ENGRAVING_SLOT)).0,
            Err(InventoryRefusal::InvalidSlot(ENGRAVING_SLOT))
        );
        assert_eq!(does(Server, OpenEngravingTable(IVec3::ZERO)).0, no_table);
        assert_eq!(does(Server, OpenEngravingTable(TABLE)).0, Ok(()));
        let nothing = Err(InventoryRefusal::NothingToEnchant);
        assert_eq!(does(Server, sharpness), (nothing, 9));
        assert_eq!(does(Server, QuickMoveSlot(0)).0, Ok(()));
        let protection = Enchant(Enchantment::Protection);
        assert_eq!(does(Server, protection), (nothing, 9));
        // A client predicts nothing; the server spends 3 levels, then 5, then lacks 8
        assert_eq!(does(Client, sharpness), (Ok(()), 9));
        assert_eq!(does(Server, sharpness), (Ok(()), 6));
        assert_eq!(does(Server, sharpness), (Ok(()), 1));
        let lacking = Err(InventoryRefusal::NotEnoughLevels(8));
        assert_eq!(does(Server, sharpness), (lacking, 1));
        assert_eq!(does(Server, Close).0, Ok(()));
        let sword = player.inventory.inner[&0];
        assert_eq!(sword.bonus_blow_damage(), 2);
        assert_eq!(player.progress.achievements, [Achievement::Enchantment]);
        assert!(!player.inventory.inner.contains_key(&ENGRAVING_SLOT));
        // The wear keeps the enchantments
        player.inventory.wear_tool(0, 5);
        let worn = player.inventory.inner[&0];
        assert_eq!(
            (worn.item_type.wear(), worn.bonus_blow_damage()),
            (Some(5), 2)
        );
    }

    #[test]
    fn protection_adds_to_the_armour_and_never_absorbs_a_whole_hit() {
        let (mut player, _) = engraver(ItemId::Stick, 0);
        player.game_mode = GameMode::Survival;
        let suit = [
            ItemId::DiamondHelmet,
            ItemId::DiamondChestplate,
            ItemId::DiamondLeggings,
            ItemId::DiamondBoots,
        ];
        for (item_id, piece) in suit.into_iter().zip(ArmourPiece::ALL) {
            let mut stack = ItemStack {
                item_id,
                item_type: item_id.get_default_type(),
                nb: 1,
            };
            while let Some(better) = stack.enchanted(Enchantment::Protection) {
                stack = better;
            }
            player.inventory.inner.insert(piece.slot(), stack);
        }
        // 76 % for the suit, 12 for its enchantments
        let blow = DamageSource::Mob(MobKind::Gnawer);
        assert_eq!(player.absorb(100, blow), 12);
        assert_eq!(player.absorb(100, DamageSource::Fall), 100);
    }
    #[test]
    fn the_bookshelves_around_raise_the_table_but_not_behind_a_wall() {
        let mut world = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
        world.fill_box(TABLE, TABLE, BlockId::EngravingTable);
        assert_eq!(shelves_around(&world, TABLE), 0);
        assert_eq!(table_level(0), 1);
        shelve(&mut world, 5);
        assert_eq!(shelves_around(&world, TABLE), 5);
        assert_eq!(table_level(5), 2);
        // A shelf too near, or too far, does not count
        for cell in [
            TABLE + IVec3::X,
            TABLE + IVec3::new(3, 0, 0),
            TABLE + IVec3::NEG_Y * 1,
        ] {
            world.fill_box(cell, cell, BlockId::Bookshelf);
        }
        assert_eq!(shelves_around(&world, TABLE), 5);
        // A solid block halfway hides the first shelf, (2, 0, 2) away, and a torch does not
        let first = ring()[0];
        let halfway = TABLE + (first - TABLE) / 2;
        world.fill_box(halfway, halfway, BlockId::Stone);
        assert_eq!(shelves_around(&world, TABLE), 4);
        world.fill_box(halfway, halfway, BlockId::Torch);
        assert_eq!(shelves_around(&world, TABLE), 5);
        // The shelf beside the table hides the three behind it
        shelve(&mut world, 32);
        assert_eq!(shelves_around(&world, TABLE), 29);
        world.remove_block(TABLE + IVec3::X);
        assert_eq!(shelves_around(&world, TABLE), 32);
        assert_eq!(table_level(11), 2);
        assert_eq!(table_level(12), 3);
        assert_eq!(engraving_cost(3, 19), 8);
        assert_eq!(engraving_cost(3, 20), 7);
        assert_eq!(engraving_cost(1, 20), 2);
    }

    #[test]
    fn a_table_short_of_shelves_stops_at_its_level() {
        let (mut player, mut world) = engraver(ItemId::IronSword, 30);
        for cell in ring() {
            world.remove_block(cell);
        }
        let mut act_server = |action| act(&mut player, &mut world, CallerType::Server, action);
        assert_eq!(
            act_server(InventoryAction::OpenEngravingTable(TABLE)),
            Ok(())
        );
        assert_eq!(act_server(InventoryAction::QuickMoveSlot(0)), Ok(()));
        let knockback = InventoryAction::Enchant(Enchantment::Knockback);
        assert_eq!(act_server(knockback), Ok(()));
        assert_eq!(
            act_server(knockback),
            Err(InventoryRefusal::TooFewShelves(SHELVES_FOR_LEVEL[1]))
        );
    }

    #[test]
    fn a_rare_enchantment_is_offered_with_its_scroll_and_spends_one_a_level() {
        let (mut player, mut world) = engraver(ItemId::IronSword, 30);
        let scroll = ItemStack {
            item_id: ItemId::LifeStealScroll,
            item_type: ItemId::LifeStealScroll.get_default_type(),
            nb: 1,
        };
        let mut act_server =
            |player: &mut Player, action| act(player, &mut world, CallerType::Server, action);
        assert_eq!(
            act_server(&mut player, InventoryAction::OpenEngravingTable(TABLE)),
            Ok(())
        );
        assert_eq!(
            act_server(&mut player, InventoryAction::QuickMoveSlot(0)),
            Ok(())
        );
        let sword = player.inventory.inner[&ENGRAVING_SLOT];
        let offers = |player: &Player| offered(&player.inventory, &sword).collect::<Vec<_>>();
        assert!(!offers(&player).contains(&Enchantment::LifeSteal));
        assert!(offers(&player).contains(&Enchantment::Knockback));
        let steal = InventoryAction::Enchant(Enchantment::LifeSteal);
        assert_eq!(
            act_server(&mut player, steal),
            Err(InventoryRefusal::NoScroll)
        );
        player.inventory.inner.insert(5, scroll);
        assert!(offers(&player).contains(&Enchantment::LifeSteal));
        assert_eq!(act_server(&mut player, steal), Ok(()));
        assert!(!player.inventory.inner.contains_key(&5));
        assert_eq!(
            act_server(&mut player, steal),
            Err(InventoryRefusal::NoScroll)
        );
        let sword = player.inventory.inner[&ENGRAVING_SLOT];
        assert_eq!(sword.enchantment_level(Enchantment::LifeSteal), 1);
        // Offered still, once on the item, to show its level
        assert!(offered(&player.inventory, &sword).any(|e| e == Enchantment::LifeSteal));
        assert_eq!(
            Enchantment::of_scroll(ItemId::LifeStealScroll),
            Some(Enchantment::LifeSteal)
        );
    }
}
