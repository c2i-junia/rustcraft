//! Replica (`data/network/replica/`), the network pack as a server of the official network runs
//! it (`--network-pack replica --ephemeral --world-type void`): its worldgen lays the plots and
//! the pads of the models in a void world, and its gameplay plays a whole game of five rounds
//! with two players, with a hub of the tests. The blocks the players put and break are those a
//! client would, given to the mod as the simulation does. Its mods are built by
//! `just build-mods replica`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::blocks::UsedItem;
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset,
    WorldRules,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The cell over the north-west corner of the pad (sunk a block, so level with the floor) the copy
/// of the first plot is built on, and that of its model (`common::Plot::build_origin`,
/// `model_origin`); the second plot is 12 blocks east.
const BUILD: IVec3 = IVec3::new(-8, 64, 18);
const MODEL: IVec3 = IVec3::new(-8, 64, 9);
const NEXT_PLOT: IVec3 = IVec3::new(12, 0, 0);

/// The folder of the pack, its mods built.
fn replica_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/replica");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods replica",
            dir.join(file).display()
        );
    }
    dir
}

/// A folder of packs holding the game's content, installed in the process.
fn content() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("rustcraft");
    std::fs::create_dir_all(&base).unwrap();
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/content/rustcraft");
    for entry in std::fs::read_dir(game).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, base.join(path.file_name().unwrap())).unwrap();
    }
    let (loaded, ..) = Content::load_packs(&base, None).unwrap();
    install(loaded);
    tmp
}

fn void() -> WorldGenSettings {
    WorldGenSettings {
        preset: WorldPreset::Void,
        villages: false,
        dungeons: false,
        ..Default::default()
    }
}

