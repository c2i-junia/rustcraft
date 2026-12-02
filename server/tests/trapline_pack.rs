//! Trapline (`data/network/trapline/`), the network pack as a server of the official network
//! runs it (`--network-pack trapline --ephemeral --world-type void`): its worldgen lays the
//! corridor, its traps, the pen and the gallery in a void world, and its gameplay plays a duel
//! and a hunt with a hub of the tests. The runners stand where their moves would have taken
//! them, as a client's moves put them; the trapper's presses light the lamps of the buttons, as
//! the server's signal does (checked apart with `shared::world::signal::SignalSim`). Its mods
//! are built by `just build-mods trapline`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::signal::{state, SignalContext, SignalSim};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, WorldGenSettings, WorldPreset, WorldRules,
};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const SEED: u32 = 13;

/// The folder of the pack, its mods built.
fn trapline_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/trapline");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods trapline",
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
    uuid::Uuid::from_u128(0x7a00 + u128::from(player))
}

fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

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

/// The map of `common`, as the test reads it: the floor's top, the pen, the checkpoints, the
/// finish, the gallery's floor, and the traps (their x on the corridor, their lamp's x).
const FLOOR_TOP: f32 = 65.0;
const PEN: Vec3 = Vec3::new(-2.5, 65.0, 0.5);
const CHECKPOINT_1: Vec3 = Vec3::new(33.0, 65.0, 0.5);
const FINISH_X: f32 = 96.0;
const GALLERY_Y: f32 = 69.0;
const PIT: usize = 0;
const GUST: usize = 1;
const GATE: usize = 2;
const FLAMES: usize = 3;
const TRAPS: [[i32; 2]; 8] = [
    [8, 11],
    [18, 21],
    [26, 27],
    [38, 42],
    [50, 54],
    [59, 62],
    [72, 73],
    [82, 87],
];
/// The cooldowns of the first four traps, in ticks: the pit, the gust, the gate, the flames.
const COOLDOWNS: [u64; 4] = [120, 100, 160, 80];
const TELEGRAPH: u64 = 10;

fn lamp(trap: usize) -> IVec3 {
    let [x0, x1] = TRAPS[trap];
    IVec3::new((x0 + x1) / 2, 69, 5)
}

fn runner_light(trap: usize) -> IVec3 {
    let [x0, x1] = TRAPS[trap];
    IVec3::new((x0 + x1) / 2, 67, -3)
}

/// Feet on the corridor at `x`, in its middle.
fn on_floor(x: f32) -> Vec3 {
    Vec3::new(x, FLOOR_TOP, 0.5)
}

struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
}

impl Game {
    fn start(content: &Path, hub: &testing::FakeHub, players: &[(u64, &str)]) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("trapline".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("trapline".to_string(), trapline_pack())],
            Some(handle),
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
        for x in -1..=6 {
            for y in 3..=4 {
                for z in -1..=0 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        mods.events(&mut world_map);
        for &(id, name) in players {
            let player = Player::new(id, name.into(), PEN + Vec3::Y * 0.9, Default::default());
            world_map.players.insert(id, player);
            world_map.accounts.insert(id, account(id));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        Game {
            mods,
            world_map,
            now: 0,
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
            self.mods.events(&mut self.world_map);
            self.mods.end_tick();
        }
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5, and its pen
    /// opens 3 s after that.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(8 * 20 + 1);
    }

    fn id(&self, at: IVec3) -> Option<BlockId> {
        self.world_map.chunks.get_block(at).map(|block| block.id)
    }

    /// `player` is where its moves took it: the next tick sees it there.
    fn move_to(&mut self, player: u64, feet: Vec3) {
        let found = self.world_map.players.get_mut(&player).unwrap();
        found.position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
        self.tick(1);
    }

    /// The trapper presses the button of `trap`: its lamp lights for a second, as the signal
    /// lights it, then goes out.
    fn press(&mut self, trap: usize) {
        let lit = BlockData::new(
            BlockId::from_name("lit_signal_lamp").unwrap(),
            BlockDirection::Front,
        );
        self.world_map.chunks.set_block(lamp(trap), lit);
        self.tick(1);
        let lamp_block = BlockData::new(
            BlockId::from_name("signal_lamp").unwrap(),
            BlockDirection::Front,
        );
        self.world_map.chunks.set_block(lamp(trap), lamp_block);
    }

    fn results(&mut self, hub: &testing::FakeHub, within: u64) -> Vec<(String, u64, bool, i64)> {
        self.tick(within);
        let mut transfers = PendingTransfers::with_tokens();
        let start = Instant::now();
        while hub.requests("POST /v1/network/results").is_empty() {
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            assert!(start.elapsed() < WAIT_TIMEOUT, "the game ends");
            thread::sleep(Duration::from_millis(10));
        }
        let [results] = &bodies(hub, "POST /v1/network/results")[..] else {
            panic!("the results once");
        };
        let results: serde_json::Value = serde_json::from_str(results).unwrap();
        results["results"]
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
            .collect()
    }
}

#[test]
fn a_duel_of_trapline_one_runs_the_other_traps_then_they_swap() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // The map: the corridor and its traps, the pen's gate, the lights, the gallery's buttons
    assert_eq!(game.id(IVec3::new(0, 64, 0)), named("hewn_stone"));
    assert_eq!(game.id(IVec3::new(9, 64, 0)), named("chiseled_stone"));
    assert_eq!(game.id(IVec3::new(40, 64, 0)), named("basalt"));
    assert_eq!(
        game.id(IVec3::new(0, 65, 0)),
        named("glass"),
        "the pen's gate"
    );
    assert_eq!(game.id(lamp(PIT)), named("signal_lamp"));
    assert_eq!(game.id(lamp(PIT) + IVec3::Y), named("stone_button"));
    assert_eq!(game.id(runner_light(PIT)), named("lime_concrete"));
    assert_eq!(game.id(IVec3::new(0, 68, 6)), named("spruce_planks"));
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [("pvp", false), ("hunger", false), ("fall_damage", false)] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }

    // Both ready: Ann runs from the pen, Bob traps from the gallery; the pen opens at the go
    game.ready(&[1, 2]);
    assert!(
        feet(&game.world_map, 1).distance(PEN) < 1.0,
        "Ann in the pen"
    );
    assert!(
        feet(&game.world_map, 2).y >= GALLERY_Y - 0.01,
        "Bob in the gallery"
    );
    game.tick(3 * 20);
    assert_eq!(game.id(IVec3::new(0, 65, 0)), None, "the pen open");

    // Ann on the pit; Bob presses it: it shows it is coming, then opens; she falls through it
    // and starts again in the pen, a catch for Bob
    game.move_to(1, on_floor(9.5));
    game.press(PIT);
    let fired = game.now;
    assert_eq!(game.id(IVec3::new(9, 64, 0)), named("orange_concrete"));
    assert_eq!(game.id(runner_light(PIT)), named("orange_concrete"));
    game.tick(TELEGRAPH);
    assert_eq!(game.id(IVec3::new(9, 64, 0)), None, "the pit open");
    assert_eq!(game.id(runner_light(PIT)), named("red_concrete"));
    game.move_to(1, Vec3::new(9.5, 50.0, 0.5));
    assert!(
        feet(&game.world_map, 1).distance(PEN) < 1.0,
        "back in the pen"
    );
    // pressed again while it recharges, it does nothing; it closes, then is ready 6 s after
    // the press, its light yellow in its last second
    game.press(PIT);
    game.tick(30);
    assert_eq!(game.id(IVec3::new(9, 64, 0)), named("chiseled_stone"));
    game.tick(fired + COOLDOWNS[PIT] - 1 - game.now);
    assert_eq!(game.id(runner_light(PIT)), named("yellow_concrete"));
    game.tick(1);
    assert_eq!(game.id(runner_light(PIT)), named("lime_concrete"));

    // The flames burn her on the floor, not in the air; she starts again from the checkpoint
    // she passed
    game.move_to(1, on_floor(34.5));
    game.move_to(1, Vec3::new(39.5, FLOOR_TOP + 1.0, 0.5));
    game.press(FLAMES);
    game.tick(TELEGRAPH);
    assert_eq!(game.id(IVec3::new(40, 64, 0)), named("magma"));
    assert!(feet(&game.world_map, 1).x > 39.0, "in the air, not burnt");
    game.move_to(1, on_floor(39.5));
    assert!(
        feet(&game.world_map, 1).distance(CHECKPOINT_1) < 1.0,
        "burnt"
    );

    // The gust throws her off the corridor: her fall is Bob's catch
    game.move_to(1, on_floor(19.5));
    game.press(GUST);
    game.tick(TELEGRAPH);
    assert!(
        game.world_map.players[&1].velocity.z < -10.0,
        "thrown across"
    );
    game.move_to(1, Vec3::new(19.5, 50.0, -6.0));
    assert!(feet(&game.world_map, 1).distance(CHECKPOINT_1) < 1.0);

    // The gate pushes her back and closes the corridor for a while
    game.move_to(1, on_floor(26.5));
    game.press(GATE);
    game.tick(TELEGRAPH);
    assert!(feet(&game.world_map, 1).x < 26.0, "pushed back");
    assert_eq!(game.id(IVec3::new(26, 66, 0)), named("polished_slate"));
    game.tick(50);
    assert_eq!(game.id(IVec3::new(26, 66, 0)), None, "open again");

