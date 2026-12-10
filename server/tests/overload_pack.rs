//! Overload (`games/overload/`), the network pack as a server of the official network runs it
//! (`--network-pack overload --ephemeral --world-type void`): its worldgen lays the arena and the
//! box in a void world, and its gameplay plays a run alone and a round of three with a hub of the
//! tests. The players stand where a client would have put them (no gravity runs here): a fall is
//! a drop of their feet, a crystal grabbed a body put on it. Its mods are built by
//! `just build-mods overload`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::messages::LangText;
use shared::players::accessories::{passive_slots, ACTIVE_SLOT, BACK_SLOT};
use shared::players::constants::{GUST_CHARGES, GUST_RECHARGE_MS, ROCKET_FUEL_MS};
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/how-to/run-the-tests.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 11;
const TICKS_PER_SECOND: u64 = 20;
/// The clock of a player at the start, and what a cyan crystal gives back (`common`).
const START_SECS: u64 = 10;
const STANDARD_BONUS_SECS: u64 = 2;

/// Where the box has the players wait, and those out watch (`common::WAITING_SPAWN`).
const BOX: Vec3 = Vec3::new(0.5, 101.0, 40.5);
/// Two places in the air off the arena, far from every crystal: a player put there grabs none
/// (and falls nowhere: no gravity runs in these tests).
const AWAY: [Vec3; 2] = [Vec3::new(21.5, 90.0, 21.5), Vec3::new(-21.5, 90.0, 21.5)];

/// The folder of the pack, its mods built.
fn overload_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("overload");
    server::mods::testing::assert_built(&dir);
    dir
}

/// A folder of packs holding the game's content, installed in the process.
fn content() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("rustcraft");
    std::fs::create_dir_all(&base).unwrap();
    let game = shared::paths::source_assets().join("content/rustcraft");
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
    uuid::Uuid::from_u128(0x0e00 + u128::from(player))
}

fn item(name: &str) -> ItemId {
    ItemId::from_name(name).unwrap_or_else(|| panic!("the content defines {name}"))
}

fn block(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap_or_else(|| panic!("the content defines {name}"))
}

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

/// Puts the feet of `player` at `feet`, as its client would have moved it.
fn stand(world_map: &mut ServerWorldMap, player: u64, feet: Vec3) {
    world_map.players.get_mut(&player).unwrap().position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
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

/// A server of Overload reporting to `hub`, with the chunks of its arena, and `players` come.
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
            NetworkInstance::Game("overload".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("overload".to_string(), overload_pack())],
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
        // the arena from x and z -24 to 23, the box north of it up to z 48, y 48 to 108
        for x in -2..=1 {
            for y in 3..=6 {
                for z in -2..=3 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        mods.events(&mut world_map);
        for &(id, name) in players {
            let player = Player::new(id, name.into(), BOX, Default::default());
            world_map.players.insert(id, player);
            world_map.accounts.insert(id, account(id));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
        // players only: no bots
        if let Some(&(first, _)) = players.first() {
            mods.run_command("seats off", first, &mut world_map);
        }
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
            // the end of the server's tick: the events of the mods (`events_system`), and the
            // budget of the tick closed
            self.mods.events(&mut self.world_map);
            self.mods.end_tick();
        }
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5 s.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick((3 + 5) * TICKS_PER_SECOND + 1);
        assert!(self.mods.take_notices().is_empty(), "the round runs");
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        self.world_map
            .chunks
            .get_block(IVec3::new(x, y, z))
            .map(|block| block.id)
    }

    /// The cells of the arena holding `name`.
    fn cells_of(&self, name: &str) -> Vec<IVec3> {
        let wanted = block(name);
        let mut found = Vec::new();
        for x in -24..24 {
            for y in 48..100 {
                for z in -24..24 {
                    if self.block(x, y, z) == Some(wanted) {
                        found.push(IVec3::new(x, y, z));
                    }
                }
            }
        }
        found
    }

    /// The crystals shining: cyan, then ember.
    fn crystals(&self) -> (Vec<IVec3>, Vec<IVec3>) {
        (
            self.cells_of("cyan_lantern"),
            self.cells_of("orange_lantern"),
        )
    }

    /// `player` grabs the crystal at `cell`, its body put over it for a tick.
    fn grab(&mut self, player: u64, cell: IVec3) {
        let at = cell.as_vec3() + Vec3::new(0.5, -1.0, 0.5);
        stand(&mut self.world_map, player, at);
        self.tick(1);
    }

    /// The item in the slot `slot` of `player`.
    fn slot(&self, player: u64, slot: u32) -> Option<ItemId> {
        let inventory = &self.world_map.players[&player].inventory;
        inventory.inner.get(&slot).map(|stack| stack.item_id)
    }

    /// The accessories `player` is lent, its slots locked: its back, its active slot and its
    /// passive ones.
    fn lent(&self, player: u64) -> (Option<ItemId>, Option<ItemId>, Vec<ItemId>) {
        let inventory = &self.world_map.players[&player].inventory;
        assert!(inventory.accessories_locked(), "lent, locked");
        let passives = passive_slots()
            .filter_map(|slot| self.slot(player, slot))
            .collect();
        (
            self.slot(player, BACK_SLOT),
            self.slot(player, ACTIVE_SLOT),
            passives,
        )
    }

    /// Whether the hub got results.
    fn reported(&mut self, hub: &testing::FakeHub) -> bool {
        let mut transfers = PendingTransfers::with_tokens();
        self.mods
            .network_answers(&mut self.world_map, &mut transfers);
        !hub.requests("POST /v1/network/results").is_empty()
    }

    /// The results the hub got, once, by account: the placement, whether it won, the score.
    fn results(&mut self, hub: &testing::FakeHub) -> HashMap<String, (u64, bool, i64)> {
        let start = Instant::now();
        while !self.reported(hub) {
            assert!(start.elapsed() < WAIT_TIMEOUT, "the round ends");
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
                    (
                        result["placement"].as_u64().unwrap(),
                        result["won"].as_bool().unwrap(),
                        result["score"].as_i64().unwrap(),
                    ),
                )
            })
            .collect()
    }
}

