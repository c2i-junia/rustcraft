//! The Maze (`data/network/course/`), the network pack as a server of the official network runs
//! it (`--network-pack course --ephemeral --world-type void`): its worldgen lays the layouts of
//! jumps in a void world, and its gameplay plays the month's, a whole round with two players, from
//! the waiting to the way back to the lobby, with a hub of the tests: one runs the course
//! checkpoint by checkpoint (teleported from zone to zone), falls and comes back to its last
//! checkpoint, and finishes; the other stops at the first checkpoint, and the round ends at its
//! time limit; the finisher's run goes to the hub as a ghost of the layout. A race of three has a
//! gate at the first checkpoint, where the last one is out. Its mods are built by
//! `just build-mods course`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, WorldGenSettings, WorldPreset, WorldRules};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn course_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/course");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods course",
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

/// The hub of the test: every phase taken, the results credited, a lobby for everyone, every
/// ghost kept and none to load.
fn hub() -> testing::FakeHub {
    testing::FakeHub::start(|route| match route {
        _ if route.starts_with("PUT /v1/network/ghosts/") => {
            (200, r#"{"best":true,"record":true}"#.into())
        }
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
    uuid::Uuid::from_u128(0xc000 + u128::from(player))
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

/// The feet of a player in the box at the spawn, where the players wait and those out watch
/// (`common::WAITING_SPAWN`).
const BOX: Vec3 = Vec3::new(0.5, 65.0, 0.5);

/// How far apart along z the layouts are (`common::STRIP`), and how many there are.
const STRIP: i32 = 40;
const LAYOUTS: i32 = 12;

/// The feet of a player standing on each checkpoint of the layout whose strip is centred on `z0`
/// (`common::Course`): the start, the three checkpoints and the finish, a block higher each.
fn checkpoints(z0: i32) -> [Vec3; 5] {
    std::array::from_fn(|index| {
        let index = index as f32;
        Vec3::new(10.5 + 40.0 * index, 65.0 + index, z0 as f32 + 0.5)
    })
}

/// The server's tick, and the ticks since the round started.
struct Clock {
    now: u64,
    elapsed: u64,
}

/// Puts the feet of `player` at `feet`, as if it walked there.
fn put(world_map: &mut ServerWorldMap, player: u64, feet: Vec3) {
    world_map.players.get_mut(&player).unwrap().position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
}

/// A server of The Maze reporting to `hub`, with `players` come into the box at the spawn, its
/// round started on the month's layout after the countdown of 20 s and the intro of 5, and the
/// chunks of the box and of that layout: the centre of its strip along z, and the server's tick.
fn start(
    content: &Path,
    hub: &testing::FakeHub,
    players: &[(u64, &str)],
) -> (Mods, ServerWorldMap, i32, u64) {
    let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
    let handle = NetworkHandle::new(
        link,
        NetworkInstance::Game("course".into()),
        Duration::from_millis(20),
    );
    let mut mods = Mods::start_on_network(
        Some(content),
        &[("course".to_string(), course_pack())],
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
    let mut world_map = ServerWorldMap {
        chunks: ChunkMap::default(),
        ..Default::default()
    };

    // The players come, spawned over the origin as a void world puts them, and wait in the box
    // there, whatever the layout: a client enters the game once the chunks around its spawn came
    mods.events(&mut world_map);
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
    mods.events(&mut world_map);
    // players only: the option Bots fills a round by default
    if let Some(&(first, _)) = players.first() {
        mods.run_command("option bots off", first, &mut world_map);
    }
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    for &(id, _) in players {
        assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
        assert_eq!(feet(&world_map, id), BOX, "in the box");
    }

    // The countdown of 20 s and the intro of 5: the round starts on the month's layout, its
    // start the players' spawn
    let mut now = 0;
    for _ in 0..25 * 20 {
        now += 1;
        mods.tick(now, &mut world_map);
        world_map.ghosts.tick(&world_map.players);
    }
    assert!(mods.take_notices().is_empty(), "the round started");
    let start = world_map.mod_spawns[&players[0].0];
    let z0 = (start.z - 0.5) as i32;
    assert!(
        z0 % STRIP == 0 && (0..LAYOUTS * STRIP).contains(&z0) && start.x == 10.5,
        "the start of a layout: {start}"
    );

    // The chunks of the box, and of the layout from its start to its finish
    let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
    let bottom = generator.underground().bottom();
    let worldgen = mods
        .worldgen(generator.terrain().clone(), SEED, bottom, Vec::new())
        .expect("the worldgen of the pack");
    let generator = Arc::new(generator.with_mods(worldgen));
    let mut chunks: Vec<IVec3> = (-1..=0)
        .flat_map(|x| (-1..=0).map(move |z| IVec3::new(x, 4, z)))
        .collect();
    for x in -1..=11 {
        for z in (z0 - 16).div_euclid(16)..=(z0 + 16).div_euclid(16) {
            chunks.push(IVec3::new(x, 4, z));
        }
    }
    for at in chunks {
        if !world_map.chunks.is_chunk_loaded(at) {
            world_map
                .chunks
                .insert_chunk(at, generator.generate_chunk(at));
        }
    }
    (mods, world_map, z0, now)
}

/// The block under `feet`.
fn under(feet: Vec3) -> IVec3 {
    IVec3::new(
        feet.x.floor() as i32,
        feet.y as i32 - 1,
        feet.z.floor() as i32,
    )
}

#[test]
fn a_round_of_the_maze_from_the_start_to_the_finish() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map, z0, now) = start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    let layout = z0 / STRIP;
    let points = checkpoints(z0);

    // The map: the glass box, and the course from the start to the finish, both lines of the
    // first section between
    let glass = BlockId::from_name("glass").unwrap();
    let gold = BlockId::from_name("gold_block").unwrap();
    let checkpoint = BlockId::from_name("light_blue_wool").unwrap();
    assert_eq!(block_at(&world_map, IVec3::new(0, 64, 0)), Some(glass));
    assert_eq!(
        block_at(&world_map, under(points[0])),
        Some(gold),
        "the start"
    );
    for feet in &points[1..4] {
        assert_eq!(
            block_at(&world_map, under(*feet)),
            Some(checkpoint),
            "{feet}"
        );
    }
    assert_eq!(
        block_at(&world_map, under(points[4])),
        Some(gold),
        "the finish"
    );
    assert_eq!(
        block_at(&world_map, IVec3::new(10, 63, z0)),
        None,
        "over the void"
    );
    for (name, what) in [
        ("lime_wool", "the normal line"),
        ("purple_concrete", "the expert line"),
    ] {
        let block = BlockId::from_name(name).unwrap();
        let laid = (13..48).any(|x| {
            (64..=66).any(|y| {
                (z0 - 14..=z0 + 14)
                    .any(|z| block_at(&world_map, IVec3::new(x, y, z)) == Some(block))
            })
        });
        assert!(laid, "{what}");
    }

    // The rules of the game
    let mut rules = WorldRules::default();
    mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "mob_spawning", "item_drops", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }
    // The jumps are made for a plain jump: no mantle onto the walls of two, no slide's long
    // jump, no kick
    for rule in [
        "sliding",
        "mantling",
        "wall_kicking",
        "gliding",
        "grappling",
    ] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }

    // The round: both on the start, in adventure
    let mut clock = Clock { now, elapsed: 0 };
    let tick = |clock: &mut Clock,
                ticks: u64,
                step: u64,
                mods: &mut Mods,
                world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            clock.now += step;
            mods.tick(clock.now, world_map);
            // the recordings of the ghosts, as `ghosts_system` takes them
            world_map.ghosts.tick(&world_map.players);
        }
    };
    for id in 1..=2 {
        assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
        let at = feet(&world_map, id);
        assert_eq!(
            block_at(&world_map, under(at)),
            Some(gold),
            "{id} on the start: {at}"
        );
        assert_eq!(world_map.mod_spawns.get(&id), Some(&points[0]), "{id}");
    }
    // the round's clock, in ticks: it started on the last one
    let play = |clock: &mut Clock, ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        tick(clock, ticks, 1, mods, world_map);
        clock.elapsed += ticks;
    };

    // Ann falls off the course before any checkpoint: back to the start
    play(&mut clock, 20, &mut mods, &mut world_map);
    put(&mut world_map, 1, Vec3::new(20.5, 40.0, z0 as f32 + 0.5));
    play(&mut clock, 1, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), points[0], "back on the start");

    // Ann reaches the first checkpoint, then falls: back to it, not to the start
    put(&mut world_map, 1, points[1]);
    play(&mut clock, 1, &mut mods, &mut world_map);
    assert_eq!(world_map.mod_spawns.get(&1), Some(&points[1]));
    put(&mut world_map, 1, Vec3::new(55.5, 30.0, z0 as f32 + 1.5));
    play(&mut clock, 1, &mut mods, &mut world_map);
    assert_eq!(
        feet(&world_map, 1),
        points[1],
        "back on the first checkpoint"
    );
    // Bob reaches it too, and stays there
    put(&mut world_map, 2, points[1]);
    play(&mut clock, 1, &mut mods, &mut world_map);
    assert_eq!(world_map.mod_spawns.get(&2), Some(&points[1]));

    // Ann goes on from checkpoint to checkpoint, a second each, to the finish
    for (index, feet_at) in points.iter().enumerate().skip(2) {
        play(&mut clock, 20, &mut mods, &mut world_map);
        put(&mut world_map, 1, *feet_at);
        play(&mut clock, 1, &mut mods, &mut world_map);
        assert_eq!(
            world_map.mod_spawns.get(&1),
            Some(feet_at),
            "checkpoint {index}"
        );
    }
    let finish_ms = clock.elapsed * 50;
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    // her run goes to the hub as a ghost, from the start to the finish; Bob's is still recorded
    let mut transfers = PendingTransfers::with_tokens();
    // a ghost of this layout alone
    let course = format!("maze1-{layout:02}");
    let saved = format!("PUT /v1/network/ghosts/{course}/{}", account(1));
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent the ghost",
        |_| !hub.requests(&saved).is_empty(),
    );
    let [upload] = &bodies(&hub, &saved)[..] else {
        panic!("the ghost once");
    };
    let upload: rustcraft_protocol::api::GhostUpload = serde_json::from_str(upload).unwrap();
    assert_eq!(upload.time_ms, finish_ms);
    let bytes = rustcraft_protocol::api::ghost_bytes(&upload.data).unwrap();
    let ghost = server::ghosts::decode(&bytes).unwrap();
    assert_eq!(ghost.name, "ann");
    assert_eq!(
        ghost.samples.len() as u64,
        clock.elapsed + 1,
        "a sample a tick, from the start's to the finish's"
    );
    let path: Vec<Vec3> = ghost
        .samples
        .iter()
        .map(|sample| sample.position())
        .collect();
    for feet_at in &points[1..] {
        let centre = *feet_at + Vec3::Y * PLAYER_HEIGHT / 2.0;
        assert!(
            path.iter().any(|at| at.distance(centre) < 0.1),
            "through {feet_at}"
        );
    }
    assert!(world_map.ghosts.is_recording(2), "Bob runs on");
    // both asked the hub for their best, for the next start
    for id in 1..=2 {
        let asked = format!("GET /v1/network/ghosts/{course}/{}", account(id));
        assert_eq!(hub.requests(&asked).len(), 1, "{asked}");
    }
    // finished, she stays free on the finish, and a fall takes her back there
    put(&mut world_map, 1, Vec3::new(160.5, 50.0, z0 as f32 + 0.5));
    play(&mut clock, 1, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), points[4], "back on the finish");
    assert_eq!(world_map.players[&1].game_mode, GameMode::Adventure);
    assert!(
        hub.requests("POST /v1/network/results").is_empty(),
        "Bob still runs"
    );

    // The time is up after 5 minutes: the round ends, its results sent once
    tick(&mut clock, 6000 / 200, 200, &mut mods, &mut world_map);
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
    let standings: Vec<(String, u64, bool, Option<u64>)> = results["results"]
        .as_array()
        .expect("a list of results")
        .iter()
        .map(|result| {
            (
                result["account"].as_str().unwrap().to_string(),
                result["placement"].as_u64().unwrap(),
                result["won"].as_bool().unwrap(),
                result["time_ms"].as_u64(),
            )
        })
        .collect();
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, Some(finish_ms)),
            (account(2).to_string(), 2, false, None),
        ],
        "the finisher first, with her time"
    );

    // The results for 15 s, then everyone goes back to the lobby; no second report
    tick(&mut clock, 15 * 20, 1, &mut mods, &mut world_map);
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent everyone to the lobby",
        |transfers| transfers.pending().len() == 2,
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
    assert_eq!(sent, [1, 2]);
    assert!(!world_map.ghosts.is_recording(2), "Bob's run let go");
    assert_eq!(hub.requests("POST /v1/network/results").len(), 1, "once");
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
fn a_race_of_three_shuts_the_last_one_out_at_the_first_gate() {
    let content = content();
    let hub = hub();
    let players = [(1, "ann"), (2, "bob"), (3, "cid")];
    let (mut mods, mut world_map, z0, mut now) = start(content.path(), &hub, &players);
    let points = checkpoints(z0);
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
            world_map.ghosts.tick(&world_map.players);
        }
    };
    // Ann passes the first gate: one of its two places left, Cid still runs
    tick(20, &mut mods, &mut world_map);
    put(&mut world_map, 1, points[1]);
    tick(1, &mut mods, &mut world_map);
    assert_eq!(world_map.mod_spawns.get(&1), Some(&points[1]));

    // Bob takes the last place: the gate shuts, Cid is out and watches from the box
    tick(20, &mut mods, &mut world_map);
    put(&mut world_map, 2, points[1]);
    tick(1, &mut mods, &mut world_map);
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    assert_eq!(feet(&world_map, 3), BOX, "in the box");
    // too late for him to come through
    put(&mut world_map, 3, points[1]);
    tick(1, &mut mods, &mut world_map);
    assert_ne!(world_map.mod_spawns.get(&3), Some(&points[1]));

    // the two left go on to the finish: the round ends, Cid last
    for feet_at in &points[2..] {
        tick(20, &mut mods, &mut world_map);
        put(&mut world_map, 1, *feet_at);
        put(&mut world_map, 2, *feet_at);
        tick(1, &mut mods, &mut world_map);
    }
    let mut transfers = PendingTransfers::with_tokens();
    tick(20, &mut mods, &mut world_map);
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
    let mut standings: Vec<(String, u64, bool, bool)> = results["results"]
        .as_array()
        .expect("a list of results")
        .iter()
        .map(|result| {
            (
                result["account"].as_str().unwrap().to_string(),
                result["placement"].as_u64().unwrap(),
                result["won"].as_bool().unwrap(),
                result["time_ms"].as_u64().is_some(),
            )
        })
        .collect();
    standings.sort_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0)));
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, true),
            (account(2).to_string(), 1, true, true),
            (account(3).to_string(), 3, false, false),
        ],
        "both finishers on the same tick share the first place; Cid last, with no time"
    );
}
