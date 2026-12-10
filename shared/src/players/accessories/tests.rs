use super::*;
use crate::players::armour::ArmourPiece;
use crate::players::inventory::{
    apply_inventory_action, drag_plan, InventoryAction, InventoryRefusal,
};
use crate::world::ForbiddenMoves;
use crate::world::{ItemStack, ItemType};

fn stack(item_id: ItemId) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb: 1,
    }
}

fn apply(
    inventory: &mut Inventory,
    action: InventoryAction,
    creative: bool,
) -> Result<(), InventoryRefusal> {
    apply_inventory_action(inventory, action, |_, _| false, None, creative).map(|_| ())
}

/// Puts `item`, from the cursor, into `slot` with a left click, and tells what the click did.
fn put(inventory: &mut Inventory, item: ItemId, slot: u32) -> Result<(), InventoryRefusal> {
    inventory.floating = Some(stack(item));
    apply(inventory, InventoryAction::LeftClickSlot(slot), false)
}

const BACK: [ItemId; 3] = [ItemId::Elytra, ItemId::StormWings, ItemId::VeilWings];
const ACTIVE: [ItemId; 5] = [
    ItemId::ChainGrapple,
    ItemId::LightTether,
    ItemId::EtherStepRune,
    ItemId::RisingColumnRune,
    ItemId::EtherBridgeRune,
];

#[test]
fn the_slots_follow_the_off_hand_and_move_no_other_slot() {
    assert_eq!(accessory_slots(), OFFHAND_SLOT + 1..OFFHAND_SLOT + 7);
    assert_eq!(
        [BACK_SLOT, ACTIVE_SLOT, PASSIVE_SLOT_START],
        [110, 111, 112]
    );
    assert_eq!(passive_slots().end, accessory_slots().end);
    let kinds: Vec<_> = accessory_slots().map(AccessorySlot::of).collect();
    use AccessorySlot::*;
    assert_eq!(
        kinds,
        [Back, Active, Passive, Passive, Passive, Passive].map(Some)
    );
    assert_eq!(AccessorySlot::of(OFFHAND_SLOT), None);
}

#[test]
fn the_items_of_the_mobility_are_accessories_of_their_kind() {
    for item in BACK {
        let accessory = item.accessory().unwrap();
        assert_eq!(accessory.slot, AccessorySlot::Back, "{item:?}");
        assert_eq!(accessory.grants, [AccessoryMove::Glide]);
    }
    let grants = ACTIVE.map(|item| {
        let accessory = item.accessory().unwrap();
        assert_eq!(accessory.slot, AccessorySlot::Active, "{item:?}");
        accessory.grants.clone()
    });
    use AccessoryMove::*;
    assert_eq!(
        grants,
        [
            vec![Grapple],
            vec![Grapple],
            vec![Blink],
            vec![RisingColumn],
            vec![EtherBridge]
        ]
    );
    let axe = ItemId::IceAxe.accessory().unwrap();
    assert_eq!(
        (axe.slot, axe.grants.as_slice()),
        (AccessorySlot::Passive, &[Climb][..])
    );
    for item in [
        ItemId::Dirt,
        ItemId::IronChestplate,
        ItemId::Shield,
        ItemId::IronPickaxe,
    ] {
        assert_eq!(item.accessory(), None, "{item:?}");
    }
}

#[test]
fn a_slot_takes_only_an_accessory_of_its_kind() {
    let passive = PASSIVE_SLOT_START;
    for (slot, takes) in [
        (BACK_SLOT, &BACK[..]),
        (ACTIVE_SLOT, &ACTIVE[..]),
        (passive, &[ItemId::IceAxe][..]),
    ] {
        let others = BACK.iter().chain(&ACTIVE).chain(&[ItemId::IceAxe]);
        for &item in others.chain(&[ItemId::Dirt, ItemId::IronChestplate]) {
            let mut inventory = Inventory::new();
            let put = put(&mut inventory, item, slot);
            if takes.contains(&item) {
                assert_eq!(put, Ok(()), "{item:?} in {slot}");
                assert_eq!(inventory.inner[&slot], stack(item));
                assert_eq!(inventory.floating, None);
            } else {
                assert_eq!(
                    put,
                    Err(InventoryRefusal::NotTaken(slot)),
                    "{item:?} in {slot}"
                );
                assert!(!inventory.inner.contains_key(&slot));
                assert_eq!(inventory.floating, Some(stack(item)));
            }
        }
    }
}

