//! The Front (`data/network/front/`), the network pack as a server of the official network runs
//! it (`--network-pack front --ephemeral --world-type void`): its worldgen lays the ground of two,
//! its pillars, its walls and the gallery in a void world, and its gameplay plays a duel of rounds
//! with a hub of the tests. The players stand and look where a client would have put them, and
//! throw their balls as a right click does (`Mods::use_item`). Its mods are built by
//! `just build-mods front`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::blocks::UsedItem;
use shared::players::effects::EffectKind;
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn front_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/front");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods front",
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
    uuid::Uuid::from_u128(0xf400 + u128::from(player))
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
const GALLERY: Vec3 = Vec3::new(0.5, 70.0, 25.5);

/// A server of The Front reporting to `hub`, with the chunks of its map, and `players` come.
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
            NetworkInstance::Game("front".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("front".to_string(), front_pack())],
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
        for x in -2..=1 {
            for y in 3..=4 {
                for z in -2..=1 {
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
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            // the server's tick, which the recharges of the balls count in
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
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

    /// Ticks until the tick `at` of the game.
    fn until(&mut self, at: u64) {
        assert!(at >= self.now, "{at} is past: {}", self.now);
        self.tick(at - self.now);
    }

    /// `player` looks along `look` and throws the ball of its side, as its right click does.
    fn throw(&mut self, player: u64, look: Vec3) {
        let ball = [ItemId::MotherEmber, ItemId::Snowball]
            .into_iter()
            .find(|&ball| self.count(player, ball) > 0)
            .expect("a ball in hand");
        let thrower = self.world_map.players.get_mut(&player).unwrap();
        thrower.camera_transform = Transform::default().looking_to(look, Vec3::Y);
        let used = UsedItem {
            item: ball,
            target: None,
            against: None,
        };
        self.mods.use_item(player, used, &mut self.world_map);
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// The cells of the ground of the box from `(x0, z0)` to `(x1, z1)` that hold `block`.
    fn cells(&self, (x0, z0): (i32, i32), (x1, z1): (i32, i32), block: &str) -> usize {
        let block = BlockId::from_name(block);
        (x0..=x1)
            .flat_map(|x| (z0..=z1).map(move |z| (x, z)))
            .filter(|&(x, z)| self.block(x, 64, z) == block)
            .count()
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
fn a_duel_of_the_front_won_on_the_ground() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // The map: Braise west, Givre east, the pillars, the glass walls and the gallery
    assert_eq!(game.block(-5, 64, 1), named("orange_concrete"));
    assert_eq!(game.block(5, 64, 1), named("light_blue_concrete"));
    assert_eq!(game.block(-4, 66, -4), named("polished_basalt"), "a pillar");
    assert_eq!(game.block(12, 67, 0), named("glass"), "the wall");
    assert_eq!(game.block(0, 69, 25), named("glass"), "the gallery");
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [("pvp", false), ("hunger", false), ("fall_damage", false)] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }
    for id in 1..=2 {
        assert_eq!(
            feet(&game.world_map, id),
            GALLERY,
            "{id} waits in the gallery"
        );
    }

    // Both ready: Ann Braise at the west end, Bob Givre at the east, each with the ball of its
    // side, and the round runs at once
    game.ready(&[1, 2]);
    let t0 = game.now;
    let (ann, bob) = (feet(&game.world_map, 1), feet(&game.world_map, 2));
    assert_eq!((ann.x, ann.y, bob.x), (-9.5, 65.0, 9.5), "{ann} {bob}");
    for id in 1..=2 {
        assert_eq!(game.world_map.players[&id].game_mode, GameMode::Adventure);
    }
    assert_eq!(game.count(1, ItemId::MotherEmber), 1);
    assert_eq!(game.count(2, ItemId::Snowball), 1);
    // Bob stands on his colour: speed
    game.tick(1);
    let level = |game: &Game, id: u64, kind| game.world_map.players[&id].effects.level(kind);
    assert!(level(&game, 2, EffectKind::Swiftness) > 0);

    // Ann throws her ember ball level toward Givre: it flies, a block on its way, and lands
    // some 10 blocks off, just past the line, melting the frost of its splash
    game.throw(1, Vec3::X);
    assert_eq!(
        game.world_map.mod_cooldowns.get(&(1, ItemId::MotherEmber)),
        Some(&(game.now + 8)),
        "her ball recharges"
    );
    game.tick(3);
    let flying = (-12..=12)
        .flat_map(|x| (65..=67).map(move |y| (x, y)))
        .filter(|&(x, y)| game.block(x, y, 0) == named("magma"))
        .count();
    assert_eq!(flying, 1, "the ball, on its way");
    game.tick(20);
    let melted = game.cells((0, -3), (8, 3), "orange_concrete");
    assert!((12..=21).contains(&melted), "{melted}");
    assert_eq!(game.block(1, 64, 0), named("orange_concrete"));
    // Bob on the ground she took is slowed
    stand(&mut game.world_map, 2, Vec3::new(3.5, 65.0, 0.5));
    game.tick(1);
    assert!(level(&game, 2, EffectKind::Slowness) > 0);
    assert_eq!(level(&game, 2, EffectKind::Swiftness), 0);

    // Bob comes close: her next ball knocks him back along its way, and hurts nothing
    stand(&mut game.world_map, 2, Vec3::new(-6.5, 65.0, 0.5));
    game.tick(10);
    game.throw(1, Vec3::X);
    game.tick(3);
    let bob = &game.world_map.players[&2];
    assert!(
        bob.velocity.x > 5.0 && bob.velocity.y > 0.0,
        "{}",
        bob.velocity
    );
    assert_eq!(bob.health, 20);
    // a fall off the map puts back at the start
    stand(&mut game.world_map, 2, Vec3::new(20.5, 40.0, 0.5));
    game.tick(1);
    assert_eq!(feet(&game.world_map, 2), Vec3::new(9.5, 65.0, 0.5));

    // Three minutes later Braise holds more ground: round 1 is Ann's. 5 s later the ground is
    // laid whole again, and 3 s more the second round runs
    game.until(t0 + 3600 + 2);
    assert_eq!(
        game.block(1, 64, 0),
        named("orange_concrete"),
        "until the next"
    );
    game.until(t0 + 3600 + 102);
    assert_eq!(
        game.block(1, 64, 0),
        named("light_blue_concrete"),
        "laid again"
    );
    assert_eq!(feet(&game.world_map, 1), Vec3::new(-9.5, 65.0, 0.5));
    game.until(t0 + 3765);
    game.throw(1, Vec3::X);
    game.tick(25);
    assert_eq!(game.cells((0, -3), (8, 3), "orange_concrete"), melted);
    // in its last 30 s the ground she takes counts double, and shows it
    stand(&mut game.world_map, 1, Vec3::new(-9.5, 65.0, -5.5));
    game.until(t0 + 3760 + 3000 + 40);
    game.throw(1, Vec3::X);
    game.tick(25);
    assert!(game.cells((0, -9), (8, -2), "yellow_concrete") > 10);

    // The second round is hers too: two of three take the game
    game.until(t0 + 3760 + 3600 + 2);
    let standings = game.results(&hub, 1);
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 2),
            (account(2).to_string(), 2, false, 0),
        ]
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
}

/// Four play two teams on a wider map, in one round won on the share of the ground; then they
/// play again on the map of two laid again.
#[test]
fn two_teams_of_two_then_the_map_laid_again() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let players = [(1, "ann"), (2, "bob"), (3, "cid"), (4, "dan")];
    let mut game = Game::start(content.path(), &hub, &players);
    game.ready(&[1, 2, 3, 4]);
    let t0 = game.now;
    // the map of four: 30 across, its walls further out
    assert_eq!(game.block(12, 64, 0), named("light_blue_concrete"));
    assert_eq!(game.block(14, 64, 0), named("light_blue_concrete"));
    assert_eq!(game.block(15, 66, 0), named("glass"));
    // Braise and Givre in turn: Bob and Dan for Givre, at the east end
    for id in [2, 4] {
        assert!(feet(&game.world_map, id).x > 10.0);
        assert_eq!(game.count(id, ItemId::Snowball), 1);
    }
    // Bob puts out some ember, and Givre holds the front at the end
    game.throw(2, Vec3::new(-1.0, 0.27, 0.0));
    game.tick(30);
    assert!(game.cells((-11, -5), (-4, 2), "light_blue_concrete") > 12);
    game.until(t0 + 3600 + 2);
    let standings = game.results(&hub, 1);
    let score = |id: u64| {
        standings
            .iter()
            .find(|s| s.0 == account(id).to_string())
            .unwrap()
            .clone()
    };
    let (givre, braise) = (score(2), score(1));
    assert_eq!((givre.1, givre.2), (1, true));
    assert_eq!((braise.1, braise.2), (2, false));
    assert!(givre.3 > 50 && givre.3 + braise.3 == 100, "{standings:?}");
    assert_eq!(score(4).3, givre.3);

    // Everyone plays again: the map of two as the worldgen laid it
    game.tick(20);
    for id in 1..=4 {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    assert_eq!(game.block(12, 66, 0), named("glass"));
    assert_eq!(game.block(14, 64, 0), None);
    assert_eq!(game.block(-3, 64, -1), named("orange_concrete"));
    for id in 1..=4 {
        assert_eq!(feet(&game.world_map, id), GALLERY, "{id} waits");
    }
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}
