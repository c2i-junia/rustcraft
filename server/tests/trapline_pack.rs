//! Trapline (`data/network/trapline/`), the network pack as a server of the official network
//! runs it (`--network-pack trapline --ephemeral --world-type void`): its worldgen lays the
//! corridor, its plates, the pen and the catwalk in a void world, and its gameplay plays duels
//! and a hunt with a hub of the tests. The runners stand where their moves would have taken
//! them, as a client's moves put them; the trapper looks at a plate and right-clicks a trap of
//! its deck, as a client's click hands it to the mod. Its mods are built by
//! `just build-mods trapline`.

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
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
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

/// The map of `common`, as the test reads it: the floor's top, the pen, the first checkpoint,
/// the finish, the catwalk's floor, and some plates (their x, z and middle).
const FLOOR_TOP: f32 = 65.0;
const PEN: Vec3 = Vec3::new(-2.5, 65.0, 0.5);
const CHECKPOINT_1: f32 = 40.0;
const FINISH_X: f32 = 136.0;
const CATWALK_Y: f32 = 71.0;
/// The first four plates, on the main corridor of the Forge, and the third crystal of the Frost.
const PLATES: [[i32; 2]; 4] = [[6, 9], [14, 17], [22, 25], [30, 33]];
const SHARD: IVec3 = IVec3::new(57, 65, -6);
const TELEGRAPH: u64 = 16;
/// The ticks an ember takes to come back in the first leg, with one runner.
const REGEN: u64 = 30;
/// The heat's run limit, in ticks, and the countdown before the go and the pause after a heat.
const LIMIT: u64 = 60 * 20;
const COUNTDOWN: u64 = 3 * 20;
const PAUSE: u64 = 5 * 20;

