//! The commands of `world_commands`, read and run.

use bevy::prelude::Transform;
use shared::world::world_edit::EditNews;
use shared::world::BlockDirection;

use super::*;
use crate::init::LobbyPlayer;

const ADA: PlayerId = 1;
const BOB: PlayerId = 2;

/// Where Ada stands, on the floor of the world.
const FEET: Vec3 = Vec3::new(4.5, 4.0, 4.5);

fn block(name: &str) -> BlockId {
    BlockId::from_name(name).expect(name)
}

/// Two players, Ada and Bob Lee, on a floor of stone whose top is at `FEET`.
struct World {
    server: RenetServer,
    lobby: ServerLobby,
    world_map: ServerWorldMap,
    folder: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        let mut chunks = ChunkMap::with_loaded_region(IVec3::splat(-16), IVec3::splat(31));
        chunks.fill_box(
            IVec3::splat(-16),
            IVec3::new(31, FEET.y as i32 - 1, 31),
            BlockId::Stone,
        );
        let mut world_map = ServerWorldMap {
            chunks,
            ..Default::default()
        };
        let mut lobby = ServerLobby::default();
        for (id, name) in [(ADA, "Ada"), (BOB, "Bob Lee")] {
            let at = FEET + Vec3::new(id as f32 - 1.0, PLAYER_HEIGHT / 2.0, 0.0);
            let look = Transform::from_translation(at).looking_to(Vec3::X, Vec3::Y);
            let player = Player::new(id, name.into(), at, look);
            world_map.players.insert(id, player);
            lobby.players.insert(id, LobbyPlayer::new(name.into()));
        }
        Self {
            server: RenetServer::new(shared::get_shared_renet_config()),
            lobby,
            world_map,
            folder: tempfile::tempdir().unwrap(),
        }
    }

    /// Runs `line`, typed by Ada: what it answered, or why it was refused.
    fn run(&mut self, line: &str) -> Result<String, String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let command = parse(&words).expect("a command of the module")?;
        let mut place = Place {
            server: &mut self.server,
            lobby: &self.lobby,
            world_map: &mut self.world_map,
            rules: &WorldRules::default(),
            seed: 7,
            game_folder: self.folder.path(),
            assets_folder: Path::new("nowhere"),
        };
        Ok(run(&mut place, ADA, command))
    }

    /// `run` on an edit, until it ended.
    fn edit(&mut self, line: &str) -> EditNews {
        self.run(line).expect(line);
        let ServerWorldMap {
            chunks, world_edit, ..
        } = &mut self.world_map;
        for _ in 0..100 {
            let news = world_edit.tick(chunks, |_| true, u64::MAX, || false).news;
            let ended = news.into_iter().map(|(_, news, _)| news).find(|news| {
                matches!(
                    news,
                    EditNews::Done { .. } | EditNews::Refused(_) | EditNews::BlueprintLoaded { .. }
                )
            });
            if let Some(news) = ended {
                return news;
            }
        }
        panic!("{line} never ended");
    }

    fn named(&self, x: i32, y: i32, z: i32) -> &'static str {
        let block = self.world_map.chunks.get_block(IVec3::new(x, y, z));
        block.map_or("air", |block| block.id.name().unwrap())
    }

    fn ada(&mut self) -> &mut Player {
        self.world_map.players.get_mut(&ADA).unwrap()
    }

    fn mobs(&self) -> Vec<&ServerMob> {
        self.world_map.mobs.values().collect()
    }
}

/// An effect that lasts.
fn an_effect() -> EffectKind {
    let mut effects = EffectKind::ALL.into_iter();
    effects.find(|kind| !kind.is_instant()).expect("an effect")
}

/// A kind `/summon` takes that `wanted` wants.
fn a_mob(wanted: impl Fn(MobKind) -> bool) -> MobKind {
    let mut kinds = shared::commands::summoned_mobs().filter_map(|name| MobKind::named(&name));
    kinds.find(|kind| wanted(*kind)).expect("a mob")
}

