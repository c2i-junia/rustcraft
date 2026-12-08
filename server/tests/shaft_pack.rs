//! The fixture pack `shaft` (`tests/fixtures/packs/shaft`, the first Abyss, loaded as the pack
//! `abyss`) on a new world of seed 7: its gameplay finds the shaft
//! for `/locate abyss`, through a real server, and its worldgen carves it into the chunks there,
//! through the generator the server makes. Its seals open with keys, its Drizzle puts the torches
//! out, its strata show their titles, and its glass moths fly to the lamps and dim them. Each
//! test copies the content files of the game and of the pack, with the pack's built `.wasm`,
//! into a temporary assets folder, and installs the same content, so that they can share their
//! process. The game has no command that moves a player, so a test puts its player where it
//! wants it by writing its file in the world before it joins (`put_player`). The `.wasm` are
//! built by `just build-mods`, which `just test` and `just check` run first.

use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::mods::Mods;
use server::{ServerWorldMap, WorldGenerator};
use shared::content::{content, install, Content};
use shared::messages::ServerToClientMessage;
use shared::world::{
    raycast, BlockData, BlockDirection, BlockId, ChunkMap, FaceDirectionExt, ItemId, MobIntent,
};

use crate::pack_harness;
use pack_harness::*;

const SEED: u32 = 7;

/// The folder of the fixture packs.
fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/packs")
}

impl TestClient {
    /// Pumps for `time`, and returns the titles that arrived meanwhile.
    fn titles_for(&mut self, time: Duration) -> Vec<(String, String)> {
        let start = Instant::now();
        let mut titles = Vec::new();
        while start.elapsed() < time {
            self.pump();
            self.inbox.retain(|m| match m {
                ServerToClientMessage::ModTitle { title, subtitle } => {
                    titles.push((title.clone(), subtitle.clone()));
                    false
                }
                _ => true,
            });
        }
        titles
    }
    /// How many `item` the inventory holds, as the server tells the player once it applied its
    /// input of `time_ms`.
    fn count_after(&mut self, item: ItemId, time_ms: u64) -> u32 {
        self.wait_for("the inventory", |m| match m {
            ServerToClientMessage::PlayerUpdate(update) if update.last_ack_time >= time_ms => {
                let inventory = update.inventory.as_ref()?;
                Some(
                    inventory
                        .inner
                        .values()
                        .filter(|stack| stack.item_id == item)
                        .map(|stack| stack.nb)
                        .sum(),
                )
            }
            _ => None,
        })
    }

    /// The glass moths sent since the last call, as their positions and what they were told.
    fn take_moths(&mut self) -> Vec<(Vec3, MobIntent)> {
        let mut moths = Vec::new();
        self.inbox.retain(|m| match m {
            ServerToClientMessage::MobUpdate(update)
                if content().mob_names[update.mob.kind.index()] == "glass_moth" =>
            {
                moths.push((update.mob.position, update.mob.intent));
                false
            }
            _ => true,
        });
        moths
    }
}

/// The blocks of the cells of the shaft under `top`, from 7 blocks around its centre down to
/// 51 blocks below `top`, chunk by chunk.
fn shaft_cells(generator: &WorldGenerator, top: IVec3) -> Vec<(IVec3, Option<BlockId>)> {
    let (min, max) = (top - IVec3::new(7, 51, 7), top + IVec3::new(7, -1, 7));
    let (first, last) = (
        min.div_euclid(IVec3::splat(16)),
        max.div_euclid(IVec3::splat(16)),
    );
    let mut cells = Vec::new();
    for cx in first.x..=last.x {
        for cy in first.y..=last.y {
            for cz in first.z..=last.z {
                let chunk_pos = IVec3::new(cx, cy, cz);
                let chunk = generator.generate_chunk(chunk_pos);
                for x in 0..16 {
                    for y in 0..16 {
                        for z in 0..16 {
                            let local = IVec3::new(x, y, z);
                            let at = chunk_pos * 16 + local;
                            if at.cmpge(min).all() && at.cmple(max).all() {
                                cells.push((at, chunk.get(local).map(|b| b.id)));
                            }
                        }
                    }
                }
            }
        }
    }
    cells
}