#[test]
fn an_accessory_is_worn_once_by_click_swap_and_drag() {
    let [first, second] = [PASSIVE_SLOT_START, PASSIVE_SLOT_START + 1];
    let mut inventory = Inventory::new();
    assert_eq!(put(&mut inventory, ItemId::IceAxe, first), Ok(()));
    assert_eq!(
        put(&mut inventory, ItemId::IceAxe, second),
        Err(InventoryRefusal::NotTaken(second))
    );
    assert_eq!(
        drag_plan(&inventory, 1 << second, false, |_, _| false, None, false),
        Err(InventoryRefusal::NoRoom)
    );
    inventory.floating = None;
    inventory.inner.insert(0, stack(ItemId::IceAxe));
    let swap = InventoryAction::SwapWithHotbar {
        slot: second,
        hotbar: 0,
    };
    assert_eq!(
        apply(&mut inventory, swap, false),
        Err(InventoryRefusal::NotTaken(second))
    );
    // In its own slot it trades places with another
    let swap = InventoryAction::SwapWithHotbar {
        slot: first,
        hotbar: 0,
    };
    assert_eq!(apply(&mut inventory, swap, false), Ok(()));
    assert_eq!(inventory.inner[&first], stack(ItemId::IceAxe));
}

#[test]
fn two_passive_slots_are_open_four_in_creative_and_one_more_per_buckle() {
    let mut inventory = Inventory::new();
    assert_eq!(inventory.open_passives(false), OPEN_PASSIVES);
    assert_eq!(inventory.open_passives(true), PASSIVE_SLOTS);
    let third = PASSIVE_SLOT_START + 2;
    assert_eq!(
        put(&mut inventory, ItemId::IceAxe, third),
        Err(InventoryRefusal::NotTaken(third))
    );
    inventory.floating = Some(stack(ItemId::IceAxe));
    assert_eq!(
        apply(&mut inventory, InventoryAction::LeftClickSlot(third), true),
        Ok(())
    );
    assert!(!inventory.in_creative, "only while the action applies");
    // Out of Creative, the closed slot is only emptied
    assert_eq!(
        apply(&mut inventory, InventoryAction::LeftClickSlot(third), false),
        Ok(())
    );
    assert_eq!(inventory.floating, Some(stack(ItemId::IceAxe)));
    assert_eq!(
        apply(&mut inventory, InventoryAction::LeftClickSlot(third), false),
        Err(InventoryRefusal::NotTaken(third))
    );
    assert!(drag_plan(&inventory, 1 << third, false, |_, _| false, None, false).is_err());
    assert!(drag_plan(&inventory, 1 << third, false, |_, _| false, None, true).is_ok());

    // A buckle opens the next one, for good
    inventory.buckles.push(ItemId::IronBuckle);
    assert_eq!(inventory.open_passives(false), 3);
    assert_eq!(
        apply(&mut inventory, InventoryAction::LeftClickSlot(third), false),
        Ok(())
    );
    inventory.buckles.push(ItemId::EmberBuckle);
    assert_eq!(inventory.open_passives(false), PASSIVE_SLOTS);
}

#[test]
fn a_shift_click_puts_an_accessory_in_a_free_slot_that_takes_it() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(0, stack(ItemId::IceAxe));
    inventory.inner.insert(1, stack(ItemId::IceAxe));
    inventory.inner.insert(2, stack(ItemId::ChainGrapple));
    inventory.inner.insert(3, stack(ItemId::StormWings));
    inventory.inner.insert(
        ArmourPiece::Chestplate.slot(),
        stack(ItemId::IronChestplate),
    );
    for slot in 0..4 {
        apply(&mut inventory, InventoryAction::QuickMoveSlot(slot), false).unwrap();
    }
    assert_eq!(inventory.inner[&PASSIVE_SLOT_START], stack(ItemId::IceAxe));
    // The second one is not worn twice: it goes to the backpack
    assert!(!inventory.inner.contains_key(&(PASSIVE_SLOT_START + 1)));
    assert_eq!(inventory.inner[&9], stack(ItemId::IceAxe));
    assert_eq!(inventory.inner[&ACTIVE_SLOT], stack(ItemId::ChainGrapple));
    // The wings go on the back, never in the chest slot
    assert_eq!(inventory.inner[&BACK_SLOT], stack(ItemId::StormWings));

    // and back into the inventory
    apply(
        &mut inventory,
        InventoryAction::QuickMoveSlot(BACK_SLOT),
        false,
    )
    .unwrap();
    assert!(!inventory.inner.contains_key(&BACK_SLOT));
    assert_eq!(inventory.inner[&0], stack(ItemId::StormWings));
}