#[test]
fn mobs_are_summoned_where_they_are_told_out_of_the_ground() {
    let mut world = World::new();
    let animal = a_mob(MobKind::is_animal);
    world
        .run(&format!("summon {} 5 ~3 ~ ~", animal.name()))
        .unwrap();
    assert_eq!(world.mobs().len(), 5);
    for mob in world.mobs() {
        assert_eq!(mob.kind, animal);
        assert!(mob.position.y - mob.height / 2.0 >= FEET.y, "in the ground");
        assert!(mob.position.distance(FEET) < 10.0);
        assert!(!mob.pinned && mob.owner.is_none());
    }
    // without a place, ahead of who summons it
    world.world_map.mobs.clear();
    world.run(&format!("summon {}", animal.name())).unwrap();
    let mobs = world.mobs();
    assert!(mobs[0].position.x > FEET.x, "ahead: {}", mobs[0].position);
}

#[test]
fn a_summoned_mob_is_young_tame_or_still_when_asked() {
    let mut world = World::new();
    let animal = a_mob(MobKind::is_animal);
    world
        .run(&format!("summon {} 1 ~ ~ ~ baby still", animal.name()))
        .unwrap();
    assert!(world.mobs()[0].growing > 0 && world.mobs()[0].pinned);
    let tameable = a_mob(MobKind::is_tameable);
    world.world_map.mobs.clear();
    world
        .run(&format!("summon {} tame", tameable.name()))
        .unwrap();
    assert_eq!(world.mobs()[0].owner.as_deref(), Some("Ada"));

    // what it cannot be, how many there may not be, where nothing is loaded
    let hostile = a_mob(|kind| kind.is_hostile() && !kind.is_tameable()).name();
    world.world_map.mobs.clear();
    for wrong in [
        format!("summon {hostile} baby"),
        format!("summon {hostile} tame"),
        format!("summon {hostile} {}", MOST_SUMMONED + 1),
        format!("summon {hostile} 0"),
        "summon no_such_mob".to_string(),
        "summon".to_string(),
    ] {
        assert!(world.run(&wrong).is_err(), "{wrong}");
    }
    world.run(&format!("summon {hostile} 1 500 0 0")).unwrap();
    assert!(world.mobs().is_empty());
}

#[test]
fn neither_a_boss_nor_a_giant_is_summoned() {
    for kind in MobKind::ALL {
        let name = kind.name();
        let read = parse(&["summon", &name]).unwrap();
        if kind.is_boss() || kind.is_giant() {
            assert!(read.is_err(), "{name}");
        }
    }
}

#[test]
fn kill_takes_the_mobs_it_names_and_never_a_pet_or_a_boss() {
    let mut world = World::new();
    let (animal, hostile) = (a_mob(MobKind::is_animal), a_mob(MobKind::is_hostile));
    let pet = a_mob(MobKind::is_tameable);
    let boss = MobKind::ALL
        .into_iter()
        .find(|kind| kind.is_boss())
        .expect("a boss");
    let put = |world: &mut World, kind, owner: Option<&str>| {
        let mut mob = ServerMob::new(kind, FEET + Vec3::Y);
        mob.owner = owner.map(str::to_string);
        let map = &mut world.world_map;
        crate::mob::add_mob(&mut map.mobs, &mut map.changed_mobs, mob);
    };
    put(&mut world, animal, None);
    put(&mut world, hostile, None);
    put(&mut world, pet, Some("Bob Lee"));
    put(&mut world, boss, None);
    world.run("kill hostiles").unwrap();
    assert!(!world.mobs().iter().any(|mob| mob.kind == hostile));
    assert!(world.mobs().iter().any(|mob| mob.kind == animal));
    world.run("kill all").unwrap();
    let kinds: Vec<MobKind> = world.mobs().iter().map(|mob| mob.kind).collect();
    assert_eq!(kinds.len(), 2, "{kinds:?}");
    assert!(kinds.contains(&pet) && kinds.contains(&boss));
    // out of its radius, a mob stays
    let far = ServerMob::new(animal, FEET + Vec3::X * 20.0);
    let map = &mut world.world_map;
    crate::mob::add_mob(&mut map.mobs, &mut map.changed_mobs, far);
    world.run(&format!("kill {} 10", animal.name())).unwrap();
    assert_eq!(world.mobs().len(), 3);
    world.run(&format!("kill {}", animal.name())).unwrap();
    assert_eq!(world.mobs().len(), 2);
}

