use super::*;

const AT: IVec3 = IVec3::new(3, 3, 3);

fn named(name: &str) -> BlockId {
    BlockId::from_name(name).expect(name)
}

/// A world with `id` at `AT`, on a floor.
fn world_with(id: BlockId) -> ServerWorldMap {
    let mut chunks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(15));
    chunks.fill_box(IVec3::ZERO, IVec3::new(15, AT.y - 1, 15), BlockId::Stone);
    chunks.fill_box(AT, AT, id);
    ServerWorldMap {
        chunks,
        ..Default::default()
    }
}

fn order(value: Value) -> Furnishing {
    let mut value = value;
    value["at"] = json!(AT.to_array());
    serde_json::from_value(value).expect("an order")
}

fn first(what: &str, wanted: impl Fn(BlockId) -> bool) -> BlockId {
    let found = BlockId::all().find(|id| id.name().is_some() && wanted(*id));
    found.unwrap_or_else(|| panic!("no {what}"))
}

/// How many of `item` the chest at `AT` holds.
fn held(world_map: &ServerWorldMap, item: ItemId) -> u32 {
    let chest = world_map.chunks.container(AT).expect("a chest");
    let stacks = chest.slots.iter().flatten();
    stacks
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum()
}

#[test]
fn a_chest_is_filled_and_what_does_not_fit_is_told() {
    let mut world_map = world_with(named("chest"));
    let dirt = ItemId::Dirt.get_max_stack();
    let answer = furnish(
        &mut world_map,
        &order(json!({ "items": [{ "item": "dirt", "count": dirt + 1 }, { "item": "oak_log" }] })),
    );
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["left"], Value::Null);
    assert_eq!(held(&world_map, ItemId::Dirt), dirt + 1);
    assert_eq!(held(&world_map, ItemId::OakLog), 1);
    assert_eq!(answer["holds"].as_array().unwrap().len(), 3);

    // emptied, then filled past its slots
    let slots = world_map.chunks.container(AT).unwrap().slots.len() as u32;
    let over = order(json!({ "empty": true,
        "items": [{ "item": "dirt", "count": (slots + 1) * dirt }] }));
    let answer = furnish(&mut world_map, &over);
    assert_eq!(held(&world_map, ItemId::OakLog), 0);
    assert_eq!(held(&world_map, ItemId::Dirt), slots * dirt);
    assert_eq!(answer["left"].as_array().unwrap().len(), 1);
}

#[test]
fn nothing_is_done_when_a_part_of_the_order_is_wrong() {
    let mut world_map = world_with(named("chest"));
    for wrong in [
        json!({ "items": [{ "item": "dirt" }, { "item": "no_such_item" }] }),
        json!({ "items": [{ "item": "dirt" }], "sign": "a chest is no sign" }),
        json!({ "items": [{ "item": "dirt" }], "show": "dirt" }),
        json!({ "items": [{ "item": "dirt" }], "switch": true }),
        json!({ "items": [{ "item": "dirt", "count": u32::MAX }] }),
    ] {
        let answer = furnish(&mut world_map, &order(wrong.clone()));
        assert_eq!(answer["ok"], false, "{wrong}");
        let empty = world_map.chunks.container(AT);
        assert!(empty.is_none_or(|chest| chest.slots.iter().all(Option::is_none)));
    }
    let mut stone = world_with(BlockId::Stone);
    let goods = order(json!({ "items": [{ "item": "dirt" }] }));
    assert_eq!(furnish(&mut stone, &goods)["ok"], false);
}

#[test]
fn a_furnace_takes_what_it_smelts_and_what_it_burns() {
    use shared::world::furnace::{fuel_ticks, smelting_result};
    let mut world_map = world_with(first("furnace", |id| id.holds_furnace()));
    let smelted = ItemId::all()
        .find(|item| smelting_result(*item).is_some() && fuel_ticks(*item).is_none())
        .expect("an ore");
    let burnt = ItemId::all()
        .find(|item| fuel_ticks(*item).is_some() && smelting_result(*item).is_none())
        .expect("a fuel");
    let name = |item: ItemId| crate::agent::api::item_name(item);
    let answer = furnish(
        &mut world_map,
        &order(json!({ "items": [{ "item": name(smelted) }, { "item": name(burnt) }] })),
    );
    assert_eq!(answer["left"], Value::Null, "{answer}");
    let furnace = world_map.chunks.furnace(AT).expect("a furnace");
    let item = |stack: &Option<ItemStack>| stack.as_ref().map(|stack| stack.item_id);
    assert_eq!(item(&furnace.input), Some(smelted));
    assert_eq!(item(&furnace.fuel), Some(burnt));
}

#[test]
fn a_sign_says_what_it_is_told() {
    let mut world_map = world_with(BlockId::Sign);
    let answer = furnish(&mut world_map, &order(json!({ "sign": "north\nthe mine" })));
    let lines: Vec<String> = serde_json::from_value(answer["sign"].clone()).unwrap();
    assert_eq!(&lines[..2], ["north", "the mine"]);
}

#[test]
fn a_frame_shows_an_item_and_a_pot_a_plant_only() {
    let frame = first("frame", |id| id.decor_kind() == Some(DecorKind::ItemFrame));
    let pot = first("pot", |id| id.decor_kind() == Some(DecorKind::FlowerPot));
    let plant = ItemId::all().find(|item| item.fits_flower_pot());
    let plant = crate::agent::api::item_name(plant.expect("a plant"));
    let mut world_map = world_with(frame);
    let answer = furnish(&mut world_map, &order(json!({ "show": "dirt" })));
    assert_eq!(answer["shows"], "dirt", "{answer}");
    assert!(world_map.home.decorations_changed, "the players are told");
    let answer = furnish(&mut world_map, &order(json!({ "show": "air" })));
    assert_eq!(
        (&answer["ok"], &answer["shows"]),
        (&json!(true), &Value::Null)
    );
    let mut world_map = world_with(pot);
    let answer = furnish(&mut world_map, &order(json!({ "show": "dirt" })));
    assert_eq!(answer["ok"], false, "{answer}");
    let answer = furnish(&mut world_map, &order(json!({ "show": plant })));
    assert_eq!(answer["shows"], plant, "{answer}");
}

#[test]
fn a_trapdoor_opens_then_shuts() {
    let trapdoor = first("trapdoor", |id| {
        id.toggled().is_some() && id.name().is_some_and(|name| name.contains("trapdoor"))
    });
    let mut world_map = world_with(trapdoor);
    let there = |world_map: &ServerWorldMap| world_map.chunks.get_block(AT).unwrap().id;
    let switch = order(json!({ "switch": true }));
    assert_eq!(furnish(&mut world_map, &switch)["ok"], true);
    assert_ne!(there(&world_map), trapdoor);
    furnish(&mut world_map, &switch);
    assert_eq!(there(&world_map), trapdoor);
}