#[test]
fn the_accessories_are_kept_at_death_and_the_rest_drops() {
    let mut inventory = Inventory::new();
    let worn = [
        (BACK_SLOT, ItemId::VeilWings),
        (ACTIVE_SLOT, ItemId::LightTether),
        (PASSIVE_SLOT_START, ItemId::IceAxe),
    ];
    for (slot, item) in worn {
        inventory.inner.insert(slot, stack(item));
    }
    inventory.inner.insert(4, stack(ItemId::Dirt));
    inventory
        .inner
        .insert(ArmourPiece::Helmet.slot(), stack(ItemId::IronHelmet));
    inventory.inner.insert(OFFHAND_SLOT, stack(ItemId::Shield));
    inventory.buckles.push(ItemId::IronBuckle);

    let dropped: Vec<_> = inventory
        .take_dropped_at_death()
        .into_iter()
        .map(|stack| stack.item_id)
        .collect();

    assert_eq!(dropped, [ItemId::Dirt, ItemId::IronHelmet, ItemId::Shield]);
    let mut kept: Vec<_> = inventory
        .inner
        .iter()
        .map(|(&slot, stack)| (slot, stack.item_id))
        .collect();
    kept.sort_unstable();
    assert_eq!(kept, worn);
    assert_eq!(inventory.buckles, [ItemId::IronBuckle]);
}

#[test]
fn the_accessories_and_the_buckles_are_saved_and_an_old_save_loads() {
    let mut inventory = Inventory::new();
    inventory.inner.insert(BACK_SLOT, stack(ItemId::Elytra));
    inventory.inner.insert(
        PASSIVE_SLOT_START + 1,
        ItemStack {
            item_type: ItemType::Tool { wear: 7 },
            ..stack(ItemId::IceAxe)
        },
    );
    inventory.buckles.push(ItemId::IronBuckle);
    inventory.in_creative = true;

    let saved = ron::to_string(&inventory).unwrap();
    let loaded: Inventory = ron::from_str(&saved).unwrap();

    assert_eq!(loaded.inner, inventory.inner);
    assert_eq!(loaded.buckles, inventory.buckles);
    assert!(!loaded.in_creative, "never saved");

    // A save from before the accessories has no buckles
    let mut before = Inventory::new();
    before.inner.insert(3, stack(ItemId::Dirt));
    let saved = ron::to_string(&before).unwrap();
    let old = saved.replace("buckles:[],", "").replace(",buckles:[]", "");
    assert!(!old.contains("buckles"), "{saved}");
    let old: Inventory = ron::from_str(&old).unwrap();
    assert_eq!(old, before);
    assert_eq!(old.open_passives(false), OPEN_PASSIVES);
}

#[test]
fn the_accessories_are_sent_with_the_inventory() {
    use bincode::Options;
    let mut inventory = Inventory::new();
    inventory
        .inner
        .insert(ACTIVE_SLOT, stack(ItemId::EtherStepRune));
    inventory.buckles.push(ItemId::IronBuckle);
    let options = bincode::options();
    let sent = options.serialize(&inventory).unwrap();
    let received: Inventory = options.deserialize(&sent).unwrap();
    assert_eq!(received, inventory);
}

#[test]
fn the_four_accessories_of_the_body_are_passive_and_grant_one_move_each() {
    use AccessoryMove::*;
    let grants = BODY.map(|item| {
        let accessory = item.accessory().unwrap();
        assert_eq!(accessory.slot, AccessorySlot::Passive, "{item:?}");
        assert_eq!(item.get_max_stack(), 1, "{item:?}");
        assert!(item.durability().is_none(), "{item:?}: never wears");
        accessory.grants.clone()
    });
    assert_eq!(
        grants,
        [vec![Roll], vec![Mantle], vec![Slide], vec![WallKick]]
    );
}

#[test]
fn an_accessory_grants_its_moves_from_an_open_slot_of_its_kind_only() {
    use AccessoryMove::*;
    let mut inventory = Inventory::new();
    assert!(!inventory.grants(Roll, false));
    // In hand or in the backpack, nothing
    inventory.inner.insert(0, stack(ItemId::KneePads));
    inventory
        .inner
        .insert(OFFHAND_SLOT, stack(ItemId::KneePads));
    assert!(!inventory.grants(Roll, false));
    // In an open passive slot
    inventory
        .inner
        .insert(PASSIVE_SLOT_START + 1, stack(ItemId::KneePads));
    assert!(inventory.grants(Roll, false));
    assert!(!inventory.grants(Slide, false));
    // In a closed one, nothing but in Creative or once a buckle opens it
    let third = PASSIVE_SLOT_START + 2;
    inventory.inner.insert(third, stack(ItemId::SlideGreaves));
    assert!(!inventory.grants(Slide, false));
    assert!(inventory.grants(Slide, true));
    inventory.buckles.push(ItemId::IronBuckle);
    assert!(inventory.grants(Slide, false));
    // In a slot of another kind, as a save or a command could leave it, nothing
    inventory
        .inner
        .insert(ACTIVE_SLOT, stack(ItemId::CramponSoles));
    assert!(!inventory.grants(WallKick, true));
    // The back and the active slots grant theirs
    inventory.inner.insert(BACK_SLOT, stack(ItemId::Elytra));
    inventory
        .inner
        .insert(ACTIVE_SLOT, stack(ItemId::ChainGrapple));
    assert!(inventory.grants(Glide, false) && inventory.grants(Grapple, false));
}