/// The hub of the test: every phase taken, the results credited, a lobby for everyone.
fn hub() -> testing::FakeHub {
    testing::FakeHub::start(|route| match route {
        "PUT /v1/network/phase" => (204, String::new()),
        "POST /v1/network/results" => (200, r#"{"credited":[]}"#.into()),
        "POST /v1/network/lobby" => {
            let token = rustcraft_protocol::netcode::encode_token(&[4, 5, 6]);
            (
                200,
                format!(r#"{{"host":"203.0.113.7","port":25000,"connect_token":"{token}"}}"#),
            )
        }
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    })
}

fn account(player: u64) -> uuid::Uuid {
    uuid::Uuid::from_u128(0x7e00 + u128::from(player))
}

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

fn block_at(world_map: &ServerWorldMap, pos: IVec3) -> Option<BlockId> {
    world_map.chunks.get_block(pos).map(|block| block.id)
}

/// How many of `item` the inventory of `player` holds.
fn count(world_map: &ServerWorldMap, player: u64, item: ItemId) -> u32 {
    world_map.players[&player]
        .inventory
        .inner
        .values()
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum()
}

/// The blocks of the model shown on the first plot, by their offset from its corner.
fn model(world_map: &ServerWorldMap) -> Vec<(IVec3, BlockId)> {
    let mut blocks = Vec::new();
    for y in 0..4 {
        for z in 0..5 {
            for x in 0..5 {
                let offset = IVec3::new(x, y, z);
                if let Some(id) = block_at(world_map, MODEL + offset) {
                    blocks.push((offset, id));
                }
            }
        }
    }
    blocks
}

/// `player` puts `block` at `pos`, as the simulation tells the mods.
fn put(world_map: &mut ServerWorldMap, player: u64, pos: IVec3, block: BlockId) {
    world_map
        .chunks
        .set_block(pos, BlockData::new(block, BlockDirection::Front));
    world_map
        .mod_events
        .push(ModEvent::BlockPlaced { player, pos, block });
}

/// `player` breaks the block at `pos`.
fn break_block(world_map: &mut ServerWorldMap, player: u64, pos: IVec3) {
    let block = world_map.chunks.remove_block(pos).expect("a block").id;
    world_map
        .mod_events
        .push(ModEvent::BlockBroken { player, pos, block });
}

/// The item of the wool `block`: the same name.
fn item_of(block: BlockId) -> ItemId {
    ItemId::from_name(block.name().unwrap()).unwrap()
}

/// The bodies of the requests of `route` the hub got.
fn bodies(hub: &testing::FakeHub, route: &str) -> Vec<String> {
    hub.requests(route)
        .iter()
        .map(|request| {
            let body = request
                .split_once("\r\n\r\n")
                .or_else(|| request.split_once("\n\n"))
                .map_or("", |(_, body)| body);
            body.to_string()
        })
        .collect()
}

/// Whether the results of the game show: `/again` is taken then. Taken, it is taken back at
/// once, so that the player chose nothing.
fn ended(mods: &mut Mods, world_map: &mut ServerWorldMap) -> bool {
    let taken = mods.run_command("again", 1, world_map).as_deref() == Some("");
    if taken {
        mods.run_command("again", 1, world_map);
    }
    taken
}

/// Hands the answers of the hub to the mods until `done`.
fn wait_hub(
    mods: &mut Mods,
    world_map: &mut ServerWorldMap,
    transfers: &mut PendingTransfers,
    what: &str,
    done: impl Fn(&PendingTransfers) -> bool,
) {
    let start = Instant::now();
    loop {
        mods.network_answers(world_map, transfers);
        if done(transfers) {
            return;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "never {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// A server of Replica reporting to `hub`, the content in `content`, with the chunks of the box
/// and of the first two plots.
fn replica_server(content: &Path, hub: &testing::FakeHub) -> (Mods, ServerWorldMap) {
    let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
    let handle = NetworkHandle::new(
        link,
        NetworkInstance::Game("replica".into()),
        Duration::from_millis(20),
    );
    let mut mods = Mods::start_on_network(
        Some(content),
        &[("replica".to_string(), replica_pack())],
        Some(handle),
        // the budgets of a real server, wide: a test runs slower on a busy machine
        ModLimits {
            tick_ms: 2000,
            load_ms: 20_000,
            generate_ms: 2000,
            ..Default::default()
        },
        SEED,
        &void(),
    )
    .unwrap();
    assert!(
        mods.take_notices().is_empty(),
        "the pack loads without a word"
    );

    let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
    let bottom = generator.underground().bottom();
    let worldgen = mods
        .worldgen(generator.terrain().clone(), SEED, bottom, Vec::new())
        .expect("the worldgen of the pack");
    let generator = Arc::new(generator.with_mods(worldgen));
    let mut world_map = ServerWorldMap {
        chunks: ChunkMap::default(),
        ..Default::default()
    };
    for x in -1..=0 {
        for y in 3..=4 {
            for z in -1..=1 {
                let at = IVec3::new(x, y, z);
                world_map
                    .chunks
                    .insert_chunk(at, generator.generate_chunk(at));
            }
        }
    }
    (mods, world_map)
}

#[test]
fn a_game_of_replica_from_the_waiting_to_the_lobby() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = replica_server(content.path(), &hub);

    // The map: the glass box, and the first two plots with their pads, in a void world
    let glass = BlockId::from_name("glass").unwrap();
    let pad = BlockId::from_name("light_gray_concrete").unwrap();
    let floor = BlockId::from_name("white_concrete").unwrap();
    assert_eq!(block_at(&world_map, IVec3::new(0, 64, 0)), Some(glass));
    for plot in [IVec3::ZERO, NEXT_PLOT] {
        assert_eq!(block_at(&world_map, BUILD + plot - IVec3::Y), Some(pad));
        assert_eq!(block_at(&world_map, MODEL + plot - IVec3::Y), Some(pad));
        assert_eq!(block_at(&world_map, BUILD + plot - IVec3::X), Some(floor));
        assert_eq!(block_at(&world_map, BUILD + plot), None);
        assert_eq!(model(&world_map), [], "no model yet");
    }
    assert_eq!(block_at(&world_map, IVec3::new(0, 64, 20)), None, "a gap");

    // The rules of the game
    let mut rules = WorldRules::default();
    mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "mob_spawning", "item_drops", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }

    // Two players come, spawned over the origin as a void world puts them
    mods.events(&mut world_map);
    for (id, name) in [(1, "ann"), (2, "bob")] {
        let player = Player::new(
            id,
            name.into(),
            Vec3::new(0.5, 66.0, 0.5),
            Default::default(),
        );
        world_map.players.insert(id, player);
        world_map.accounts.insert(id, account(id));
        world_map.mod_events.push(ModEvent::Joined(id));
    }
    mods.events(&mut world_map);
    // players only: the option Bots fills a round by default
    mods.run_command("option bots off", 1, &mut world_map);
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    for id in 1..=2 {
        assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
        assert_eq!(
            feet(&world_map, id),
            Vec3::new(0.5, 65.0, 0.5),
            "in the box"
        );
    }

    // The countdown of 20 s, the intro of 5 s, then the first round: each player on its plot,
    // the model shown
    let mut now = 0;
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
        }
    };
    tick((20 + 5) * 20 + 1, &mut mods, &mut world_map);
    assert!(mods.take_notices().is_empty(), "the round runs");
    assert_eq!(
        feet(&world_map, 1),
        Vec3::new(-5.5, 65.0, 23.5),
        "ann on the first plot"
    );
    assert_eq!(
        feet(&world_map, 2),
        Vec3::new(6.5, 65.0, 23.5),
        "bob on the second"
    );
    let shown = model(&world_map);
    let blocks = shown.len();
    assert!(
        [7, 8, 9].contains(&blocks),
        "a model of the first round, the Flower, the Arch, the Candle or the Sign: {shown:?}"
    );
    for (offset, id) in &shown {
        assert_eq!(
            block_at(&world_map, MODEL + NEXT_PLOT + *offset),
            Some(*id),
            "the same model before both plots"
        );
    }
    for id in 1..=2 {
        assert_eq!(
            world_map.players[&id].game_mode,
            GameMode::Adventure,
            "looking"
        );
    }

    // After 5 s of looking the building starts, in survival, with the wool of the model and
    // one more of each colour
    tick(5 * 20, &mut mods, &mut world_map);
    for id in 1..=2 {
        assert_eq!(world_map.players[&id].game_mode, GameMode::Survival, "{id}");
    }
    let mut colours: Vec<BlockId> = shown.iter().map(|(_, id)| *id).collect();
    colours.sort();
    colours.dedup();
    for &colour in &colours {
        let needed = shown.iter().filter(|(_, id)| *id == colour).count() as u32;
        assert_eq!(count(&world_map, 1, item_of(colour)), needed + 1);
    }

    // Ann puts a block of the wrong colour, breaks it (and gets it back), then copies the model
    let black = BlockId::from_name("black_wool").unwrap();
    let (first, _) = shown[0];
    put(&mut world_map, 1, BUILD + first, black);
    mods.events(&mut world_map);
    break_block(&mut world_map, 1, BUILD + first);
    mods.events(&mut world_map);
    assert_eq!(
        count(&world_map, 1, item_of(black)),
        1,
        "the wool given back"
    );
    for (offset, id) in &shown {
        put(&mut world_map, 1, BUILD + *offset, *id);
    }
    mods.events(&mut world_map);
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    assert_eq!(
        world_map.players[&1].game_mode,
        GameMode::Adventure,
        "a perfect copy ends ann's round"
    );

    // Bob copies half the model, puts a block on Ann's pad and breaks a block of his model:
    // neither stays
    let half = blocks / 2;
    for (offset, id) in &shown[..half] {
        put(&mut world_map, 2, BUILD + NEXT_PLOT + *offset, *id);
    }
    let spare = colours[0];
    let before = count(&world_map, 2, item_of(spare));
    // a corner of the pad, empty in the models of the first round
    let empty = IVec3::ZERO;
    assert!(shown.iter().all(|(offset, _)| *offset != empty));
    put(&mut world_map, 2, BUILD + empty, spare);
    let (shown_at, shown_id) = shown[0];
    break_block(&mut world_map, 2, MODEL + NEXT_PLOT + shown_at);
    mods.events(&mut world_map);
    assert_eq!(block_at(&world_map, BUILD + empty), None, "not his plot");
    // given back: `put` took none from his hand, as a client's block would
    assert_eq!(count(&world_map, 2, item_of(spare)), before + 1);
    assert_eq!(
        block_at(&world_map, MODEL + NEXT_PLOT + shown_at),
        Some(shown_id),
        "the model stays"
    );
    assert_eq!(
        world_map.players[&2].game_mode,
        GameMode::Survival,
        "still building"
    );

    // Ann's perfect copy left Bob 15 s: the round is scored, then the next model shows on the
    // cleared plots
    let mut waited = 0;
    while world_map.players[&2].game_mode == GameMode::Survival {
        tick(20, &mut mods, &mut world_map);
        waited += 1;
        assert!(waited <= 15, "Bob hurries");
    }
    tick(5 * 20 + 1, &mut mods, &mut world_map);
    let next = model(&world_map);
    assert!(next.len() >= 7, "a model of the second round: {next:?}");
    assert_ne!(next, shown, "another model");
    assert_eq!(
        block_at(&world_map, BUILD + shown[0].0),
        None,
        "ann's copy cleared"
    );
    assert_eq!(
        block_at(&world_map, BUILD + NEXT_PLOT + shown[0].0),
        None,
        "bob's copy cleared"
    );
    assert_eq!(
        feet(&world_map, 1),
        Vec3::new(-5.5, 65.0, 23.5),
        "back on the plot"
    );

    // Nobody builds the four rounds left: once they are over the results go to the hub
    let mut transfers = PendingTransfers::with_tokens();
    let mut waited = 0;
    while hub.requests("POST /v1/network/results").is_empty() {
        tick(20, &mut mods, &mut world_map);
        mods.network_answers(&mut world_map, &mut transfers);
        waited += 1;
        assert!(waited <= 4 * (5 + 75 + 5) + 5, "the five rounds end");
    }
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    let standings: Vec<(String, u64, bool, i64)> = results["results"]
        .as_array()
        .expect("a list of results")
        .iter()
        .map(|result| {
            (
                result["account"].as_str().unwrap().to_string(),
                result["placement"].as_u64().unwrap(),
                result["won"].as_bool().unwrap(),
                result["score"].as_i64().unwrap(),
            )
        })
        .collect();
    // Ann: a perfect copy with all its time left (15 s and 1.5 s a block), 2 points a second;
    // Bob: half the blocks right, none extra
    let secs = 15 + blocks as i64 * 3 / 2;
    let bob = (half * 100 / blocks) as i64;
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 100 + 2 * secs),
            (account(2).to_string(), 2, false, bob),
        ]
    );

    // The results for 15 s, then everyone goes back to the lobby
    tick(15 * 20, &mut mods, &mut world_map);
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent everyone to the lobby",
        |transfers| transfers.pending().len() == 2,
    );
    let phases: Vec<String> = bodies(&hub, "PUT /v1/network/phase")
        .iter()
        .map(|body| {
            let body: serde_json::Value = serde_json::from_str(body).unwrap();
            body["phase"].as_str().unwrap().to_string()
        })
        .collect();
    for phase in ["waiting", "playing", "ending"] {
        assert!(
            phases.iter().any(|told| told == phase),
            "{phase}: {phases:?}"
        );
    }
}