/// Where `/locate abyss` puts the mouth of the shaft in the world of `SEED`, asked of the pack's
/// mod in this process, once, as a server asks it: a server started for each test only to ask
/// it took seconds. `locate_abyss_points_at_a_sealed_shaft` checks that a real server answers
/// the same.
fn shaft_top() -> IVec3 {
    static TOP: std::sync::OnceLock<IVec3> = std::sync::OnceLock::new();
    *TOP.get_or_init(|| {
        let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
        let content = paths.assets_folder_path.join("content");
        let (loaded, ..) = Content::load_packs(&content.join("rustcraft"), None).unwrap();
        install(loaded);
        let settings = shared::world::WorldGenSettings::default();
        let mut mods = Mods::start_with(Some(&content), untimed_limits(), SEED, &settings);
        mods.locate("abyss", IVec3::ZERO, &mut ServerWorldMap::default())
            .flatten()
            .expect("the shaft")
    })
}

#[test]
fn locate_abyss_points_at_a_sealed_shaft() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let top = locate(&paths, SEED, "abyss");
    // what the other tests take for the answer of `/locate abyss`
    assert_eq!(top, shaft_top());
    let distance = (top.x as f32).hypot(top.z as f32);
    assert!((160.0..=320.0).contains(&distance), "{top}");
    assert!((64..=110).contains(&top.y), "{top}");

    let generator = generator(&paths, SEED);
    let at = |dx, dy| block_at(&generator, top + IVec3::new(dx, dy, 0));
    assert_eq!(at(0, -1), Some(named("abyss_seal")));
    assert_eq!(at(0, -10), None, "air in the shaft");
    assert_eq!(at(7, -10), Some(named("abyss_slate")));
    assert_eq!(at(7, -40), Some(named("abyss_glassrock")));
    let cells = shaft_cells(&generator, top);
    let count = |name| {
        let block = named(name);
        cells.iter().filter(|(_, b)| *b == Some(block)).count()
    };
    assert!(count("abyss_lamp") >= 1);
    assert!(count("abyss_moth_nest") >= 1);
    assert!(count("abyss_seal") >= 2 * 100, "two discs of seal");
}

#[test]
fn two_generations_of_the_seed_make_the_same_shaft() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let top = shaft_top();

    let first = shaft_cells(&generator(&paths, SEED), top);
    let second = shaft_cells(&generator(&paths, SEED), top);

    assert_eq!(first.len(), 15 * 15 * 51);
    assert!(first == second, "the two shafts differ");
}

#[test]
fn the_surface_above_the_shaft_is_untouched() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let top = shaft_top();
    let modded = generator(&paths, SEED);
    let plain = WorldGenerator::new(SEED);

    let surface = block_at(&plain, top);
    assert!(surface.is_some(), "the surface block is at {top}");
    assert_eq!(block_at(&modded, top), surface);
    // nor any cell of the chunks there from the surface up
    for dx in -8..=8 {
        for dz in -8..=8 {
            for dy in 0..4 {
                let at = top + IVec3::new(dx, dy, dz);
                assert_eq!(block_at(&modded, at), block_at(&plain, at), "at {at}");
            }
        }
    }
}

/// The centre of the column of the shaft whose mouth is at `top`, `depth` blocks below `top`.
fn in_shaft(top: IVec3, depth: i32) -> Vec3 {
    Vec3::new(
        top.x as f32 + 0.5,
        (top.y - depth) as f32,
        top.z as f32 + 0.5,
    )
}

/// The cells of the seal `depth` blocks below the mouth at `top`: a disc of radius 6.
fn disc(top: IVec3, depth: i32) -> Vec<IVec3> {
    let mut cells = Vec::new();
    for dx in -6..=6 {
        for dz in -6..=6 {
            if dx * dx + dz * dz < 36 {
                cells.push(IVec3::new(top.x + dx, top.y - depth, top.z + dz));
            }
        }
    }
    cells
}