#[test]
fn a_move_needs_its_accessory_and_its_rule() {
    use crate::players::game_mode::GameMode;
    use crate::players::Player;
    use AccessoryMove::*;
    let mut player = Player::default();
    assert!(!player.may(Mantle));
    wear_the_body(&mut player);
    for granted in [Roll, Slide, Mantle, WallKick] {
        assert!(player.may(granted), "{granted:?}");
    }
    assert!(!player.may(Climb));
    // Each rule forbids its family
    let rules = |set: fn(&mut ForbiddenMoves)| {
        let mut forbidden = ForbiddenMoves::default();
        set(&mut forbidden);
        [
            Roll,
            Slide,
            Mantle,
            WallKick,
            Climb,
            Glide,
            Grapple,
            Blink,
            RisingColumn,
            EtherBridge,
            AirJump,
            Rocket,
            SlowFall,
            ChargedJump,
            Slam,
            Gust,
            Dash,
            Jetpack,
            Magnetise,
        ]
        .into_iter()
        .filter(|&granted| forbidden.forbids(granted))
        .collect::<Vec<_>>()
    };
    assert_eq!(rules(|f| f.sliding = true), [Roll, Slide]);
    assert_eq!(rules(|f| f.mantling = true), [Mantle]);
    assert_eq!(rules(|f| f.wall_kicking = true), [WallKick]);
    assert_eq!(rules(|f| f.climbing = true), [Climb]);
    assert_eq!(rules(|f| f.gliding = true), [Glide]);
    assert_eq!(rules(|f| f.grappling = true), [Grapple]);
    assert_eq!(rules(|f| f.flapping = true), []);
    assert_eq!(
        rules(|f| f.blinking = true),
        [Blink, RisingColumn, EtherBridge]
    );
    assert_eq!(rules(|f| f.air_jumping = true), [AirJump]);
    assert_eq!(rules(|f| f.rocketing = true), [Rocket]);
    assert_eq!(rules(|f| f.slow_falling = true), [SlowFall]);
    assert_eq!(rules(|f| f.charged_jumping = true), [ChargedJump]);
    assert_eq!(rules(|f| f.slamming = true), [Slam]);
    assert_eq!(rules(|f| f.gusting = true), [Gust]);
    assert_eq!(rules(|f| f.dashing = true), [Dash]);
    assert_eq!(rules(|f| f.jetpacking = true), [Jetpack]);
    assert_eq!(rules(|f| f.magnetising = true), [Magnetise]);
    player.forbidden_moves.mantling = true;
    assert!(!player.may(Mantle) && player.may(WallKick));
    // Out of Creative, the slots the buckles opened stay open; without them, the last two close
    player.forbidden_moves = ForbiddenMoves::default();
    player.inventory.buckles.clear();
    assert!(player.may(Roll) && player.may(Mantle));
    assert!(!player.may(Slide) && !player.may(WallKick));
    player.game_mode = GameMode::Creative;
    assert!(player.may(Slide) && player.may(WallKick));
}

#[test]
fn the_others_see_the_accessories_of_the_open_passive_slots() {
    let mut inventory = Inventory::new();
    inventory
        .inner
        .insert(PASSIVE_SLOT_START, stack(ItemId::KneePads));
    inventory
        .inner
        .insert(PASSIVE_SLOT_START + 3, stack(ItemId::CramponSoles));
    inventory.inner.insert(BACK_SLOT, stack(ItemId::Elytra));
    assert_eq!(
        inventory.worn_passives(false).0,
        [Some(ItemId::KneePads), None, None, None]
    );
    assert_eq!(
        inventory.worn_passives(true).0,
        [
            Some(ItemId::KneePads),
            None,
            None,
            Some(ItemId::CramponSoles)
        ]
    );
}

#[test]
fn the_chest_slot_takes_no_wings_and_a_shift_click_puts_them_on_the_back() {
    let chest = ArmourPiece::Chestplate.slot();
    for wings in BACK {
        let mut inventory = Inventory::new();
        assert_eq!(
            put(&mut inventory, wings, chest),
            Err(InventoryRefusal::NotTaken(chest)),
            "{wings:?}"
        );
        // The chest slot free, a shift-click still puts them on the back
        let mut inventory = Inventory::new();
        inventory.inner.insert(0, stack(wings));
        apply(&mut inventory, InventoryAction::QuickMoveSlot(0), false).unwrap();
        assert_eq!(inventory.inner.get(&BACK_SLOT), Some(&stack(wings)));
        assert!(!inventory.inner.contains_key(&chest));
    }
    assert_eq!(
        put(&mut Inventory::new(), ItemId::IronChestplate, chest),
        Ok(())
    );
}