/// Alone, `/start` starts the game 3 s later, after the intro: five rounds of practice, which win
/// nothing.
#[test]
fn alone_replica_starts_on_start_and_wins_nothing() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = replica_server(content.path(), &hub);
    mods.events(&mut world_map);
    let player = Player::new(
        1,
        "ann".into(),
        Vec3::new(0.5, 66.0, 0.5),
        Default::default(),
    );
    world_map.players.insert(1, player);
    world_map.accounts.insert(1, account(1));
    world_map.mod_events.push(ModEvent::Joined(1));
    mods.events(&mut world_map);
    // players only: the option Bots fills a round by default
    mods.run_command("option bots off", 1, &mut world_map);
    let answer = mods.run_command("start", 1, &mut world_map);
    assert_eq!(answer.as_deref(), Some(""), "Ann was told");
    let mut now = 0;
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
        }
    };
    tick((3 + 5) * 20 + 1, &mut mods, &mut world_map);
    assert_eq!(
        feet(&world_map, 1),
        Vec3::new(-5.5, 65.0, 23.5),
        "on her plot once the intro is over"
    );
    // Ann builds nothing: after the five rounds, her results go to the hub, no win
    let mut transfers = PendingTransfers::with_tokens();
    tick(5 * (5 + 75 + 5) * 20, &mut mods, &mut world_map);
    let start = Instant::now();
    while hub.requests("POST /v1/network/results").is_empty() {
        mods.network_answers(&mut world_map, &mut transfers);
        assert!(start.elapsed() < WAIT_TIMEOUT, "the game ends");
        thread::sleep(Duration::from_millis(10));
    }
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    let result = &results["results"][0];
    assert_eq!(result["placement"], 1);
    assert_eq!(result["won"], false, "practice");
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}