/// The middle of the top of the plate `p`.
fn plate(p: usize) -> Vec3 {
    let [x0, x1] = PLATES[p];
    Vec3::new((x0 + x1 + 1) as f32 / 2.0, FLOOR_TOP, 0.5)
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
        for x in -1..=9 {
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

    fn feet(&self, player: u64) -> Vec3 {
        feet(&self.world_map, player)
    }

    /// `player` is where its moves took it: the next tick sees it there.
    fn move_to(&mut self, player: u64, feet: Vec3) {
        let found = self.world_map.players.get_mut(&player).unwrap();
        found.position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
        self.tick(1);
    }

    /// `player` looks along `look` and right-clicks with `item`, as a client's click hands it
    /// to the mod between two ticks.
    fn use_item(&mut self, player: u64, item: &str, look: Vec3) {
        let user = self.world_map.players.get_mut(&player).unwrap();
        user.camera_transform = Transform::default().looking_to(look, Vec3::Y);
        let used = UsedItem {
            item: ItemId::from_name(item).unwrap(),
            target: None,
            against: None,
        };
        self.mods.use_item(player, used, &mut self.world_map);
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// The trapper `player` stands on the catwalk a few blocks back from `at` and fires the
    /// trap of `item` at it.
    fn fire(&mut self, player: u64, item: &str, at: Vec3) {
        let feet = Vec3::new(at.x - 4.0, CATWALK_Y, 8.5);
        let found = self.world_map.players.get_mut(&player).unwrap();
        found.position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
        let eye = found.position + Vec3::Y * 0.8;
        self.use_item(player, item, (at - eye).normalize());
    }

    /// How many of `item` `player` has.
    fn count(&self, player: u64, item: &str) -> u32 {
        let item = ItemId::from_name(item).unwrap();
        self.world_map.players[&player]
            .inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == item)
            .map(|stack| stack.nb)
            .sum()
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

    /// A heat nobody crosses: the countdown, then the run until the limit, then the pause.
    fn idle_heat(&mut self) {
        self.tick(COUNTDOWN + LIMIT + 2 + PAUSE);
    }
}

#[test]
fn a_duel_of_trapline_one_runs_the_other_traps_with_the_deck_then_they_swap() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // The map: the sections' floors, the plates, the pen's gate, the crystals, the catwalk
    assert_eq!(game.id(IVec3::new(2, 64, 0)), named("polished_basalt"));
    assert_eq!(game.id(IVec3::new(7, 64, 0)), named("chiseled_stone"));
    assert_eq!(
        game.id(IVec3::new(41, 64, 0)),
        named("lime_wool"),
        "a checkpoint"
    );
    assert_eq!(game.id(IVec3::new(76, 64, 0)), named("polished_slate"));
    assert_eq!(game.id(IVec3::new(84, 64, 0)), named("moss"));
    assert_eq!(
        game.id(IVec3::new(50, 64, 0)),
        None,
        "the void between the lanes"
    );
    assert_eq!(
        game.id(IVec3::new(0, 65, 0)),
        named("glass"),
        "the pen's gate"
    );
    assert_eq!(game.id(SHARD), named("crystal_cluster"));
    assert_eq!(game.id(IVec3::new(0, 70, 8)), named("spruce_planks"));
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [("pvp", false), ("hunger", false), ("fall_damage", false)] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }
    // The body's moves dodge the traps; nothing flies over the corridor
    for (rule, value) in [
        ("sliding", true),
        ("mantling", true),
        ("wall_kicking", true),
        ("gliding", false),
        ("grappling", false),
    ] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }

    // Both ready: Ann runs from the pen with her feather and charm, Bob traps from the catwalk
    // with the five traps of the deck; the pen opens at the go
    game.ready(&[1, 2]);
    assert!(game.feet(1).distance(PEN) < 1.0, "Ann in the pen");
    assert!(game.feet(2).y >= CATWALK_Y - 0.01, "Bob on the catwalk");
    for item in ["feather", "ember_charm"] {
        assert_eq!(game.count(1, item), 1, "{item}");
    }
    for item in [
        "spruce_trapdoor",
        "flint_and_steel",
        "ejector",
        "chiseled_slate",
        "snowball",
    ] {
        assert_eq!(game.count(2, item), 1, "{item}");
    }
    game.tick(COUNTDOWN);
    assert_eq!(game.id(IVec3::new(0, 65, 0)), None, "the pen open");

    // Ann on the first plate; Bob fires the pit at it: it flashes black and orange, then opens;
    // she falls through it and starts again in the pen, a catch for Bob. It recharges.
    game.move_to(1, plate(0));
    game.fire(2, "spruce_trapdoor", plate(0));
    game.tick(1);
    assert_eq!(game.id(IVec3::new(6, 64, 0)), named("black_concrete"));
    assert_eq!(game.id(IVec3::new(7, 64, 0)), named("orange_concrete"));
    game.tick(TELEGRAPH - 1);
    assert_eq!(game.id(IVec3::new(7, 64, 0)), None, "the pit open");
    game.move_to(1, Vec3::new(8.0, 50.0, 0.5));
    assert!(game.feet(1).distance(PEN) < 1.0, "back in the pen");
    let trapdoor = ItemId::from_name("spruce_trapdoor").unwrap();
    assert!(
        game.world_map.mod_cooldowns[&(2, trapdoor)] > game.now,
        "it recharges"
    );

    // Its four embers spent, the flames are refused
    game.fire(2, "flint_and_steel", plate(1));
    game.tick(1);
    assert_eq!(
        game.id(IVec3::new(14, 64, 0)),
        named("chiseled_stone"),
        "too dear"
    );

    // The embers back, the frost slows her on the second plate, then the flames on the third
    // burn her where she stands: a combo
    game.tick(5 * REGEN);
    game.move_to(1, plate(1));
    game.fire(2, "snowball", plate(1));
    game.tick(TELEGRAPH);
    assert_eq!(game.id(IVec3::new(15, 64, 0)), named("ice"));
    game.tick(1);
    let slowness = game.world_map.players[&1]
        .effects
        .level(EffectKind::Slowness);
    assert_eq!(slowness, 3, "slowed by the frost");
    game.move_to(1, plate(2));
    game.fire(2, "flint_and_steel", plate(2));
    game.tick(TELEGRAPH - 1);
    assert!(game.feet(1).x > 20.0, "not yet");
    game.tick(1);
    assert_eq!(game.id(IVec3::new(23, 64, 0)), named("magma"));
    assert_eq!(game.id(IVec3::new(23, 65, 0)), named("fire"));
    assert!(game.feet(1).distance(PEN) < 1.0, "burnt");
    game.tick(60);
    assert_eq!(
        game.id(IVec3::new(15, 64, 0)),
        named("chiseled_stone"),
        "the frost thawed"
    );
    assert_eq!(game.id(IVec3::new(23, 65, 0)), None, "the flames out");

    // The flames burn on the floor, not in the air: she jumps over them
    game.tick(3 * REGEN);
    game.move_to(1, Vec3::new(plate(2).x, FLOOR_TOP + 1.0, 0.5));
    game.fire(2, "flint_and_steel", plate(2));
    game.tick(TELEGRAPH + 2);
    assert!(game.feet(1).x > 20.0, "in the air, not burnt");
    game.move_to(1, plate(2) + Vec3::X * 3.0);

    // The gust throws her off the corridor: her fall is Bob's catch
    game.tick(4 * REGEN);
    game.move_to(1, plate(0));
    game.fire(2, "ejector", plate(0));
    game.tick(TELEGRAPH);
    assert!(
        game.world_map.players[&1].velocity.z < -10.0,
        "thrown out of the corridor"
    );
    game.move_to(1, Vec3::new(8.0, 50.0, -6.0));
    assert!(game.feet(1).distance(PEN) < 1.0, "caught");

    // The gate pushes her back and closes the corridor for a while
    game.tick(3 * REGEN);
    game.move_to(1, Vec3::new(14.5, FLOOR_TOP, 0.5));
    game.fire(2, "chiseled_slate", plate(1));
    game.tick(TELEGRAPH);
    assert!(game.feet(1).x < 14.0, "pushed back");
    assert_eq!(game.id(IVec3::new(15, 66, 0)), named("chiseled_slate"));
    game.tick(50);
    assert_eq!(game.id(IVec3::new(15, 66, 0)), None, "open again");

    // Her ward up, the pit that strikes her carries her past its plate; the charm is spent,
    // and back at the next checkpoint
    game.tick(4 * REGEN);
    game.move_to(1, plate(3));
    game.use_item(1, "ember_charm", Vec3::X);
    assert_eq!(game.count(1, "ember_charm"), 0, "spent");
    game.fire(2, "spruce_trapdoor", plate(3));
    game.tick(TELEGRAPH);
    assert!(
        (game.feet(1).x - 34.8).abs() < 0.1 && game.feet(1).y >= FLOOR_TOP - 0.01,
        "carried past: {}",
        game.feet(1)
    );
    game.move_to(1, on_floor(CHECKPOINT_1 + 1.0));
    assert_eq!(game.count(1, "ember_charm"), 1, "the ward back");

    // A crystal off the way, across a gap: taken
    game.move_to(1, Vec3::new(57.5, FLOOR_TOP, -5.5));
    assert_eq!(game.id(SHARD), None, "taken");

    // The feather dashes her along her look, then recharges
    game.move_to(1, Vec3::new(60.0, FLOOR_TOP, -3.0));
    game.use_item(1, "feather", Vec3::X);
    let velocity = game.world_map.players[&1].velocity;
    assert!(velocity.x > 8.0 && velocity.y > 5.0, "{velocity}");
    let feather = ItemId::from_name("feather").unwrap();
    assert!(game.world_map.mod_cooldowns[&(1, feather)] > game.now);

    // She crosses the finish: her heat is over; Bob runs the next one and Ann traps, the
    // crystal back on its ledge
    game.move_to(1, on_floor(FINISH_X + 1.0));
    game.tick(PAUSE + 1);
    assert!(game.feet(2).distance(PEN) < 1.0, "Bob in the pen");
    assert!(game.feet(1).y >= CATWALK_Y - 0.01, "Ann on the catwalk");
    assert_eq!(game.count(1, "snowball"), 1, "Ann's deck");
    assert_eq!(game.count(2, "feather"), 1, "Bob's feather");
    assert_eq!(
        game.id(IVec3::new(0, 65, 0)),
        named("glass"),
        "the pen closed"
    );
    assert_eq!(game.id(SHARD), named("crystal_cluster"));
    game.tick(COUNTDOWN);
    game.move_to(2, on_floor(50.0));
    game.move_to(2, on_floor(FINISH_X + 1.0));

    // The two last heats, nobody finishing: Bob's total is the lower by far, he wins with his
    // catches (the pit, the combo of flames, the gust)
    game.tick(PAUSE + 1);
    game.idle_heat();
    let standings = game.results(&hub, COUNTDOWN + LIMIT + 2);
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

