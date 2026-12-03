//! Firebrand (`data/network/firebrand/`), the network pack as a server of the official network
//! runs it (`--network-pack firebrand --ephemeral --world-type void`): its worldgen lays the field
//! and the gallery in a void world, and its gameplay plays a duel of rounds with a hub of the
//! tests. The players stand where a client would have put them, and an arrow that hits is a hurt
//! of the arrow's damage, as the server's arrows do. Its mods are built by
//! `just build-mods firebrand`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::messages::ServerToClientMessage;
use shared::players::game_mode::{DamageSource, GameMode};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn firebrand_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/firebrand");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods firebrand",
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
    uuid::Uuid::from_u128(0xfb00 + u128::from(player))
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

/// Puts the feet of `player` at `feet`, as its client would have moved it.
fn stand(world_map: &mut ServerWorldMap, player: u64, feet: Vec3) {
    world_map.players.get_mut(&player).unwrap().position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
}

/// Where the gallery's floor has the players wait, and those out watch (`common::WAITING_SPAWN`).
const GALLERY: Vec3 = Vec3::new(0.5, 69.0, 19.5);

/// A server of Firebrand reporting to `hub`, with the chunks of its map, and `players` come.
struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
    /// The ghosts that started to show, to each player: (viewer, the ghost's name).
    ghosts_started: Vec<(u64, String)>,
}

impl Game {
    fn start(content: &Path, hub: &testing::FakeHub, players: &[(u64, &str)]) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("firebrand".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("firebrand".to_string(), firebrand_pack())],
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
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        Game {
            mods,
            world_map,
            now: 0,
            ghosts_started: Vec::new(),
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.tick(self.now, &mut self.world_map);
            self.mods.end_tick();
            // the recordings and the playbacks of the ghosts, as `ghosts_system` takes them
            for (viewer, message) in self.world_map.ghosts.tick(&self.world_map.players) {
                if let ServerToClientMessage::GhostStart(view) = message {
                    self.ghosts_started.push((viewer, view.name));
                }
            }
        }
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(8 * 20 + 1);
        assert!(self.mods.take_notices().is_empty(), "the round runs");
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        block_at(&self.world_map, IVec3::new(x, y, z))
    }

    /// How many of `item` `player` has.
    fn count(&self, player: u64, item: ItemId) -> u32 {
        self.world_map.players[&player]
            .inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == item)
            .map(|stack| stack.nb)
            .sum()
    }

    /// An arrow of `shooter` hits `target`, as the server's arrows hurt, and the server tells the
    /// mods of what died at the end of the tick.
    fn shoot(&mut self, target: u64, shooter: u64) {
        self.world_map
            .players
            .get_mut(&target)
            .unwrap()
            .hurt(2, DamageSource::Arrow(shooter));
        self.mods.events(&mut self.world_map);
        // the mod brought it back at once, to the gallery: the server tells the mods so
        self.mods.events(&mut self.world_map);
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
        // the round sees who is left at its next tick
        self.tick(1);
    }

    /// The results the hub got, once.
    fn results(&mut self, hub: &testing::FakeHub, within: u64) -> Vec<(String, u64, bool, i64)> {
        // the game ends within `within` ticks; the report goes out on its own thread
        self.tick(within);
        let mut transfers = PendingTransfers::with_tokens();
        let start = Instant::now();
        while hub.requests("POST /v1/network/results").is_empty() {
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            assert!(start.elapsed() < WAIT_TIMEOUT, "the game ends");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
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
fn a_duel_of_firebrand_from_the_waiting_to_the_lobby() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // The map: Braise west, Givre east, the line of void between them, the pad at its centre
    let named = |name| BlockId::from_name(name);
    assert_eq!(game.block(-5, 64, 0), named("orange_concrete"));
    assert_eq!(game.block(5, 64, 0), named("light_blue_concrete"));
    assert_eq!(
        game.block(0, 64, 0),
        named("gray_concrete"),
        "the pad, empty"
    );
    for x in [-1, 1] {
        assert_eq!(game.block(x, 64, 5), None, "the line");
    }
    assert_eq!(game.block(0, 68, 19), named("glass"), "the gallery");
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [
        ("pvp", true),
        ("natural_regen", false),
        ("hunger", false),
        ("fall_damage", false),
    ] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }
    for id in 1..=2 {
        assert_eq!(
            feet(&game.world_map, id),
            GALLERY,
            "{id} waits in the gallery"
        );
    }

    // Both ready: each on its side, a bow and no arrow, one point of health
    game.ready(&[1, 2]);
    let (ann, bob) = (feet(&game.world_map, 1), feet(&game.world_map, 2));
    assert!(ann.x < -2.0 && bob.x > 3.0, "{ann} {bob}");
    assert_eq!(ann.y, 65.0);
    for id in 1..=2 {
        let player = &game.world_map.players[&id];
        assert_eq!(player.game_mode, GameMode::Adventure);
        assert_eq!(player.health, 1);
        assert_eq!(game.count(id, ItemId::Bow), 1);
        assert_eq!(game.count(id, ItemId::Arrow), 0);
    }

    // 3 s later two arrows wait on the pad
    game.tick(3 * 20);
    assert_eq!(game.block(0, 64, 0), named("gold_block"), "the pad, loaded");
    // Ann runs at the line: held back on her side, near enough the pad to take an arrow
    stand(&mut game.world_map, 1, Vec3::new(0.9, 65.0, 0.5));
    game.tick(1);
    let ann = feet(&game.world_map, 1);
    assert!(
        (ann.x - (0.5 - 1.9)).abs() < 1e-3,
        "kept off the line: {ann}"
    );
    assert_eq!(game.count(1, ItemId::Arrow), 1);
    // she takes no second one while she holds one: Bob takes it from his side
    game.tick(1);
    assert_eq!(game.count(1, ItemId::Arrow), 1);
    stand(&mut game.world_map, 2, Vec3::new(2.4, 65.0, 0.5));
    game.tick(1);
    assert_eq!(game.count(2, ItemId::Arrow), 1);
    assert_eq!(
        game.block(0, 64, 0),
        named("gray_concrete"),
        "the pad, empty"
    );

    // Ann's arrow hits Bob: out, to the gallery; Braise takes the round
    game.shoot(2, 1);
    assert_eq!(feet(&game.world_map, 2), GALLERY, "Bob watches");
    assert_eq!(feet(&game.world_map, 1), GALLERY, "the round is over");
    assert_eq!(game.count(1, ItemId::Arrow), 0, "emptied");
    assert_eq!(
        game.block(-5, 64, 0),
        None,
        "the field went, its arrows with it"
    );

    // The next round 5 s later, then two more won by Ann: three take the game
    for round in 2..=3 {
        game.tick(5 * 20);
        assert!(feet(&game.world_map, 1).x < -2.0, "round {round}");
        assert_eq!(game.world_map.players[&2].health, 1);
        game.tick(3 * 20);
        game.shoot(2, 1);
    }
    let standings = game.results(&hub, 1);
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 3),
            (account(2).to_string(), 2, false, 0),
        ]
    );
    // the last shot plays again to both at half speed, as a ghost of each (`replay_secs`)
    let mut started = std::mem::take(&mut game.ghosts_started);
    assert_eq!(started.len(), 4, "{started:?}");
    started.sort();
    assert_eq!(
        started
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>(),
        ["ann", "bob", "ann", "bob"]
    );

    // The results for 15 s, then everyone goes back to the lobby
    game.tick(15 * 20);
    let mut transfers = PendingTransfers::with_tokens();
    wait_hub(
        &mut game.mods,
        &mut game.world_map,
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

/// The border closes in a ring at a time, red first; an arrow lost to the void comes back to the
/// pad; a fall off the field loses the round.
#[test]
fn the_border_closes_in_and_lost_arrows_come_back() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    game.tick(3 * 20);
    // Ann takes an arrow, and loses it to the void
    stand(&mut game.world_map, 1, Vec3::new(-1.4, 65.0, 0.5));
    game.tick(1);
    assert_eq!(game.count(1, ItemId::Arrow), 1);
    let player = game.world_map.players.get_mut(&1).unwrap();
    player
        .inventory
        .inner
        .retain(|_, stack| stack.item_id != ItemId::Arrow);
    stand(&mut game.world_map, 1, Vec3::new(-6.5, 65.0, 0.5));
    // 4 s later it is back on the pad, with the other
    game.tick(4 * 20 + 2);
    stand(&mut game.world_map, 1, Vec3::new(-1.4, 65.0, 0.5));
    stand(&mut game.world_map, 2, Vec3::new(2.4, 65.0, 0.5));
    game.tick(1);
    assert_eq!(game.count(1, ItemId::Arrow), 1);
    assert_eq!(game.count(2, ItemId::Arrow), 1, "two arrows in play again");
    // 15 s into the round the outer ring goes, red for 3 s before: the round runs from the
    // tick 60 of the game, which is at 145 now
    let edge = BlockId::from_name("orange_concrete");
    assert_eq!(game.block(-10, 64, 0), edge);
    game.tick(60 + 12 * 20 + 2 - 145);
    assert_eq!(
        game.block(-10, 64, 0),
        BlockId::from_name("red_concrete"),
        "warned"
    );
    assert_eq!(game.block(-9, 64, 0), edge);
    game.tick(3 * 20);
    assert_eq!(game.block(-10, 64, 0), None, "gone");
    assert_eq!(game.block(-9, 64, 0), edge);
    // Bob falls off: Ann takes the round
    stand(&mut game.world_map, 2, Vec3::new(9.5, 50.0, 0.5));
    game.tick(1);
    assert_eq!(feet(&game.world_map, 2), GALLERY, "Bob watches");
    assert_eq!(feet(&game.world_map, 1), GALLERY, "the round is over");
}

