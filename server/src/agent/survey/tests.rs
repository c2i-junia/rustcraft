use bevy::math::Quat;
use bevy::prelude::Transform;

use super::*;

const SIDE: i32 = 2 * CHUNK_SIZE;

/// A floor of stone whose top is at y = 4, a step up to y = 7 from x = 4 on, a tree at 1, 1 and a
/// pond at 2, 2; air above, loaded up to two chunks high.
fn land() -> ChunkMap {
    let mut chunks = ChunkMap::with_loaded_region(IVec3::ZERO, IVec3::splat(SIDE - 1));
    chunks.fill_box(
        IVec3::ZERO,
        IVec3::new(SIDE - 1, 4, SIDE - 1),
        BlockId::Stone,
    );
    chunks.fill_box(
        IVec3::new(4, 5, 0),
        IVec3::new(SIDE - 1, 7, SIDE - 1),
        BlockId::Sand,
    );
    chunks.fill_box(IVec3::new(1, 5, 1), IVec3::new(1, 8, 1), block("oak_log"));
    chunks.fill_box(
        IVec3::new(1, 9, 1),
        IVec3::new(1, 9, 1),
        block("oak_leaves"),
    );
    chunks.fill_box(IVec3::new(2, 4, 2), IVec3::new(2, 4, 2), BlockId::Water);
    chunks
}

fn block(name: &str) -> BlockId {
    BlockId::from_name(name).expect(name)
}

/// The ground of `read` at `x`, `z` of the grid.
fn ground(read: &Value, x: usize, z: usize) -> &Value {
    &read["ground"][z][x]
}

/// The name of the block of the surface of `read` at `x`, `z` of the grid.
fn surface(read: &Value, x: usize, z: usize) -> String {
    let row = read["surface"][z].as_str().unwrap();
    let letter = row.chars().nth(x).unwrap().to_string();
    read["legend"][letter].as_str().unwrap_or("?").to_string()
}

#[test]
fn terrain_tells_the_ground_under_the_trees_and_the_top_of_the_water() {
    let read = terrain(&land(), [0, 0], [5, 5], None, None);
    assert_eq!(read["ok"], true, "{read}");
    assert_eq!(ground(&read, 0, 0), 4);
    assert_eq!(ground(&read, 5, 0), 7);
    assert_eq!(surface(&read, 5, 0), "sand");
    // the tree stands over its ground
    assert_eq!(ground(&read, 1, 1), 4);
    assert_eq!(read["over"][1][1], 5);
    assert_eq!(read["over"][0][0], 0);
    assert_eq!(ground(&read, 2, 2), 4);
    assert_eq!(surface(&read, 2, 2), "water");
}

#[test]
fn terrain_read_every_few_blocks_is_the_same_land() {
    let chunks = land();
    let whole = terrain(&chunks, [0, 0], [8, 8], None, None);
    let sparse = terrain(&chunks, [8, 8], [0, 0], Some(4), None);
    assert_eq!(sparse["ground"].as_array().unwrap().len(), 3);
    for (x, z) in [(0, 0), (1, 0), (2, 2)] {
        assert_eq!(ground(&sparse, x, z), ground(&whole, x * 4, z * 4));
        assert_eq!(surface(&sparse, x, z), surface(&whole, x * 4, z * 4));
    }
    assert_eq!(terrain(&chunks, [0, 0], [8, 8], Some(0), None)["ok"], false);
    let side = TERRAIN_COLUMNS;
    assert_eq!(
        terrain(&chunks, [0, 0], [side, 1], None, None)["ok"],
        false,
        "too many columns"
    );
    let ends = terrain(&chunks, [i32::MIN, 0], [i32::MAX, 0], None, None);
    assert_eq!(ends["ok"], false);
}

#[test]
fn terrain_read_from_under_a_roof_is_the_floor_and_what_is_not_loaded_is_unknown() {
    let mut chunks = land();
    chunks.fill_box(IVec3::new(0, 20, 0), IVec3::new(3, 20, 3), BlockId::Stone);
    let above = terrain(&chunks, [0, 0], [0, 0], None, None);
    assert_eq!(ground(&above, 0, 0), 20);
    let under = terrain(&chunks, [0, 0], [0, 0], None, Some(19));
    assert_eq!(ground(&under, 0, 0), 4);
    let away = terrain(&chunks, [-1, 0], [0, 0], None, None);
    assert!(ground(&away, 0, 0).is_null(), "{away}");
    assert_eq!(ground(&away, 1, 0), 20);
}

#[test]
fn find_tells_the_nearest_first_by_its_name_or_by_its_words() {
    let chunks = land();
    let from = Vec3::new(0.5, 6.0, 0.5);
    let found = find(&chunks, from, "sand", None, Some(3));
    let cells = found["found"].as_array().unwrap();
    assert_eq!(cells.len(), 3);
    let far: Vec<f64> = cells
        .iter()
        .map(|cell| cell["distance"].as_f64().unwrap())
        .collect();
    assert!(far.is_sorted(), "{far:?}");
    assert_eq!(cells[0]["at"][0], 4, "the side of the step");
    // no block has that very name: the words do
    let leaves = find(&chunks, from, "Leaves oak", None, None);
    assert_eq!(leaves["found"][0]["at"], json!([1, 9, 1]));
    // out of reach, nothing; a name of nothing, an error
    let near = find(&chunks, from, "sand", Some(1), None);
    assert_eq!((&near["ok"], &near["found"]), (&json!(true), &json!([])));
    for wrong in ["no_such_block", "", " "] {
        assert_eq!(find(&chunks, from, wrong, None, None)["ok"], false);
    }
}