#[test]
fn the_wings_a_save_wore_in_the_chest_slot_go_on_the_back() {
    let chest = ArmourPiece::Chestplate.slot();
    // Worn, with the wear and the enchantments of an old save
    let old = ItemStack {
        item_type: ItemType::Tool { wear: 120 },
        ..stack(ItemId::StormWings)
    };
    let mut inventory = Inventory::new();
    inventory.inner.insert(chest, old);
    inventory.wings_to_the_back();
    assert_eq!(inventory.inner.get(&BACK_SLOT), Some(&old));
    assert!(!inventory.inner.contains_key(&chest));
    assert_eq!(
        inventory.wings(),
        Some(crate::players::wings::WingKind::Storm)
    );
    // Done twice, nothing moves
    let before = inventory.clone();
    inventory.wings_to_the_back();
    assert_eq!(inventory, before);

    // A chestplate stays where it is
    let mut inventory = Inventory::new();
    inventory.inner.insert(chest, stack(ItemId::IronChestplate));
    let before = inventory.clone();
    inventory.wings_to_the_back();
    assert_eq!(inventory, before);

    // The back already taken: into the inventory
    let mut inventory = Inventory::new();
    inventory.inner.insert(chest, stack(ItemId::Elytra));
    inventory.inner.insert(BACK_SLOT, stack(ItemId::VeilWings));
    inventory.inner.insert(0, stack(ItemId::Dirt));
    inventory.wings_to_the_back();
    assert_eq!(inventory.inner[&BACK_SLOT], stack(ItemId::VeilWings));
    assert_eq!(inventory.inner[&1], stack(ItemId::Elytra));
    assert!(!inventory.inner.contains_key(&chest));

    // and no room there either: they stay in the chest slot, to be taken out
    let mut inventory = Inventory::new();
    for slot in 0..crate::MAX_INVENTORY_SLOTS {
        inventory.inner.insert(slot, stack(ItemId::Dirt));
    }
    inventory.inner.insert(chest, stack(ItemId::Elytra));
    inventory.inner.insert(BACK_SLOT, stack(ItemId::VeilWings));
    let before = inventory.clone();
    inventory.wings_to_the_back();
    assert_eq!(inventory, before);
}

#[test]
fn the_wings_glide_from_the_back_slot_where_gliding_is_allowed() {
    use crate::players::Player;
    let mut player = Player::default();
    assert!(!player.may(AccessoryMove::Glide));
    player
        .inventory
        .inner
        .insert(ArmourPiece::Chestplate.slot(), stack(ItemId::Elytra));
    assert!(!player.may(AccessoryMove::Glide), "not from the chest slot");
    player.inventory.inner.clear();
    for wings in BACK {
        player.inventory.inner.insert(BACK_SLOT, stack(wings));
        assert!(player.may(AccessoryMove::Glide), "{wings:?}");
    }
    player.forbidden_moves.gliding = true;
    assert!(!player.may(AccessoryMove::Glide));
    // `flapping` forbids the flaps, the dash and the hover, not the glide
    player.forbidden_moves = ForbiddenMoves {
        flapping: true,
        ..ForbiddenMoves::default()
    };
    assert!(player.may(AccessoryMove::Glide));
}

/// A right click, pressed then let go, with what the first hotbar slot of `player` holds, by the
/// shared simulation of the inputs (`simulate_player_actions`), as the client predicts and the
/// server applies it.
fn use_in_hand(player: &mut crate::players::Player) {
    use crate::messages::{NetworkAction, PlayerFrameInput};
    use crate::players::{blocks::CallerType, simulation::simulate_player_actions};
    let mut world = crate::world::ChunkMap::default();
    for inputs in [[NetworkAction::RightClick].into(), Default::default()] {
        let input = PlayerFrameInput {
            delta_ms: 16,
            inputs,
            ..Default::default()
        };
        simulate_player_actions(player, &mut world, &input, CallerType::Server);
    }
}

#[test]
fn an_accessory_used_in_the_hand_goes_to_its_free_slot_and_stays_there_when_none_is() {
    use crate::players::Player;
    let mut player = Player::default();
    for (item, worn) in [
        (ItemId::ChainGrapple, ACTIVE_SLOT),
        (ItemId::IceAxe, PASSIVE_SLOT_START),
        (ItemId::KneePads, PASSIVE_SLOT_START + 1),
        (ItemId::Elytra, BACK_SLOT),
    ] {
        player.inventory.inner.insert(0, stack(item));
        use_in_hand(&mut player);
        assert_eq!(player.inventory.inner.get(&worn), Some(&stack(item)));
        assert!(!player.inventory.inner.contains_key(&0), "{item:?}");
    }
    // The active slot is taken, and the two open passive slots: they stay in the hand
    for item in [ItemId::EtherStepRune, ItemId::CramponSoles] {
        player.inventory.inner.insert(0, stack(item));
        use_in_hand(&mut player);
        assert_eq!(
            player.inventory.inner.get(&0),
            Some(&stack(item)),
            "{item:?}"
        );
    }
    assert_eq!(player.inventory.active(), Some(ItemId::ChainGrapple));
    // Nothing else is worn by a right click
    player
        .inventory
        .inner
        .insert(0, stack(ItemId::IronChestplate));
    use_in_hand(&mut player);
    assert_eq!(
        player.inventory.inner.get(&0),
        Some(&stack(ItemId::IronChestplate))
    );
}