/// Alone, Play again: the results end at once, every plot is cleared (the last model, and what
/// was left on the copy), Ann waits again ready in the box, and her second game is reported as the
/// round after the first.
#[test]
fn alone_replica_plays_again_on_cleared_plots_and_both_games_are_reported() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = replica_server(content.path(), &hub);
    mods.events(&mut world_map);
    let player = Player::new(
        1,
        "ann".into(),
        Vec3::new(0.5, 66.0, 0.5),
        Default::default(),
    );
    world_map.players.insert(1, player);
    world_map.accounts.insert(1, account(1));
    world_map.mod_events.push(ModEvent::Joined(1));
    mods.events(&mut world_map);
    // players only: the option Bots fills a round by default
    mods.run_command("option bots off", 1, &mut world_map);
    let mut now = 0;
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
        }
    };
    let mut transfers = PendingTransfers::with_tokens();
    for round in 0..2 {
        // ready: 3 s, the intro, then the game (Play again made her ready)
        if round == 0 {
            let answer = mods.run_command("start", 1, &mut world_map);
            assert_eq!(answer.as_deref(), Some(""), "Ann was told");
        }
        tick((3 + 5) * 20 + 1, &mut mods, &mut world_map);
        assert_eq!(
            feet(&world_map, 1),
            Vec3::new(-5.5, 65.0, 23.5),
            "{round}: on her plot"
        );
        assert!(!model(&world_map).is_empty(), "{round}: the model shows");
        if round == 0 {
            // the five rounds, each as long as its model: second by second until the results
            // show, which Play again answers
            let mut waited = 0;
            while waited < 5 * (5 + 75 + 5) {
                tick(20, &mut mods, &mut world_map);
                waited += 1;
                if !model(&world_map).is_empty() && ended(&mut mods, &mut world_map) {
                    break;
                }
            }
            wait_hub(
                &mut mods,
                &mut world_map,
                &mut transfers,
                "sent the results",
                |_| hub.requests("POST /v1/network/results").len() == 1,
            );
            assert!(!model(&world_map).is_empty(), "the last model stays");
            // a block left on her copy
            let wool = model(&world_map)[0].1;
            world_map
                .chunks
                .set_block(BUILD, BlockData::new(wool, BlockDirection::Front));
            let chosen = mods.run_command("again", 1, &mut world_map);
            assert_eq!(chosen.as_deref(), Some(""), "Ann chose to play again");
            tick(1, &mut mods, &mut world_map);
            assert!(model(&world_map).is_empty(), "the model went");
            assert_eq!(block_at(&world_map, BUILD), None, "the copy went");
            assert_eq!(world_map.players[&1].game_mode, GameMode::Adventure);
            assert_eq!(
                feet(&world_map, 1),
                Vec3::new(0.5, 65.0, 0.5),
                "back in the box"
            );
            assert!(transfers.pending().is_empty(), "Ann stayed");
        } else {
            tick(5 * (5 + 75 + 5) * 20, &mut mods, &mut world_map);
            wait_hub(
                &mut mods,
                &mut world_map,
                &mut transfers,
                "sent the results",
                |_| hub.requests("POST /v1/network/results").len() == 2,
            );
        }
    }
    let results: Vec<serde_json::Value> = bodies(&hub, "POST /v1/network/results")
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].get("round"), None, "the first as before");
    assert_eq!(results[1]["round"], 1);
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}