#[test]
fn mobs_are_told_the_nearest_first_of_one_kind_if_asked() {
    let mut all = HashMap::default();
    let kinds: Vec<MobKind> = summoned_mobs()
        .filter_map(|name| MobKind::named(&name))
        .take(2)
        .collect();
    for (id, (kind, x)) in [(kinds[0], 9.0), (kinds[1], 3.0), (kinds[0], 5.0)]
        .into_iter()
        .enumerate()
    {
        let at = Vec3::new(x, 0.0, 0.0);
        all.insert(id as MobId, ServerMob::new(kind, at));
    }
    let ids = |read: &Value| -> Vec<String> {
        let mobs = read["mobs"].as_array().unwrap();
        mobs.iter()
            .map(|mob| mob["id"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(ids(&mobs(&all, Vec3::ZERO, None, None)), ["1", "2", "0"]);
    let one = mobs(&all, Vec3::ZERO, Some(&kinds[0].name()), None);
    assert_eq!(ids(&one), ["2", "0"]);
    assert_eq!(ids(&mobs(&all, Vec3::ZERO, None, Some(4.0))), ["1"]);
    let unknown = mobs(&all, Vec3::ZERO, Some("no_such_mob"), None);
    assert_eq!(unknown["ok"], false);
}

#[test]
fn inspect_tells_air_and_refuses_a_place_not_loaded() {
    let world_map = ServerWorldMap {
        chunks: land(),
        ..Default::default()
    };
    assert_eq!(inspect(&world_map, [0, 20, 0])["block"], "air");
    assert_eq!(inspect(&world_map, [0, 0, 0])["block"], "stone");
    assert_eq!(inspect(&world_map, [-1, 0, 0])["ok"], false);
}

#[test]
fn every_name_search_tells_is_taken_by_the_command_or_the_tool_it_is_for() {
    use crate::network::world_commands::parse;
    let dir = tempfile::tempdir().unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
    let all = |what| -> Vec<String> {
        let biomes = ["plains".to_string()];
        let read = search(what, "", &biomes, (dir.path(), &assets));
        serde_json::from_value(read["names"].clone()).unwrap()
    };
    let runs = |line: String| {
        let words: Vec<&str> = line.split(' ').collect();
        assert!(matches!(parse(&words), Some(Ok(_))), "{line}");
    };
    for name in all(Catalogue::Mobs) {
        runs(format!("summon {name}"));
    }
    for name in all(Catalogue::Effects) {
        runs(format!("effect {name}"));
    }
    for name in all(Catalogue::Enchantments) {
        runs(format!("enchant {name}"));
    }
    for name in all(Catalogue::Blocks) {
        runs(format!("setblock 0 0 0 {name}"));
    }
    for name in all(Catalogue::Items) {
        assert_eq!(recipe(&name)["ok"], true, "{name}");
    }
    assert!(!all(Catalogue::Sounds).is_empty());
    assert_eq!(all(Catalogue::Biomes), ["plains"]);
    assert!(all(Catalogue::Blueprints).is_empty());
}

#[test]
fn search_keeps_the_names_that_hold_every_word() {
    let read = search(
        Catalogue::Blocks,
        "Oak stairs",
        &[],
        (Path::new("nowhere"), Path::new("nowhere")),
    );
    let names: Vec<String> = serde_json::from_value(read["names"].clone()).unwrap();
    assert!(!names.is_empty());
    for name in names {
        assert!(name.contains("oak") && name.contains("stairs"), "{name}");
    }
}

#[test]
fn a_recipe_names_the_members_of_each_family_of_its_grid() {
    let mut families = 0;
    for item in ItemId::all() {
        let read = recipe(&item_name(item));
        for crafted in read["crafted"].as_array().unwrap() {
            assert!(crafted["makes"].as_u64() > Some(0));
            let rows = crafted["grid"].as_array().unwrap();
            let cells = rows.iter().flat_map(|row| row.as_array().unwrap());
            for name in cells.filter_map(Value::as_str) {
                if name.starts_with('#') {
                    families += 1;
                    let members = read["families"][name].as_array();
                    assert!(members.is_some_and(|all| !all.is_empty()), "{name}");
                } else {
                    assert!(ItemId::from_name(name).is_some(), "{name}");
                }
            }
        }
    }
    assert!(families > 0);
    assert_eq!(recipe("no_such_item")["ok"], false);
}

#[test]
fn the_effects_of_a_player_are_told_with_their_seconds() {
    let at = Transform::from_rotation(Quat::IDENTITY);
    let mut player = Player::new(1, "p".into(), Vec3::ZERO, at);
    let mut effects = EffectKind::ALL.into_iter();
    let effect = effects.find(|kind| !kind.is_instant()).unwrap();
    player.take_effect(effect, 2, 30 * TICKS_PER_SECOND as u32);
    let told = effects_of(&player);
    assert_eq!(told[0]["effect"], effect_name(effect));
    assert_eq!(told[0]["level"], 2);
    assert_eq!(told[0]["seconds"], 30);
}