#[test]
fn the_mouth_opens_with_one_key_and_not_with_an_empty_hand() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let top = shaft_top();
    let (mut client, server) = join_at(&paths, SEED, in_shaft(top, 4));
    let seal = named("abyss_seal");
    let mouth = disc(top, 1);
    client.wait_for_world("the mouth's seal", |world| {
        mouth.iter().all(|&at| block_of(world, at) == Some(seal))
    });
    let up = camera(in_shaft(top, 3), true);

    client.right_click(up);

    assert_eq!(client.wait_for_chat(), "The seal wants 1 more key(s)");
    assert_eq!(
        client.ask("/abyss").split(';').next(),
        Some("mouth: closed, 0/1 keys, second seal: closed, 0/3 keys")
    );
    assert!(mouth
        .iter()
        .all(|&at| block_of(&client.world, at) == Some(seal)));

    let key = ItemId::from_name("abyss_key").expect("the pack's key");
    client.ask("/give abyss_key 1");
    let click = client.right_click(up);

    client.wait_for_world("the mouth opened", |world| {
        mouth.iter().all(|&at| block_of(world, at).is_none())
    });
    let wall = IVec3::new(top.x + 6, top.y - 1, top.z);
    assert!(block_of(&client.world, wall).is_some(), "the wall stays");
    assert_eq!(
        block_of(&client.world, IVec3::new(top.x, top.y - 26, top.z)),
        Some(seal),
        "the second seal stays"
    );
    assert_eq!(client.count_after(key, click), 0, "the key was taken");
    let (name, volume) = client.wait_for("the sound", |m| match m {
        ServerToClientMessage::ModSound { name, volume, .. } => Some((name.clone(), *volume)),
        _ => None,
    });
    assert_eq!((name.as_str(), volume), ("abyss/seal_open", 1.0));
    client.wait_for("the title of the seal", |m| match m {
        ServerToClientMessage::ModTitle { title, .. } if title == "The seal gives way" => Some(()),
        _ => None,
    });
    client.exit(server);
}

#[test]
fn the_second_seal_counts_three_keys_across_a_reload() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let top = shaft_top();
    let (mut client, server) = join_at(&paths, SEED, in_shaft(top, 24));
    let seal = named("abyss_seal");
    let second = disc(top, 26);
    client.wait_for_world("the second seal", |world| {
        second.iter().all(|&at| block_of(world, at) == Some(seal))
    });
    let down = camera(in_shaft(top, 23), false);
    client.ask("/give abyss_key 3");

    client.right_click(down);
    assert_eq!(client.wait_for_chat(), "The seal wants 2 more key(s)");
    client.right_click(down);
    assert_eq!(client.wait_for_chat(), "The seal wants 1 more key(s)");
    reload_gameplay(&paths);
    wait_for_reload(&mut client);
    client.right_click(down);

    client.wait_for_world("the second seal opened", |world| {
        second.iter().all(|&at| block_of(world, at).is_none())
    });
    assert_eq!(
        client.ask("/abyss").split(';').next(),
        Some("mouth: closed, 0/1 keys, second seal: open")
    );
    client.exit(server);
}

#[test]
fn entering_a_stratum_shows_its_title_once() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let top = shaft_top();
    let drizzle = (
        "The Drizzle".to_string(),
        "Torches do not last here".to_string(),
    );
    let glass = (
        "The Glass".to_string(),
        "Something loves the light".to_string(),
    );
    let shown = Duration::from_secs(3);

    let (mut client, server) = join_at(&paths, SEED, in_shaft(top, 10));
    assert_eq!(client.titles_for(shown), [drizzle]);
    client.exit(server);

    let (mut client, server) = join_at(&paths, SEED, in_shaft(top, 34));
    assert_eq!(client.titles_for(shown), [glass]);
    client.exit(server);

    let (mut client, server) = join_at(&paths, SEED, in_shaft(top, 12));
    assert_eq!(
        client.titles_for(shown),
        [],
        "the Drizzle was shown already"
    );
    client.exit(server);
}