#[test]
fn the_arena_floats_over_the_void_under_the_rules_of_the_air() {
    let content = content();
    let hub = hub();
    let game = Game::start(content.path(), &hub, &[(1, "ann")]);

    // the hub and its gold rim, its campfire; a low island and its campfire; a chimney's wall
    assert_eq!(game.block(1, 64, 1), Some(block("black_concrete")));
    assert_eq!(game.block(5, 64, 0), Some(block("gold_block")));
    assert_eq!(game.block(0, 65, 0), Some(block("campfire")));
    assert_eq!(game.block(17, 61, 0), Some(block("orange_concrete")));
    assert_eq!(game.block(17, 62, 0), Some(block("campfire")));
    assert_eq!(game.block(9, 75, 13), Some(block("purple_concrete")));
    // the void under the hub, and the box where Ann waits
    assert_eq!(game.block(0, 50, 0), None);
    assert_eq!(game.block(0, 100, 40), Some(block("black_concrete")));
    assert_eq!(feet(&game.world_map, 1), BOX, "Ann waits in the box");
    // no crystal before the round
    assert_eq!(game.crystals(), (Vec::new(), Vec::new()));

    let mut rules = WorldRules::default();
    let mut mods = game.mods;
    mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "fall_damage", "grappling", "blinking"] {
        assert_eq!(rules.get(rule), Some(false), "{rule} off");
    }
    for rule in [
        "rocketing",
        "gusting",
        "air_jumping",
        "gliding",
        "wall_kicking",
    ] {
        assert_eq!(rules.get(rule), Some(true), "{rule} on");
    }
}