/// Both archers play again: the field of two is laid whole again for the next game, which starts
/// once its intro is over, the score back to nothing.
#[test]
fn two_archers_play_again_on_the_field_laid_again() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    for round in 1..=3 {
        game.tick(3 * 20);
        game.shoot(2, 1);
        if round < 3 {
            game.tick(5 * 20);
        }
    }
    assert_eq!(game.results(&hub, 1)[0].3, 3, "Ann won three rounds");
    assert_eq!(game.block(-5, 64, 0), None, "the field went");
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    // the field as the worldgen laid it: Braise west, Givre east, the pad empty
    assert_eq!(game.block(-5, 64, 0), named("orange_concrete"));
    assert_eq!(game.block(5, 64, 0), named("light_blue_concrete"));
    assert_eq!(game.block(0, 64, 0), named("gray_concrete"));
    for id in [1, 2] {
        assert_eq!(feet(&game.world_map, id), GALLERY, "{id} waits");
    }
    // ready again, they play on: the countdown of 3 s, the intro, the round
    game.tick(8 * 20 + 1);
    let (ann, bob) = (feet(&game.world_map, 1), feet(&game.world_map, 2));
    assert!(ann.x < -2.0 && bob.x > 3.0, "{ann} {bob}");
    assert_eq!(game.world_map.players[&1].health, 1);
    assert_eq!(game.count(1, ItemId::Bow), 1);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}