#[test]
fn the_active_accessories_and_the_ice_axes_do_not_wear_and_an_old_wear_loads() {
    for item in ACTIVE.into_iter().chain([ItemId::IceAxe]) {
        assert_eq!(item.durability(), None, "{item:?}");
        assert_eq!(crate::world::anvil::repair_material(item), None, "{item:?}");
        // A stack an older game wore still is the accessory, and grants its move
        let old = ItemStack {
            item_id: item,
            item_type: ItemType::Tool { wear: 37 },
            nb: 1,
        };
        let mut player = crate::players::Player::default();
        let slot = item.accessory().map(|accessory| accessory.slot);
        let worn = if slot == Some(AccessorySlot::Active) {
            ACTIVE_SLOT
        } else {
            PASSIVE_SLOT_START
        };
        player.inventory.inner.insert(worn, old);
        let granted = item.accessory().unwrap().grants[0];
        assert!(player.may(granted), "{item:?}");
        assert_eq!(old.durability(), None, "{item:?}");
    }
}

#[test]
fn a_buckle_used_in_the_hand_opens_a_passive_slot_once_per_kind() {
    use crate::messages::{NetworkAction, PlayerFrameInput};
    use crate::players::blocks::{simulate_player_block_interactions, BuckleUse, CallerType};
    use crate::world::ChunkMap;
    let mut player = Player::default();
    player.inventory.inner.insert(
        0,
        ItemStack {
            nb: 2,
            ..stack(ItemId::IronBuckle)
        },
    );
    player.inventory.inner.insert(1, stack(ItemId::EmberBuckle));
    let mut world = ChunkMap::default();
    let mut used = |player: &mut Player, slot: u32, pressed: bool| {
        let input = PlayerFrameInput {
            delta_ms: 50,
            inputs: if pressed {
                [NetworkAction::RightClick].into()
            } else {
                Default::default()
            },
            hotbar_slot: slot,
            ..Default::default()
        };
        simulate_player_block_interactions(player, &mut world, &input, CallerType::Server).buckles
    };

    // The iron buckle opens the third slot, and one is used up
    assert_eq!(
        used(&mut player, 0, true),
        [BuckleUse::Opened(ItemId::IronBuckle)]
    );
    assert_eq!(player.inventory.buckles, [ItemId::IronBuckle]);
    assert_eq!(player.inventory.open_passives(false), OPEN_PASSIVES + 1);
    assert_eq!(player.inventory.inner[&0].nb, 1);
    // Held, the button uses nothing more
    assert!(used(&mut player, 0, true).is_empty());
    used(&mut player, 0, false);
    // A second iron buckle is refused, and kept
    assert_eq!(
        used(&mut player, 0, true),
        [BuckleUse::AlreadyUsed(ItemId::IronBuckle)]
    );
    assert_eq!(player.inventory.inner[&0].nb, 1);
    assert_eq!(player.inventory.open_passives(false), OPEN_PASSIVES + 1);
    used(&mut player, 0, false);
    // The ember buckle opens the fourth
    assert_eq!(
        used(&mut player, 1, true),
        [BuckleUse::Opened(ItemId::EmberBuckle)]
    );
    assert!(!player.inventory.inner.contains_key(&1));
    assert_eq!(player.inventory.open_passives(false), PASSIVE_SLOTS);
    assert_eq!(player.inventory.unused_buckles().count(), 0);
}

#[test]
fn the_buckles_are_used_in_any_order_and_nothing_else_is_one() {
    let mut inventory = Inventory::new();
    assert!(!inventory.use_buckle(ItemId::IronIngot));
    assert!(inventory.use_buckle(ItemId::EmberBuckle));
    assert_eq!(inventory.open_passives(false), OPEN_PASSIVES + 1);
    assert_eq!(
        inventory.unused_buckles().collect::<Vec<_>>(),
        [ItemId::IronBuckle]
    );
    assert!(!inventory.use_buckle(ItemId::EmberBuckle));
    assert!(inventory.use_buckle(ItemId::IronBuckle));
    assert_eq!(inventory.open_passives(false), PASSIVE_SLOTS);
}