/// Puts a mob of `kind` beside Ada, of the owner `owner`: its id.
fn put(world: &mut World, kind: MobKind, owner: Option<&str>) -> MobId {
    let mut mob = ServerMob::new(kind, FEET + Vec3::Y);
    mob.owner = owner.map(str::to_string);
    let map = &mut world.world_map;
    crate::mob::add_mob(&mut map.mobs, &mut map.changed_mobs, mob)
}

#[test]
fn kill_takes_the_pets_of_its_author_only_when_told_and_never_those_of_another() {
    let mut world = World::new();
    let wild = put(&mut world, MobKind::Wolf, None);
    let mine = put(&mut world, MobKind::Wolf, Some("Ada"));
    let other = put(&mut world, MobKind::Wolf, Some("Bob Lee"));
    let cat = put(&mut world, MobKind::Cat, Some("Ada"));
    let there = |world: &World, id| world.world_map.mobs.contains_key(&id);

    let answer = world.run("kill wolf 8").unwrap();
    assert!(!there(&world, wild));
    assert!(there(&world, mine) && there(&world, other) && there(&world, cat));
    // the two wolves spared are told, not the cat, which was not asked for
    assert!(answer.contains("spared 2"), "{answer}");

    // the words for many kinds never take a pet, whoever its owner is
    for who in ["all", "animals", "hostiles", "items"] {
        assert!(world.run(&format!("kill {who} 8 tame")).is_err(), "{who}");
        world.run(&format!("kill {who} 8")).unwrap();
    }
    assert!(there(&world, mine) && there(&world, other) && there(&world, cat));

    let answer = world.run("kill wolf 8 tame").unwrap();
    assert!(!there(&world, mine));
    assert!(there(&world, other) && there(&world, cat));
    assert!(answer.contains("spared 1"), "{answer}");
}

#[test]
fn kill_takes_the_one_mob_of_an_id_under_the_same_protections() {
    let mut world = World::new();
    let [wild, neighbour] = [None, None].map(|owner| put(&mut world, MobKind::Wolf, owner));
    let mine = put(&mut world, MobKind::Wolf, Some("Ada"));
    let other = put(&mut world, MobKind::Wolf, Some("Bob Lee"));
    let ridden = put(&mut world, MobKind::Horse, Some("Ada"));
    world.world_map.mobs.get_mut(&ridden).unwrap().riders[0] = Some(ADA);
    let there = |world: &World, id| world.world_map.mobs.contains_key(&id);

    world.run(&format!("kill {wild}")).unwrap();
    assert!(!there(&world, wild) && there(&world, neighbour));
    world.run(&format!("kill {mine}")).unwrap();
    assert!(there(&world, mine));
    for id in [mine, other, ridden] {
        world.run(&format!("kill {id} tame")).unwrap();
    }
    assert!(!there(&world, mine));
    assert!(there(&world, other) && there(&world, ridden) && there(&world, neighbour));
    // an id takes no radius
    assert!(world.run(&format!("kill {neighbour} 8")).is_err());
    assert!(there(&world, neighbour));
}

#[test]
fn effects_and_healing_go_to_their_author_or_to_the_player_named() {
    let mut world = World::new();
    let effect = effect_name(an_effect());
    world.run(&format!("effect {effect} 30 2")).unwrap();
    world.run(&format!("effect {effect} 30 1 Bob Lee")).unwrap();
    let levels = |world: &World, id| -> Vec<u8> {
        let effects = &world.world_map.players[&id].effects.0;
        effects.iter().map(|effect| effect.level).collect()
    };
    assert_eq!(
        (levels(&world, ADA), levels(&world, BOB)),
        (vec![2], vec![1])
    );
    world.run("effect clear \"Bob Lee\"").unwrap();
    assert_eq!(levels(&world, BOB), [0u8; 0]);
    assert_eq!(levels(&world, ADA).len(), 1);

    world.ada().health = 1;
    world.ada().food = 1;
    world.run("heal").unwrap();
    assert_eq!(
        (world.ada().health, world.ada().food),
        (MAX_HEALTH, MAX_FOOD)
    );
    // no one of that name: nothing is done to anyone
    world.ada().health = 1;
    world.run("heal Nobody").unwrap();
    assert_eq!(world.ada().health, 1);
}