/// Alone: the run starts on the hub with the loadout of the air, a crystal grabbed gives its
/// time, points and the moves of the air back, and the run ends once the clock runs out, ranked
/// first with its points and no win; Play again takes the crystals away.
#[test]
fn alone_a_crystal_buys_time_and_the_run_ends_when_the_overload_blows() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    game.ready(&[1]);

    // On the hub, lent the loadout of the air: the wings, the bellows, the boots and the anklet
    let at = feet(&game.world_map, 1);
    assert_eq!(at.y, 65.0, "on the hub");
    assert!(at.x.hypot(at.z) < 5.0, "{at}");
    assert_eq!(game.world_map.players[&1].game_mode, GameMode::Adventure);
    let (back, active, passives) = game.lent(1);
    assert_eq!(back, Some(item("elytra")));
    assert_eq!(active, Some(item("gust_bellows")));
    for name in ["rocket_boots", "gust_anklet"] {
        assert!(passives.contains(&item(name)), "{name}: {passives:?}");
    }
    // crystals of both kinds shine
    let (cyan, ember) = game.crystals();
    assert!(!cyan.is_empty() && !ember.is_empty(), "{cyan:?} {ember:?}");

    // Every move of the air spent, Ann grabs a cyan crystal in the air
    {
        let footwork = &mut game.world_map.players.get_mut(&1).unwrap().footwork;
        footwork.rocket_spent_ms = ROCKET_FUEL_MS;
        footwork.gust_spent_ms = GUST_CHARGES * GUST_RECHARGE_MS;
        footwork.air_jumps = 1;
    }
    let crystal = cyan[0];
    game.grab(1, crystal);
    assert_eq!(game.block(crystal.x, crystal.y, crystal.z), None, "grabbed");
    let footwork = &game.world_map.players[&1].footwork;
    assert_eq!(footwork.rocket_spent_ms, 0, "the fuel back");
    assert_eq!(footwork.gust_spent_ms, 0, "the gusts back");
    assert_eq!(footwork.air_jumps, 0, "the air jump back");
    let (after, _) = game.crystals();
    assert_eq!(after.len(), cyan.len(), "another one shines elsewhere");
    assert!(!after.contains(&crystal));

    // Away from every crystal: past the clock it started with, the crystal's time holds it
    stand(&mut game.world_map, 1, AWAY[0]);
    game.tick(START_SECS * TICKS_PER_SECOND);
    assert_eq!(feet(&game.world_map, 1), AWAY[0], "still in the air");
    assert!(!game.reported(&hub));
    // then its overload blows: to the box, the run over
    game.tick(STANDARD_BONUS_SECS * TICKS_PER_SECOND);
    assert_eq!(feet(&game.world_map, 1), BOX, "Ann watches from the box");
    let results = game.results(&hub);
    let (placement, won, score) = results[&account(1).to_string()];
    assert_eq!((placement, won), (1, false), "alone, a run wins nothing");
    assert!(score > 0, "the crystal's points");

    // Play again: the crystals go with the round, and so do the title of its end and the clock
    // over the hotbar, which would stay their few seconds over the waiting room and the intro
    let ended: Vec<_> = game.mods.take_told();
    let told_ann = |told: &[(u64, LangText)]| -> Vec<LangText> {
        told.iter()
            .filter(|(to, _)| *to == 1)
            .map(|(_, text)| text.clone())
            .collect()
    };
    assert!(
        told_ann(&ended)
            .iter()
            .any(|text| text.key.starts_with("overload.out")),
        "the end of the run as a title: {ended:?}"
    );
    let chosen = game.mods.run_command("again", 1, &mut game.world_map);
    assert_eq!(chosen.as_deref(), Some(""));
    game.tick(1);
    assert_eq!(game.crystals(), (Vec::new(), Vec::new()));
    let again = told_ann(&game.mods.take_told());
    // an empty line over the hotbar, then an empty title and the empty line under it
    assert!(
        again
            .windows(3)
            .any(|taken| taken.iter().all(|text| text.key.is_empty())),
        "the bar and the title taken away: {again:?}"
    );
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}

/// Three: the gear chosen is lent to all; a fall puts out at once; the one who grabbed a crystal
/// outlasts the one who did not, and wins as the last one in the air.
#[test]
fn together_the_last_one_in_the_air_wins() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob"), (3, "cat")]);
    let chosen = game
        .mods
        .run_command("option gear dash", 1, &mut game.world_map);
    assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    game.ready(&[1, 2, 3]);

    // Each on the hub apart, lent the Dash Bracer
    let starts: Vec<Vec3> = (1..=3).map(|id| feet(&game.world_map, id)).collect();
    for (index, at) in starts.iter().enumerate() {
        assert_eq!(at.y, 65.0, "on the hub");
        for other in &starts[index + 1..] {
            assert!(at.distance(*other) > 1.0, "apart");
        }
        let (_, active, _) = game.lent(index as u64 + 1);
        assert_eq!(active, Some(item("dash_bracer")));
    }

    // Bob falls into the void: out at once
    stand(&mut game.world_map, 2, Vec3::new(30.5, 35.0, 0.5));
    game.tick(1);
    assert_eq!(feet(&game.world_map, 2), BOX, "Bob watches");

    // Ann grabs a crystal, Cat none; both wait in the air
    let (cyan, _) = game.crystals();
    game.grab(1, cyan[0]);
    stand(&mut game.world_map, 1, AWAY[0]);
    stand(&mut game.world_map, 3, AWAY[1]);
    game.tick(START_SECS * TICKS_PER_SECOND);
    assert_eq!(feet(&game.world_map, 3), BOX, "Cat's overload blew");
    assert_eq!(feet(&game.world_map, 1), AWAY[0], "Ann holds");

    let results = game.results(&hub);
    let ann = results[&account(1).to_string()];
    assert_eq!((ann.0, ann.1), (1, true), "Ann wins");
    assert!(ann.2 > 0);
    assert_eq!(
        results[&account(3).to_string()],
        (2, false, 0),
        "Cat out last"
    );
    assert_eq!(
        results[&account(2).to_string()],
        (3, false, 0),
        "Bob out first"
    );
}