#[test]
fn a_moth_flies_to_the_nearest_lamp_dims_it_and_remembers_across_a_reload() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let top = shaft_top();
    let (lamp, dim) = (named("abyss_lamp"), named("abyss_lamp_dim"));

    // a lamp put on the ground over the shaft, far above its nests
    let over = in_shaft(top, -3);
    let (mut client, server) = join_at(&paths, SEED, over);
    client.ask("/give abyss_lamp 1");
    let down = camera(over + Vec3::Y * 0.5, false);
    let start = Instant::now();
    let ground = loop {
        if let Some(hit) = raycast::raycast(&client.world, &down, &over, Default::default()) {
            break hit;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "the ground never arrived");
        client.pump();
    };
    let at = ground.position + ground.face.to_ivec3();
    client.right_click(down);
    client.wait_for_world("the lamp", |world| block_of(world, at) == Some(lamp));
    client.exit(server);

    // a moth 8 blocks over it
    let centre = at.as_vec3() + Vec3::splat(0.5);
    let (mut client, server) = join_at(&paths, SEED, centre + Vec3::new(0.0, 7.5, 0.0));
    assert_eq!(client.ask("/abyss moth"), "A glass moth appears");
    let start = Instant::now();
    let target = loop {
        let told = client
            .take_moths()
            .into_iter()
            .find_map(|(_, intent)| match intent {
                MobIntent::FlyTo(to) => Some(to),
                _ => None,
            });
        if let Some(to) = told {
            break to;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the moth was never told to fly"
        );
        client.pump();
    };
    assert!(
        target.distance(centre) < 0.01,
        "to {target}, not the lamp {centre}"
    );

    reload_gameplay(&paths);
    wait_for_reload(&mut client);
    let mut nearest = f32::MAX;
    while nearest > 1.5 {
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "the moth came no nearer than {nearest} to {centre}"
        );
        client.pump();
        for (position, intent) in client.take_moths() {
            nearest = nearest.min(position.distance(centre));
            assert!(
                matches!(intent, MobIntent::FlyTo(to) if to == target)
                    || intent == MobIntent::Stand,
                "the moth was told {intent:?}"
            );
        }
    }
    let settled = Instant::now();

    client.wait_for_world("the lamp dimmed", |world| block_of(world, at) == Some(dim));
    assert!(
        settled.elapsed() >= Duration::from_secs(9),
        "dimmed {:?} after settling",
        settled.elapsed()
    );
    assert!(client.ask("/abyss").ends_with("moths: 1, dimmed: 1"));
    reload_gameplay(&paths);
    wait_for_reload(&mut client);
    let told = client.ask("/abyss");
    assert!(told.ends_with("moths: 1, dimmed: 1"), "{told}");
    client.exit(server);
}

#[test]
fn a_torch_goes_out_in_the_drizzle_and_not_above() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let (mut mods, mut world_map) = pack_and_world(&paths, IVec3::ZERO, IVec3::ZERO);
    let top = mods
        .locate("abyss", IVec3::ZERO, &mut world_map)
        .flatten()
        .expect("the shaft");
    world_map.chunks =
        ChunkMap::with_loaded_region(top - IVec3::new(8, 30, 8), top + IVec3::new(8, 4, 8));
    let wall_torch = named("wall_torch");
    let (in_drizzle, on_wall, above) = (
        top - IVec3::new(0, 10, 0),
        top + IVec3::new(5, -20, 0),
        top + IVec3::new(0, 2, 0),
    );
    for (at, id) in [
        (in_drizzle, BlockId::Torch),
        (on_wall, wall_torch),
        (above, BlockId::Torch),
    ] {
        world_map
            .chunks
            .set_block(at, BlockData::new(id, BlockDirection::Front));
    }

    mods.random_ticks(
        &[
            (in_drizzle, BlockId::Torch),
            (on_wall, wall_torch),
            (above, BlockId::Torch),
        ],
        &mut world_map,
    );

    assert_eq!(block_of(&world_map.chunks, in_drizzle), None);
    assert_eq!(block_of(&world_map.chunks, on_wall), None);
    assert_eq!(block_of(&world_map.chunks, above), Some(BlockId::Torch));
    let sticks: Vec<Vec3> = world_map
        .dropped_items
        .to_saved()
        .into_iter()
        .filter(|item| item.stack.item_id == ItemId::Stick)
        .map(|item| item.position)
        .collect();
    assert_eq!(sticks.len(), 2, "{sticks:?}");
    assert!(sticks
        .iter()
        .any(|at| at.distance(in_drizzle.as_vec3()) < 1.5));
    assert!(mods.take_notices().is_empty());
}

#[test]
fn a_nest_keeps_three_moths_near() {
    let (_tmp, paths) = game_folder(&fixtures().join("shaft"), "abyss");
    let (mut mods, mut world_map) = pack_and_world(&paths, IVec3::splat(-16), IVec3::splat(31));
    let nest_block = named("abyss_moth_nest");
    let nest = IVec3::new(4, 4, 4);
    world_map
        .chunks
        .set_block(nest, BlockData::new(nest_block, BlockDirection::Front));

    for _ in 0..5 {
        mods.random_ticks(&[(nest, nest_block)], &mut world_map);
    }

    let moths: Vec<Vec3> = world_map
        .mobs
        .values()
        .filter(|mob| content().mob_names[mob.kind.index()] == "glass_moth")
        .map(|mob| mob.position)
        .collect();
    assert_eq!(moths.len(), 3, "{moths:?}");
    assert_eq!(world_map.mobs.len(), 3);
    assert!(moths.iter().all(|at| at.distance(nest.as_vec3()) <= 24.0));
    assert!(mods.take_notices().is_empty());
}
