//! Breaking Ground (`data/network/floor/`), the network pack as a server of the official network
//! runs it (`--network-pack floor --ephemeral --world-type void`): its worldgen lays the three
//! floors of snow in a void world, and its gameplay plays a whole round with three players, from
//! the waiting to the way back to the lobby, with a hub of the tests, and two rounds of two
//! players who play again. Its mods are built by `just build-mods floor`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::game_mode::{DamageSource, GameMode};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn floor_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/floor");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods floor",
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
    uuid::Uuid::from_u128(0xf100 + u128::from(player))
}

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

fn block_at(world_map: &ServerWorldMap, pos: IVec3) -> Option<BlockId> {
    world_map.chunks.get_block(pos).map(|block| block.id)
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

/// A server of Breaking Ground reporting to `hub`, the content in `content`, with the chunks of
/// its map.
fn floor_server(content: &Path, hub: &testing::FakeHub) -> (Mods, ServerWorldMap) {
    let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
    let handle = NetworkHandle::new(
        link,
        NetworkInstance::Game("floor".into()),
        Duration::from_millis(20),
    );
    let mut mods = Mods::start_on_network(
        Some(content),
        &[("floor".to_string(), floor_pack())],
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
        for y in 0..=4 {
            for z in -1..=0 {
                let at = IVec3::new(x, y, z);
                world_map
                    .chunks
                    .insert_chunk(at, generator.generate_chunk(at));
            }
        }
    }
    (mods, world_map)
}

/// The players `players` come, spawned over the origin as a void world puts them.
fn come(mods: &mut Mods, world_map: &mut ServerWorldMap, players: &[(u64, &str)]) {
    mods.events(world_map);
    for &(id, name) in players {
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
    mods.events(world_map);
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}

#[test]
fn a_round_of_breaking_ground_from_the_waiting_to_the_lobby() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);

    // The map: three floors of snow, and the glass box over them, in a void world
    let snow = BlockId::from_name("snow").unwrap();
    let glass = BlockId::from_name("glass").unwrap();
    for y in [50, 38, 26] {
        assert_eq!(block_at(&world_map, IVec3::new(0, y, 0)), Some(snow), "{y}");
        assert_eq!(
            block_at(&world_map, IVec3::new(-14, y, 0)),
            Some(snow),
            "{y}"
        );
        assert_eq!(block_at(&world_map, IVec3::new(0, y + 1, 0)), None);
    }
    assert_eq!(block_at(&world_map, IVec3::new(0, 64, 0)), Some(glass));
    assert_eq!(block_at(&world_map, IVec3::new(0, 20, 0)), None);
    assert_eq!(block_at(&world_map, IVec3::new(-15, 50, -15)), None);

    // The rules of the game
    let mut rules = WorldRules::default();
    mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "mob_spawning", "item_drops", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }

    // Three players come, spawned over the origin as a void world puts them
    come(
        &mut mods,
        &mut world_map,
        &[(1, "ann"), (2, "bob"), (3, "cat")],
    );
    for id in 1..=3 {
        assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
        assert_eq!(
            feet(&world_map, id),
            Vec3::new(0.5, 65.0, 0.5),
            "in the box"
        );
    }

    // The countdown of 20 s and the intro of 5, then the round: each player on the top floor,
    // with a shovel
    let mut now = 0;
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
        }
    };
    tick(25 * 20 - 1, &mut mods, &mut world_map);
    assert_eq!(
        world_map.players[&1].game_mode,
        GameMode::Adventure,
        "not yet"
    );
    tick(2, &mut mods, &mut world_map);
    let shovel = ItemId::from_name("diamond_shovel").unwrap();
    let mut starts = Vec::new();
    for id in 1..=3 {
        let player = &world_map.players[&id];
        assert_eq!(player.game_mode, GameMode::Survival, "{id}");
        let at = feet(&world_map, id);
        assert_eq!(at.y, 51.0, "{id} on the top floor");
        let under = IVec3::new(at.x.floor() as i32, 50, at.z.floor() as i32);
        assert_eq!(block_at(&world_map, under), Some(snow), "{id} on snow");
        assert!(
            player
                .inventory
                .inner
                .values()
                .any(|stack| stack.item_id == shovel),
            "{id} has a shovel"
        );
        starts.push(under);
    }
    starts.dedup();
    assert_eq!(starts.len(), 3, "each its own place: {starts:?}");

    // After the first seconds, the snow under a player's feet crumbles
    tick(4 * 20, &mut mods, &mut world_map);
    assert_eq!(block_at(&world_map, starts[0]), Some(snow), "not yet");
    tick(2 * 20, &mut mods, &mut world_map);
    for (id, under) in starts.iter().enumerate() {
        assert_eq!(block_at(&world_map, *under), None, "under {}", id + 1);
    }
    assert_eq!(
        block_at(&world_map, starts[0] + IVec3::X * 3),
        Some(snow),
        "only there"
    );

    // Bob falls below the last floor: out, back in the box
    world_map.players.get_mut(&2).unwrap().position.y = 10.0;
    tick(1, &mut mods, &mut world_map);
    assert_eq!(world_map.players[&2].game_mode, GameMode::Adventure);
    assert_eq!(feet(&world_map, 2), Vec3::new(0.5, 65.0, 0.5));
    assert_eq!(world_map.players[&3].game_mode, GameMode::Survival);

    // Cat dies (the void): out too, and Ann, the last one standing, wins
    world_map
        .players
        .get_mut(&3)
        .unwrap()
        .hurt(100, DamageSource::Void);
    mods.events(&mut world_map);
    tick(1, &mut mods, &mut world_map);
    let mut transfers = PendingTransfers::with_tokens();
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent the results",
        |_| !hub.requests("POST /v1/network/results").is_empty(),
    );
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    let standings: Vec<(String, u64, bool)> = results["results"]
        .as_array()
        .expect("a list of results")
        .iter()
        .map(|result| {
            (
                result["account"].as_str().unwrap().to_string(),
                result["placement"].as_u64().unwrap(),
                result["won"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true),
            (account(3).to_string(), 2, false),
            (account(2).to_string(), 3, false),
        ],
        "the last out first"
    );
    assert_eq!(
        world_map.players[&1].game_mode,
        GameMode::Adventure,
        "the podium"
    );

    // The results for 15 s, then everyone goes back to the lobby
    tick(15 * 20, &mut mods, &mut world_map);
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent everyone to the lobby",
        |transfers| transfers.pending().len() == 3,
    );
    let mut sent: Vec<u64> = transfers
        .pending()
        .iter()
        .map(|transfer| {
            assert_eq!(transfer.address, "203.0.113.7:25000");
            transfer.client
        })
        .collect();
    sent.sort();
    assert_eq!(sent, [1, 2, 3]);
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