#[test]
fn clear_takes_one_item_or_the_whole_inventory() {
    let mut world = World::new();
    let stack = |item_id: ItemId| shared::world::ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb: 3,
    };
    world.ada().inventory.inner.insert(0, stack(ItemId::Dirt));
    world.ada().inventory.inner.insert(9, stack(ItemId::OakLog));
    world.run("clear dirt").unwrap();
    let left: Vec<ItemId> = world
        .ada()
        .inventory
        .inner
        .values()
        .map(|stack| stack.item_id)
        .collect();
    assert_eq!(left, [ItemId::OakLog]);
    world.run("clear all").unwrap();
    assert!(world.ada().inventory.inner.is_empty());
}

#[test]
fn enchant_works_the_item_in_hand_up_to_the_highest_level() {
    let mut world = World::new();
    let (item, enchantment) = ItemId::all()
        .find_map(|item| Some((item, item.enchantments().next()?)))
        .expect("an item that takes an enchantment");
    let name = enchantment_name(enchantment);
    let before = world.run(&format!("enchant {name}")).unwrap();
    assert!(!before.is_empty(), "an empty hand is told");
    let slot = world.ada().hotbar_slot;
    let stack = shared::world::ItemStack {
        item_id: item,
        item_type: item.get_default_type(),
        nb: 1,
    };
    world.ada().inventory.inner.insert(slot, stack);
    world.run(&format!("enchant {name} 99")).unwrap();
    let held = &world.ada().inventory.inner[&slot];
    let level = held.item_type.enchantments().level(enchantment);
    assert_eq!(level, enchantment.max_level());
}

#[test]
fn a_spawn_point_takes_the_place_of_the_bed() {
    let mut world = World::new();
    let places = &mut world.world_map.places;
    places.bedrolls.insert("Ada".into(), IVec3::ZERO);
    world.run("spawnpoint").unwrap();
    let places = &world.world_map.places;
    assert_eq!(places.points["Ada"], FEET.to_array());
    assert!(!places.bedrolls.contains_key("Ada"));
    world.run("spawnpoint 500 0 0").unwrap();
    let places = &world.world_map.places;
    assert_eq!(
        places.points["Ada"],
        FEET.to_array(),
        "nothing loaded there"
    );
}

#[test]
fn setblock_lays_a_door_whole_and_undo_takes_it_back() {
    let mut world = World::new();
    let door = BlockId::all()
        .find(|id| id.door_top().is_some() && id.name().is_some())
        .expect("a door");
    world.edit(&format!("setblock 0 4 0 {}", door.name().unwrap()));
    let top = world.world_map.chunks.get_block(IVec3::new(0, 5, 0));
    assert_eq!(top.map(|block| block.id), door.door_top());
    let undo = EditOrder::Undo;
    world.world_map.world_edit.order(ADA, undo, Origin::Chat);
    world.edit("setblock 9 9 9 stone");
    assert_eq!((world.named(0, 4, 0), world.named(0, 5, 0)), ("air", "air"));
}

#[test]
fn replace_changes_one_block_for_another_and_leaves_the_rest() {
    let mut world = World::new();
    world.edit("setblock 1 4 0 glass");
    world.edit("replace 0 3 0 2 4 0 stone sand");
    let row = [0, 1, 2].map(|x| world.named(x, 3, 0));
    assert_eq!(row, ["sand"; 3]);
    assert_eq!(world.named(1, 4, 0), "glass");
    assert_eq!(world.named(0, 4, 0), "air");
    world.edit("replace 0 4 0 2 4 0 air stone");
    let row = [0, 1, 2].map(|x| world.named(x, 4, 0));
    assert_eq!(row, ["stone", "glass", "stone"]);
}