/// A player wearing its own wings, grapple and two passives, with an iron buckle used.
fn owner() -> Inventory {
    let mut inventory = Inventory::new();
    inventory.inner.insert(BACK_SLOT, stack(ItemId::VeilWings));
    inventory
        .inner
        .insert(ACTIVE_SLOT, stack(ItemId::EtherStepRune));
    inventory
        .inner
        .insert(PASSIVE_SLOT_START, stack(ItemId::IceAxe));
    inventory
        .inner
        .insert(PASSIVE_SLOT_START + 2, stack(ItemId::GripGloves));
    inventory.buckles.push(ItemId::IronBuckle);
    inventory
}

/// The items worn in the accessory slots of `inventory`, by slot.
fn worn(inventory: &Inventory) -> Vec<(u32, ItemId)> {
    accessory_slots()
        .filter_map(|slot| Some((slot, inventory.inner.get(&slot)?.item_id)))
        .collect()
}

#[test]
fn a_loadout_sets_the_own_accessories_aside_and_gives_them_back() {
    let mut inventory = owner();
    let own = worn(&inventory);
    let loadout = [
        ItemId::KneePads,
        ItemId::SlideGreaves,
        ItemId::GripGloves,
        ItemId::CramponSoles,
    ];
    assert_eq!(inventory.lock_accessories(&loadout), Ok(()));
    assert!(inventory.accessories_locked());
    let lent: Vec<_> = passive_slots().zip(loadout).collect();
    assert_eq!(worn(&inventory), lent, "the back and the active slot empty");
    // The loan opens the four passive slots, the buckles untouched
    assert_eq!(inventory.open_passives(false), PASSIVE_SLOTS);
    assert_eq!(inventory.buckles, [ItemId::IronBuckle]);
    for granted in [
        AccessoryMove::Roll,
        AccessoryMove::Slide,
        AccessoryMove::Mantle,
        AccessoryMove::WallKick,
    ] {
        assert!(inventory.grants(granted, false), "{granted:?}");
    }
    assert!(
        !inventory.grants(AccessoryMove::Climb, false),
        "own axes aside"
    );

    // Another loadout replaces the game's, the player's own still aside
    assert_eq!(inventory.lock_accessories(&[ItemId::ChainGrapple]), Ok(()));
    assert_eq!(worn(&inventory), [(ACTIVE_SLOT, ItemId::ChainGrapple)]);
    assert_eq!(inventory.open_passives(false), OPEN_PASSIVES + 1);

    assert!(inventory.unlock_accessories());
    assert!(!inventory.accessories_locked());
    assert_eq!(worn(&inventory), own);
    assert_eq!(inventory.open_passives(false), OPEN_PASSIVES + 1);
    assert!(!inventory.unlock_accessories(), "no loan left");

    // An empty loadout: nothing worn, locked
    assert_eq!(inventory.lock_accessories(&[]), Ok(()));
    assert!(worn(&inventory).is_empty());
    assert!(inventory.accessories_locked());
    assert!(inventory.unlock_accessories());
    assert_eq!(worn(&inventory), own);
}

#[test]
fn a_loadout_that_does_not_fit_is_refused_and_changes_nothing() {
    let mut inventory = owner();
    let before = inventory.clone();
    for (loadout, refusal) in [
        (
            vec![ItemId::Stone],
            LoadoutRefusal::NotAnAccessory(ItemId::Stone),
        ),
        (
            vec![ItemId::Elytra, ItemId::StormWings],
            LoadoutRefusal::NoSlotFor(ItemId::StormWings),
        ),
        (
            vec![ItemId::KneePads, ItemId::KneePads],
            LoadoutRefusal::Twice(ItemId::KneePads),
        ),
        (
            vec![
                ItemId::KneePads,
                ItemId::SlideGreaves,
                ItemId::GripGloves,
                ItemId::CramponSoles,
                ItemId::IceAxe,
            ],
            LoadoutRefusal::NoSlotFor(ItemId::IceAxe),
        ),
    ] {
        assert_eq!(inventory.lock_accessories(&loadout), Err(refusal));
        assert_eq!(inventory, before);
    }
}