/// Nobody stays stuck in a build, and everyone walks where it likes: Ann falls into a hollow
/// model (the owners' Castle, its courtyard walled two blocks high) and is walled in by a ring of
/// wool on her own plot's floor; each time she is taken back onto her plot once she stayed there
/// 2 seconds. Standing on top of the model, on the copy of another plot, or on her own pad, she
/// stays where she is.
#[test]
fn replica_takes_back_a_player_fallen_into_a_hollow_build() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = replica_server(content.path(), &hub);
    mods.events(&mut world_map);
    let player = Player::new(
        1,
        "ann".into(),
        Vec3::new(0.5, 66.0, 0.5),
        Default::default(),
    );
    world_map.players.insert(1, player);
    world_map.accounts.insert(1, account(1));
    world_map.mod_events.push(ModEvent::Joined(1));
    mods.events(&mut world_map);
    // players only: the option Bots fills a round by default
    mods.run_command("option bots off", 1, &mut world_map);
    assert_eq!(
        mods.run_command("start", 1, &mut world_map).as_deref(),
        Some("")
    );
    let mut now = 0;
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
        }
    };
    tick((3 + 5) * 20 + 1, &mut mods, &mut world_map);
    let stand = Vec3::new(-5.5, 65.0, 23.5);
    assert_eq!(feet(&world_map, 1), stand, "on her plot, the model shown");
    let go = |world_map: &mut ServerWorldMap, at: Vec3| {
        world_map.players.get_mut(&1).unwrap().position = at + Vec3::Y * PLAYER_HEIGHT / 2.0;
    };
    let wool = BlockId::from_name("red_wool").unwrap();
    let lay = |world_map: &mut ServerWorldMap, at: IVec3| {
        world_map
            .chunks
            .set_block(at, BlockData::new(wool, BlockDirection::Front));
    };

    // The model becomes a castle, its courtyard of 3 by 3 walled 2 blocks high, empty inside;
    // Ann falls into it
    for y in 0..5 {
        for z in 0..5 {
            for x in 0..5 {
                world_map.chunks.remove_block(MODEL + IVec3::new(x, y, z));
            }
        }
    }
    for y in 0..2 {
        for z in 0..5 {
            for x in 0..5 {
                let wall = x == 0 || x == 4 || z == 0 || z == 4;
                if wall {
                    lay(&mut world_map, MODEL + IVec3::new(x, y, z));
                }
            }
        }
    }
    let courtyard = (MODEL + IVec3::new(2, 0, 2)).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    go(&mut world_map, courtyard);
    tick(20, &mut mods, &mut world_map);
    assert_eq!(
        feet(&world_map, 1),
        courtyard,
        "not at once: she may climb out"
    );
    tick(2 * 20, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), stand, "out of the model");

    // On top of the model's wall she may stand and look
    let wall_top = (MODEL + IVec3::new(0, 2, 0)).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    go(&mut world_map, wall_top);
    tick(4 * 20, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), wall_top, "on the model");

    // The copy of the plot next to hers is not hers, but she may walk there
    let other = (BUILD + NEXT_PLOT + IVec3::new(2, 0, 2)).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    go(&mut world_map, other);
    tick(4 * 20, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), other, "on the other's plot");

    // Her own pad is hers while the round is: she stays on it
    let own = (BUILD + IVec3::new(2, 0, 2)).as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    go(&mut world_map, own);
    tick(20, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), own, "on her own pad");

    // Walled in on the floor of her plot, by a ring of wool two blocks high: taken back once
    // she stayed there 2 seconds
    let cell = IVec3::new(-3, 65, 23);
    for side in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        for y in 0..2 {
            lay(&mut world_map, cell + side + IVec3::Y * y);
        }
    }
    let walled = cell.as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    go(&mut world_map, walled);
    tick(20, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), walled, "not at once: she may be busy");
    tick(2 * 20, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), stand, "out of the ring");

    // On her plot, in the open, she stays where she is
    tick(4 * 20, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), stand);

    // The compass of return, in the last slot of her hotbar, takes her back onto her plot from
    // anywhere; it is given back once the game empties her inventory
    let compass = ItemId::from_name("compass").unwrap();
    let slot = |world_map: &ServerWorldMap| {
        world_map.players[&1]
            .inventory
            .inner
            .get(&8)
            .map(|stack| (stack.item_id, stack.nb))
    };
    assert_eq!(slot(&world_map), Some((compass, 1)));
    assert_eq!(count(&world_map, 1, compass), 1);
    go(&mut world_map, other);
    let used = UsedItem {
        item: compass,
        target: None,
        against: None,
    };
    mods.use_item(1, used, &mut world_map);
    assert_eq!(feet(&world_map, 1), stand, "back on her plot");
    world_map
        .players
        .get_mut(&1)
        .unwrap()
        .inventory
        .inner
        .clear();
    tick(1, &mut mods, &mut world_map);
    assert_eq!(slot(&world_map), Some((compass, 1)), "given back");
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}