#[test]
fn a_copy_is_pasted_turned_and_stacked() {
    let mut world = World::new();
    world.edit("setblock 0 4 0 sand");
    world.edit("setblock 2 4 0 glass");
    world.run("copy 0 4 0 2 4 0").unwrap();
    world.edit("paste 0 4 8");
    assert_eq!(
        (world.named(0, 4, 8), world.named(2, 4, 8)),
        ("sand", "glass")
    );
    // a quarter of a turn lays its row along z
    world.edit("paste 10 4 8 90");
    let column: Vec<&str> = (8..=10).map(|z| world.named(10, 4, z)).collect();
    assert!(
        column.contains(&"sand") && column.contains(&"glass"),
        "{column:?}"
    );
    world.edit("stack 0 4 0 2 4 0 up 2");
    assert_eq!(
        (world.named(0, 6, 0), world.named(2, 6, 0)),
        ("sand", "glass")
    );
    // the cut leaves nothing behind
    world.edit("cut 0 4 0 2 6 0");
    assert_eq!(world.named(0, 5, 0), "air");
}

#[test]
fn a_blueprint_saved_is_listed_and_loaded_to_paste() {
    let mut world = World::new();
    world.edit("setblock 0 4 0 glass");
    world.run("blueprint save hut 0 4 0 1 5 1").unwrap();
    let dir = world
        .folder
        .path()
        .join(crate::vehicles::command::BLUEPRINTS_DIR);
    assert_eq!(blueprints(&dir), ["hut"]);
    assert!(world.run("blueprint list").unwrap().contains("hut"));
    let loaded = world.edit("blueprint load hut");
    assert!(
        matches!(loaded, EditNews::BlueprintLoaded { .. }),
        "{loaded:?}"
    );
    world.edit("paste 8 4 8");
    assert_eq!(world.named(8, 4, 8), "glass");
    // a name that would leave the folder is refused
    for wrong in ["blueprint save ../hut 0 0 0 1 1 1", "blueprint load ../hut"] {
        assert!(world.run(wrong).is_err(), "{wrong}");
    }
}

#[test]
fn find_tells_the_nearest_block_of_those_loaded() {
    let mut world = World::new();
    for at in [IVec3::new(20, 10, 4), IVec3::new(8, 4, 4)] {
        let chunks = &mut world.world_map.chunks;
        chunks.fill_box(at, at, block("glass"));
    }
    let chunks = &world.world_map.chunks;
    let glass = |id| id == block("glass");
    let found = find_blocks(chunks, FEET, 64.0, 8, glass);
    assert_eq!(found, [IVec3::new(8, 4, 4), IVec3::new(20, 10, 4)]);
    assert_eq!(find_blocks(chunks, FEET, 8.0, 8, glass).len(), 1);
    // of a common block, the nearest are kept
    let stones = find_blocks(chunks, FEET, 64.0, 2, |id| id == BlockId::Stone);
    assert_eq!(stones.len(), 2);
    assert!(stones.iter().all(|at| at.as_vec3().distance(FEET) < 4.0));
    assert!(world.run("find glass").unwrap().contains("8 4 4"));
}

#[test]
fn an_explosion_breaks_blocks_where_it_is_told() {
    let mut world = World::new();
    world.run("explode 0 3 0").unwrap();
    assert_eq!(world.named(0, 3, 0), "air");
    assert_eq!(world.named(20, 3, 20), "stone");
}

#[test]
fn every_way_of_a_stack_is_a_step_of_its_own() {
    let steps: Vec<IVec3> = WAYS.iter().filter_map(|way| step_of(way)).collect();
    assert_eq!(steps.len(), WAYS.len());
    assert_eq!(steps.iter().copied().sum::<IVec3>(), IVec3::ZERO);
    let north = BlockDirection::Front.offset();
    assert_eq!(step_of("north"), Some(north), "as the blocks face");
}