/// Two whose four runs total the same go to a sudden death: one more run each, and the faster
/// wins, whatever the totals.
#[test]
fn a_duel_of_trapline_neck_and_neck_ends_in_a_sudden_death() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    // four heats nobody crosses: the same totals
    for _ in 0..4 {
        game.idle_heat();
    }
    // the sudden death: Ann runs first, Bob traps
    assert!(game.feet(1).distance(PEN) < 1.0, "Ann in the pen");
    assert!(game.feet(2).y >= CATWALK_Y - 0.01, "Bob on the catwalk");
    game.tick(COUNTDOWN);
    game.move_to(1, on_floor(70.0));
    game.move_to(1, on_floor(FINISH_X + 1.0));
    game.tick(PAUSE + 1);
    assert!(game.feet(2).distance(PEN) < 1.0, "then Bob runs");
    let standings = game.results(&hub, COUNTDOWN + LIMIT + 2);
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 0),
            (account(2).to_string(), 2, false, 0),
        ]
    );
}

/// Four hunt: each traps one heat while the others race; a pit catches two at once; the
/// finishers score by their place, the trapper by its catches, a heat nobody crosses is the
/// trapper's; then they play again.
#[test]
fn a_hunt_of_four_hands_the_traps_to_each_in_turn_then_is_played_again() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let players = [(1, "ann"), (2, "bob"), (3, "cid"), (4, "dee")];
    let mut game = Game::start(content.path(), &hub, &players);
    game.ready(&[1, 2, 3, 4]);
    // Ann traps first, the others race
    assert!(game.feet(1).y >= CATWALK_Y - 0.01, "Ann on the catwalk");
    for id in [2, 3, 4] {
        assert!(game.feet(id).distance(PEN) < 1.5, "{id} in the pen");
    }
    game.tick(COUNTDOWN);
    // a pit under Bob and Dee: both caught
    game.move_to(2, plate(0));
    game.move_to(4, plate(0) - Vec3::Z * 0.8);
    game.fire(1, "spruce_trapdoor", plate(0));
    game.tick(TELEGRAPH);
    for id in [2, 4] {
        game.move_to(id, Vec3::new(8.0, 50.0, 0.0));
        assert!(game.feet(id).distance(PEN) < 1.5, "{id} caught");
    }
    // Cid crosses first, clean, then Bob; Dee runs out of time
    game.move_to(3, on_floor(FINISH_X + 0.5));
    game.move_to(2, on_floor(FINISH_X + 0.5));
    game.tick(LIMIT + 2 + PAUSE);
    assert!(
        game.feet(2).y >= CATWALK_Y - 0.01,
        "Bob traps the second heat"
    );
    // three heats nobody crosses, each the trapper's: Bob's, Cid's, then Dee's
    game.idle_heat();
    game.idle_heat();
    let standings = game.results(&hub, COUNTDOWN + LIMIT + 2);
    assert_eq!(
        standings,
        [
            (account(3).to_string(), 1, true, 5 + 1 + 3),
            (account(2).to_string(), 2, false, 4 + 3),
            (account(4).to_string(), 3, false, 3),
            (account(1).to_string(), 4, false, 2),
        ]
    );

    // Everyone plays again: the pen closes, everyone waits in it
    game.tick(20);
    for id in 1..=4 {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    assert_eq!(game.id(IVec3::new(0, 65, 0)), named("glass"));
    for id in 1..=4 {
        assert!(game.feet(id).distance(PEN) < 1.5, "{id} waits");
    }
}