#[test]
fn the_locked_slots_take_nothing_out_and_nothing_in() {
    let mut inventory = Inventory::new();
    let lent = [ItemId::KneePads, ItemId::SlideGreaves];
    inventory.lock_accessories(&lent).unwrap();
    inventory.inner.insert(0, stack(ItemId::GripGloves));
    inventory.inner.insert(1, stack(ItemId::ChainGrapple));
    let locked = inventory.clone();
    let [knees, free] = [PASSIVE_SLOT_START, PASSIVE_SLOT_START + 2];
    let refused = [
        InventoryAction::LeftClickSlot(knees),
        InventoryAction::RightClickSlot(knees),
        InventoryAction::QuickMoveSlot(knees),
        InventoryAction::QuickMoveOne(knees),
        InventoryAction::DropSlot {
            slot: knees,
            all: true,
        },
        InventoryAction::SwapHands(knees),
        InventoryAction::SwapWithHotbar {
            slot: knees,
            hotbar: 0,
        },
        InventoryAction::SwapWithHotbar {
            slot: free,
            hotbar: 0,
        },
        InventoryAction::MoveAllOfType {
            slot: knees,
            item: ItemId::KneePads,
        },
    ];
    for action in refused {
        assert!(
            matches!(
                apply(&mut inventory, action, false),
                Err(InventoryRefusal::Locked(_))
            ),
            "{action:?}"
        );
        assert_eq!(inventory, locked, "{action:?}");
    }
    // A shift-click from the hotbar finds no slot to wear it in: it goes to the backpack
    apply(&mut inventory, InventoryAction::QuickMoveSlot(1), false).unwrap();
    assert_eq!(inventory.inner.get(&ACTIVE_SLOT), None);
    assert_eq!(inventory.free_accessory_slot(ItemId::GripGloves), None);
    // Nor by the cursor, a drag, or in Creative
    assert_eq!(
        put(&mut inventory, ItemId::GripGloves, free),
        Err(InventoryRefusal::Locked(free))
    );
    assert_eq!(
        drag_plan(
            &inventory,
            1 << free | 1 << ACTIVE_SLOT,
            false,
            |_, _| false,
            None,
            true
        ),
        Err(InventoryRefusal::NoRoom)
    );
    // Once given back, the slots take again
    inventory.floating = None;
    inventory.unlock_accessories();
    assert_eq!(
        put(&mut inventory, ItemId::GripGloves, PASSIVE_SLOT_START),
        Ok(())
    );
}

#[test]
fn a_locked_accessory_used_in_the_hand_stays_there_and_death_keeps_the_loan() {
    use crate::players::Player;
    let mut player = Player::default();
    player
        .inventory
        .lock_accessories(&[ItemId::KneePads])
        .unwrap();
    player
        .inventory
        .inner
        .insert(0, stack(ItemId::ChainGrapple));
    use_in_hand(&mut player);
    assert_eq!(
        player.inventory.inner.get(&0),
        Some(&stack(ItemId::ChainGrapple))
    );
    assert_eq!(player.inventory.active(), None);

    let dropped = player.inventory.take_dropped_at_death();
    assert_eq!(dropped, [stack(ItemId::ChainGrapple)]);
    assert!(player.inventory.accessories_locked());
    assert_eq!(
        worn(&player.inventory),
        [(PASSIVE_SLOT_START, ItemId::KneePads)]
    );
}

#[test]
fn a_mod_sets_an_accessory_slot_locked_or_not_where_it_fits() {
    let mut inventory = owner();
    // The wings of the player go, the others' come
    assert_eq!(
        inventory.set_accessory(BACK_SLOT, Some(ItemId::Elytra)),
        Ok(Some(stack(ItemId::VeilWings)))
    );
    assert_eq!(
        inventory.wings(),
        Some(crate::players::wings::WingKind::Ember)
    );
    for (slot, item) in [
        (BACK_SLOT, ItemId::ChainGrapple),
        (OFFHAND_SLOT, ItemId::IceAxe),
        // Worn already in another passive slot, and a closed one (3 open)
        (PASSIVE_SLOT_START + 1, ItemId::IceAxe),
        (PASSIVE_SLOT_START + 3, ItemId::KneePads),
    ] {
        let before = inventory.clone();
        assert_eq!(
            inventory.set_accessory(slot, Some(item)),
            Err(DoesNotFit),
            "{item:?}"
        );
        assert_eq!(inventory, before);
    }
    assert_eq!(
        inventory.set_accessory(PASSIVE_SLOT_START + 1, Some(ItemId::KneePads)),
        Ok(None)
    );
    // Locked: the mod still may, the player not
    inventory.lock_accessories(&[]).unwrap();
    assert_eq!(
        inventory.set_accessory(ACTIVE_SLOT, Some(ItemId::LightTether)),
        Ok(None)
    );
    assert!(!inventory.accessory_slot_takes(BACK_SLOT, ItemId::Elytra));
    assert!(inventory.accessory_slot_fits(BACK_SLOT, ItemId::Elytra));
    assert_eq!(
        inventory.set_accessory(ACTIVE_SLOT, None),
        Ok(Some(stack(ItemId::LightTether)))
    );
}

#[test]
fn a_loan_is_sent_with_the_inventory() {
    use bincode::Options;
    let mut inventory = owner();
    inventory.lock_accessories(&[ItemId::KneePads]).unwrap();
    let options = bincode::options();
    let sent = options.serialize(&inventory).unwrap();
    let received: Inventory = options.deserialize(&sent).unwrap();
    assert_eq!(received, inventory);
    assert!(received.accessories_locked());
}