#[test]
fn two_players_ready_skip_the_countdown() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);
    come(&mut mods, &mut world_map, &[(1, "ann"), (2, "bob")]);
    let mut now = 0;
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
        }
    };
    // the countdown of 20 s runs; a second later, both say they are ready
    tick(20, &mut mods, &mut world_map);
    for id in [1, 2] {
        let answer = mods.run_command("start", id, &mut world_map);
        assert_eq!(answer.as_deref(), Some(""), "everyone was told");
    }
    // the round starts 3 s later and its intro of 5, not 19
    tick(8 * 20 - 1, &mut mods, &mut world_map);
    assert_eq!(
        world_map.players[&1].game_mode,
        GameMode::Adventure,
        "not yet"
    );
    tick(2, &mut mods, &mut world_map);
    for id in [1, 2] {
        assert_eq!(world_map.players[&id].game_mode, GameMode::Survival, "{id}");
        assert_eq!(feet(&world_map, id).y, 51.0, "{id} on the top floor");
    }
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}

#[test]
fn two_players_play_again_on_the_snow_put_back_and_both_rounds_are_reported() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);
    let snow = BlockId::from_name("snow").unwrap();
    come(&mut mods, &mut world_map, &[(1, "ann"), (2, "bob")]);
    let mut now = 0;
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
        }
    };
    let mut transfers = PendingTransfers::with_tokens();
    let mut played = Vec::new();
    for round in 0..2 {
        // both ready: 3 s, the intro, then the round
        for id in [1, 2] {
            let ready = round == 1 || mods.run_command("start", id, &mut world_map).is_some();
            assert!(ready, "{id} ready");
        }
        tick(8 * 20 + 1, &mut mods, &mut world_map);
        let mut under = Vec::new();
        for id in [1, 2] {
            assert_eq!(
                world_map.players[&id].game_mode,
                GameMode::Survival,
                "{round}: {id}"
            );
            let at = feet(&world_map, id);
            assert_eq!(at.y, 51.0, "{round}: {id} on the top floor");
            under.push(IVec3::new(at.x.floor() as i32, 50, at.z.floor() as i32));
        }
        // the snow under them crumbles, and a dig makes a hole elsewhere
        tick(7 * 20, &mut mods, &mut world_map);
        for cell in &under {
            assert_eq!(block_at(&world_map, *cell), None, "{round}: crumbled");
        }
        played.push(under);
        // one of them falls: the other wins
        let loser = 2 - round as u64;
        world_map.players.get_mut(&loser).unwrap().position.y = 10.0;
        tick(1, &mut mods, &mut world_map);
        wait_hub(
            &mut mods,
            &mut world_map,
            &mut transfers,
            "sent the results",
            |_| hub.requests("POST /v1/network/results").len() == round + 1,
        );
        tick(20, &mut mods, &mut world_map);
        if round == 0 {
            // both choose to play again: the results end at once, and no one leaves
            for id in [1, 2] {
                let chosen = mods.run_command("again", id, &mut world_map);
                assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
            }
            tick(1, &mut mods, &mut world_map);
            for id in [1, 2] {
                assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
                assert_eq!(
                    feet(&world_map, id),
                    Vec3::new(0.5, 65.0, 0.5),
                    "in the box"
                );
            }
            // the snow came back on every floor
            for y in [50, 38, 26] {
                for x in -14..=14 {
                    let cell = IVec3::new(x, y, 0);
                    assert_eq!(block_at(&world_map, cell), Some(snow), "{cell}");
                }
            }
            for cell in &played[0] {
                assert_eq!(block_at(&world_map, *cell), Some(snow), "put back");
            }
        }
    }
    // each round reported, the second with its number
    let results: Vec<serde_json::Value> = bodies(&hub, "POST /v1/network/results")
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].get("round"), None, "the first as before");
    assert_eq!(results[1]["round"], 1);
    let winner = |results: &serde_json::Value| results["results"][0]["account"].clone();
    assert_eq!(winner(&results[0]), account(1).to_string());
    assert_eq!(winner(&results[1]), account(2).to_string());
    // the hub was told the instance waits again, between the two rounds
    let phases: Vec<String> = bodies(&hub, "PUT /v1/network/phase")
        .iter()
        .map(|body| {
            let body: serde_json::Value = serde_json::from_str(body).unwrap();
            body["phase"].as_str().unwrap().to_string()
        })
        .collect();
    let back = phases
        .windows(2)
        .filter(|pair| pair[0] == "ending" && pair[1] == "waiting")
        .count();
    assert_eq!(back, 1, "{phases:?}");
    assert!(transfers.pending().is_empty(), "no one went to the lobby");
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}