    // She crosses the finish: her round is over; Bob runs the next one and Ann traps
    game.move_to(1, on_floor(FINISH_X + 1.0));
    game.tick(5 * 20 + 1);
    assert!(
        feet(&game.world_map, 2).distance(PEN) < 1.0,
        "Bob in the pen"
    );
    assert!(
        feet(&game.world_map, 1).y >= GALLERY_Y - 0.01,
        "Ann in the gallery"
    );
    assert_eq!(
        game.id(IVec3::new(0, 65, 0)),
        named("glass"),
        "the pen closed"
    );
    game.tick(3 * 20);
    game.move_to(2, on_floor(50.0));
    game.move_to(2, on_floor(FINISH_X + 1.0));

    // The two last rounds, nobody finishing: Bob's total is the lower, he wins with his catches
    game.tick(5 * 20 + 1 + 3 * 20 + 60 * 20 + 2);
    let standings = game.results(&hub, 5 * 20 + 3 * 20 + 60 * 20 + 2);
    assert_eq!(
        standings,
        [
            (account(2).to_string(), 1, true, 3),
            (account(1).to_string(), 2, false, 0),
        ]
    );
    let stats = bodies(&hub, "POST /v1/network/results").concat();
    assert!(
        stats.contains("\"catches\"") && stats.contains("\"clean_runs\""),
        "{stats}"
    );

    // The results for 15 s, then everyone goes back to the lobby
    game.tick(15 * 20);
    let mut transfers = PendingTransfers::with_tokens();
    let start = Instant::now();
    while transfers.pending().len() < 2 {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        assert!(start.elapsed() < WAIT_TIMEOUT, "sent everyone to the lobby");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Three hunt: the first to cross traps the next round; a round nobody crosses is the
/// trapper's; then they play again.
#[test]
fn a_hunt_of_three_hands_the_traps_to_the_first_finisher_then_is_played_again() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob"), (3, "cid")]);
    game.ready(&[1, 2, 3]);
    // Ann traps first, Bob and Cid run
    assert!(
        feet(&game.world_map, 1).y >= GALLERY_Y - 0.01,
        "Ann in the gallery"
    );
    for id in [2, 3] {
        assert!(
            feet(&game.world_map, id).distance(PEN) < 1.5,
            "{id} in the pen"
        );
    }
    game.tick(3 * 20);
    // Cid crosses first, then Bob: Cid traps the next round
    game.move_to(3, on_floor(FINISH_X + 0.5));
    game.move_to(2, on_floor(FINISH_X + 0.5));
    game.tick(5 * 20 + 1);
    assert!(
        feet(&game.world_map, 3).y >= GALLERY_Y - 0.01,
        "Cid in the gallery"
    );
    // three rounds nobody crosses, each the trapper's: Cid's, then Ann's, then Bob's
    game.tick(3 * 20 + 60 * 20 + 2);
    for _ in 0..2 {
        game.tick(5 * 20 + 1 + 3 * 20 + 60 * 20 + 2);
    }
    let standings = game.results(&hub, 1);
    assert_eq!(
        standings,
        [
            (account(3).to_string(), 1, true, 5 + 3),
            (account(2).to_string(), 2, false, 4 + 3),
            (account(1).to_string(), 3, false, 3),
        ]
    );

    // Everyone plays again: the pen closes, everyone waits in it
    game.tick(20);
    for id in 1..=3 {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    assert_eq!(game.id(IVec3::new(0, 65, 0)), named("glass"));
    for id in 1..=3 {
        assert!(feet(&game.world_map, id).distance(PEN) < 1.5, "{id} waits");
    }
}

/// A press on a button of the gallery lights the lamp it sits on, for the time the button
/// stays in, as the server's signal does: what the gameplay reads.
#[test]
fn a_button_of_the_gallery_lights_its_lamp_for_a_while() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    let chunks = &mut game.world_map.chunks;
    let mut sim = SignalSim::default();
    let loaded: Vec<IVec3> = chunks.chunk_positions().collect();
    for chunk in loaded {
        sim.load_chunk(chunks, chunk);
    }
    let step = |chunks: &mut ChunkMap, sim: &mut SignalSim, ticks: usize| {
        for _ in 0..ticks {
            sim.step(chunks, &SignalContext::default());
        }
    };
    step(chunks, &mut sim, 5);
    let lit = BlockId::from_name("lit_signal_lamp");
    assert_ne!(chunks.get_block(lamp(GATE)).map(|b| b.id), lit);
    let button = lamp(GATE) + IVec3::Y;
    let mut pressed = *chunks.get_block(button).unwrap();
    pressed.level |= state::ON;
    chunks.set_block(button, pressed);
    sim.notify(chunks, button);
    step(chunks, &mut sim, 3);
    assert_eq!(chunks.get_block(lamp(GATE)).map(|b| b.id), lit, "lit");
    // the neighbouring traps' lamps stay out
    for other in [GUST, FLAMES] {
        assert_ne!(chunks.get_block(lamp(other)).map(|b| b.id), lit);
    }
    step(chunks, &mut sim, 60);
    assert_ne!(chunks.get_block(lamp(GATE)).map(|b| b.id), lit, "out again");
}
