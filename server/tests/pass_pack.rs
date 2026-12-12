//! The Pass (`games/pass/`), the network pack as a server of the official network runs it
//! (`--network-pack pass --ephemeral --world-type void`): its worldgen lays the two bases, their
//! goals, the keystone, the pens and the gallery in a void world, and its gameplay plays a duel of
//! points with a hub of the tests. The players stand where a client would have put them, and put
//! blocks as the simulation tells the mods. Its mods are built by `just build-mods pass`.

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
use shared::messages::{GhostStyle, NetworkAction, PlayerFrameInput, ServerToClientMessage};
use shared::players::blocks::{CallerType, UsedItem};
use shared::players::game_mode::{landing_damage, DamageSource, GameMode, MAX_HEALTH};
use shared::players::simulation::simulate_player_actions;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, ItemId, MobKind, WorldGenSettings,
    WorldPreset, WorldRules,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn pass_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("pass");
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
    uuid::Uuid::from_u128(0xf500 + u128::from(player))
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

/// The stats of each result the hub got, in the order of the results.
fn stats(hub: &testing::FakeHub) -> Vec<serde_json::Value> {
    let [results] = &bodies(hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    results["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|result| result["stats"].clone())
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
const GALLERY: Vec3 = Vec3::new(0.5, 93.0, 16.5);
/// The starts of a duel, at the front of each base, and the places over them in the pens.
const ANN_START: Vec3 = Vec3::new(-13.5, 65.0, 0.5);
const BOB_START: Vec3 = Vec3::new(14.5, 65.0, 0.5);
const ANN_PEN: Vec3 = Vec3::new(-13.5, 90.0, 0.5);
const BOB_PEN: Vec3 = Vec3::new(14.5, 90.0, 0.5);
/// A block down into the goal of Givre (east) and of Braise (west).
const IN_GIVRE_GOAL: Vec3 = Vec3::new(19.5, 63.0, 0.5);
const IN_BRAISE_GOAL: Vec3 = Vec3::new(-18.5, 63.0, 0.5);

/// A server of The Pass reporting to `hub`, with the chunks of its map, and `players` come.
struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
    /// The ghosts that started to show since the last look, to each player.
    ghosts_started: usize,
    /// The rules of the world, as the server keeps them: the mods' changes are taken once.
    rules: WorldRules,
}

impl Game {
    fn start(content: &Path, hub: &testing::FakeHub, players: &[(u64, &str)]) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("pass".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("pass".to_string(), pass_pack())],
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
            for y in 3..=5 {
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
                Vec3::new(0.5, 94.0, 16.5),
                Default::default(),
            );
            world_map.players.insert(id, player);
            world_map.accounts.insert(id, account(id));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
        // players only: the option Bots fills a round by default
        if let Some(&(first, _)) = players.first() {
            mods.run_command("seats off", first, &mut world_map);
        }
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        Game {
            mods,
            world_map,
            now: 0,
            ghosts_started: 0,
            rules: WorldRules::default(),
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
            // the end of the server's tick: the events of the mods (`events_system`)
            self.mods.events(&mut self.world_map);
            // the recordings and the playbacks of the ghosts, as `ghosts_system` takes them
            let chunks = &mut self.world_map.chunks;
            let messages = self
                .world_map
                .ghosts
                .tick_world(&self.world_map.players, Some(chunks));
            // a replay shows the players themselves, not ghosts
            self.ghosts_started += messages
                .iter()
                .filter(|(_, message)| {
                    matches!(message, ServerToClientMessage::GhostStart(view)
                        if view.style == GhostStyle::Replay)
                })
                .count();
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

    /// `player` puts `block` at `pos`, as the simulation tells the mods: where it may build.
    fn put(&mut self, player: u64, pos: IVec3, block: BlockId) {
        assert!(self.world_map.players[&player].may_build_at(pos), "{pos}");
        self.world_map
            .chunks
            .set_block(pos, BlockData::new(block, BlockDirection::Front));
        self.world_map
            .mod_events
            .push(ModEvent::BlockPlaced { player, pos, block });
    }

    /// `player` drops into the goal at `at`: the next tick sees it.
    fn drop_into(&mut self, player: u64, at: Vec3) {
        stand(&mut self.world_map, player, at);
        self.tick(1);
    }

    /// `player` sets an option of the waiting room: `/option <id> <choice>`.
    fn option(&mut self, player: u64, option: &str) {
        let answer =
            self.mods
                .run_command(&format!("option {option}"), player, &mut self.world_map);
        assert!(answer.is_some(), "/option is the kit's");
        self.tick(1);
    }

    /// `player`, its feet at `feet`, right clicks holding `item`, looking at `target`.
    fn use_at(&mut self, player: u64, feet: Vec3, target: Vec3, item: ItemId) {
        stand(&mut self.world_map, player, feet);
        let eyes = self.world_map.players[&player].position + Vec3::Y * 0.8;
        self.world_map
            .players
            .get_mut(&player)
            .unwrap()
            .camera_transform = Transform::default().looking_to(target - eyes, Vec3::Y);
        let used = UsedItem {
            item,
            target: None,
            against: None,
        };
        self.mods.use_item(player, used, &mut self.world_map);
    }

    /// The fireballs in flight.
    fn fireballs(&self) -> usize {
        self.world_map
            .mobs
            .values()
            .filter(|mob| mob.kind == MobKind::Fireball)
            .count()
    }

    /// `ticks` ticks of the world, the fireballs flying at each real-time tick of them, after
    /// the mods' tick, as on a server.
    fn fly(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.tick(1);
            for k in 0..3 {
                server::fireball::tick_fireballs(&mut self.world_map, self.now * 3 + k);
            }
        }
    }

    /// Ticks until `player` stands at `feet`, within `seconds`.
    fn until_at(&mut self, player: u64, feet_at: Vec3, seconds: u64) {
        for _ in 0..seconds * 20 {
            if feet(&self.world_map, player) == feet_at {
                return;
            }
            self.tick(1);
        }
        panic!(
            "{player} never at {feet_at}: {}",
            feet(&self.world_map, player)
        );
    }

    /// The results the hub got, once.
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
fn a_duel_of_the_pass_where_each_goal_resets_both_and_ones_own_goal_counts_nothing() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // The map: Braise's base west, Givre's east, their goals ringed with gold, the keystone, the
    // pens and the gallery
    assert_eq!(game.block(-13, 64, 0), named("orange_concrete"));
    assert_eq!(game.block(13, 64, 0), named("light_blue_concrete"));
    assert_eq!(game.block(17, 64, 0), named("gold_block"), "the rim");
    assert_eq!(game.block(19, 64, 0), None, "the goal");
    assert_eq!(game.block(19, 61, 0), None, "down to the void");
    assert_eq!(game.block(0, 64, 0), named("gold_block"), "the keystone");
    assert_eq!(game.block(5, 64, 0), None, "the corridor");
    assert_eq!(game.block(14, 89, 0), named("glass"), "a pen");
    assert_eq!(game.block(0, 92, 16), named("glass"), "the gallery");
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [("pvp", true), ("hunger", false), ("fall_damage", true)] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }
    for id in 1..=2 {
        assert_eq!(feet(&game.world_map, id), GALLERY, "{id} waits");
    }

    // Both ready: Ann Braise at the front of the west base, Bob Givre of the east, in survival,
    // each with a sword, a bow, 3 arrows and a stack of its side's wool
    game.ready(&[1, 2]);
    assert_eq!(feet(&game.world_map, 1), ANN_START);
    assert_eq!(feet(&game.world_map, 2), BOB_START);
    for id in 1..=2 {
        let player = &game.world_map.players[&id];
        assert_eq!(player.game_mode, GameMode::Survival);
        assert_eq!(game.count(id, ItemId::IronSword), 1);
        assert_eq!(game.count(id, ItemId::Bow), 1);
        assert_eq!(game.count(id, ItemId::Arrow), 3);
        // they build in the corridor only: never on a base, nor on the keystone
        assert!(player.may_build_at(IVec3::new(-11, 64, 0)));
        assert!(player.may_build_at(IVec3::new(3, 66, -2)));
        // high: 24 blocks over the floor, under the pens and the gallery
        assert!(player.may_build_at(IVec3::new(3, 88, -2)));
        assert!(!player.may_build_at(IVec3::new(3, 89, -2)), "too high");
        assert!(!player.may_build_at(IVec3::new(12, 65, 0)), "a base");
        assert!(!player.may_build_at(IVec3::new(0, 64, 0)), "the keystone");
        assert!(!player.may_build_at(IVec3::new(0, 64, 9)), "aside");
    }
    let orange = ItemId::from_name("orange_wool").unwrap();
    let blue = ItemId::from_name("light_blue_wool").unwrap();
    assert_eq!((game.count(1, orange), game.count(2, blue)), (64, 64));

    // Ann builds out of her base; Bob drops into his own goal: it counts nothing, he waits 2 s
    // in his pen with nothing in hand, then goes back to his start
    for x in -11..=-8 {
        game.put(1, IVec3::new(x, 64, 0), named("orange_wool").unwrap());
    }
    game.tick(1);
    game.drop_into(2, IN_GIVRE_GOAL);
    assert_eq!(feet(&game.world_map, 2), BOB_PEN, "in his pen");
    assert_eq!(game.world_map.players[&2].game_mode, GameMode::Adventure);
    assert_eq!(game.count(2, ItemId::IronSword), 0);
    assert_eq!(
        game.block(-9, 64, 0),
        named("orange_wool"),
        "no goal: the point goes on"
    );
    game.tick(2 * 20);
    assert_eq!(feet(&game.world_map, 2), BOB_START, "back");
    assert_eq!(game.count(2, ItemId::IronSword), 1);
    // a fall into the void, the same
    game.drop_into(2, Vec3::new(5.5, 40.0, 0.5));
    assert_eq!(feet(&game.world_map, 2), BOB_PEN);
    game.tick(2 * 20);
    assert_eq!(feet(&game.world_map, 2), BOB_START);

    // Ann drops into Givre's goal: a goal. Both go to their pens while the last seconds of the
    // point play again at half speed, each player drawn as itself, to each of them; the bridge
    // stays for the replay
    game.tick(3 * 20);
    game.ghosts_started = 0;
    game.drop_into(1, IN_GIVRE_GOAL);
    assert_eq!(feet(&game.world_map, 1), ANN_PEN);
    assert_eq!(feet(&game.world_map, 2), BOB_PEN);
    game.tick(1);
    assert_eq!(game.ghosts_started, 4, "two players, to each of them");
    assert_eq!(game.block(-9, 64, 0), named("orange_wool"));
    // 7 s later the bridge is gone, the keystone stays, and the next point starts from the bases,
    // everyone armed again
    game.tick(7 * 20);
    assert_eq!(game.block(-9, 64, 0), None, "the corridor cleared");
    assert_eq!(game.block(0, 64, 0), named("gold_block"));
    assert_eq!(feet(&game.world_map, 1), ANN_START);
    assert_eq!(feet(&game.world_map, 2), BOB_START);
    assert_eq!((game.count(1, orange), game.count(2, blue)), (64, 64));

    // Bob answers in Braise's goal, then Ann scores four more: five take the game
    game.drop_into(2, IN_BRAISE_GOAL);
    game.tick(7 * 20 + 1);
    for _ in 0..3 {
        game.drop_into(1, IN_GIVRE_GOAL);
        game.tick(7 * 20 + 1);
        assert_eq!(feet(&game.world_map, 1), ANN_START, "a point more");
    }
    game.drop_into(1, IN_GIVRE_GOAL);
    let standings = game.results(&hub, 7 * 20 + 2);
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 5),
            (account(2).to_string(), 2, false, 1),
        ]
    );
    // the goals and the kills of each, for the trophies and the challenges
    assert_eq!(
        stats(&hub),
        [
            serde_json::json!({"goals": 5, "kills": 0}),
            serde_json::json!({"goals": 1, "kills": 0}),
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

/// A duel of kills and falls ended by the clock, then both play again: the corridor is cleared,
/// the bases kept.
#[test]
fn a_duel_ended_by_the_clock_then_played_again_on_a_clear_corridor() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let players = [(1, "ann"), (2, "bob")];
    let mut game = Game::start(content.path(), &hub, &players);
    game.ready(&[1, 2]);
    // Ann for Braise, west, Bob for Givre, east
    assert!(feet(&game.world_map, 1).x < 0.0);
    assert!(feet(&game.world_map, 2).x > 0.0);
    // Bob builds; Ann's own goal counts nothing
    game.put(2, IVec3::new(10, 64, 1), named("light_blue_wool").unwrap());
    game.drop_into(1, IN_BRAISE_GOAL);
    assert!(feet(&game.world_map, 1).y >= 90.0, "in the pen");
    game.tick(2 * 20 + 1);
    assert!((feet(&game.world_map, 1).y - 65.0).abs() < 1e-3);

    // Ann kills Bob: he comes back at once in his pen, then 2 s later to his start
    let bob = feet(&game.world_map, 2);
    game.world_map
        .players
        .get_mut(&2)
        .unwrap()
        .hurt(100, DamageSource::Player(1));
    game.tick(2);
    assert!(!game.world_map.players[&2].is_dead(), "brought back");
    assert!(feet(&game.world_map, 2).y >= 90.0, "in the pen");
    game.tick(2 * 20);
    assert_eq!(feet(&game.world_map, 2), bob);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");

    // A fall that kills Bob, off a tower onto a bridge, pens him as a death, and counts as no
    // kill
    game.world_map
        .players
        .get_mut(&2)
        .unwrap()
        .hurt(100, DamageSource::Fall);
    game.tick(2);
    assert!(!game.world_map.players[&2].is_dead(), "brought back");
    assert!(feet(&game.world_map, 2).y >= 90.0, "in the pen");
    game.tick(2 * 20);
    assert_eq!(feet(&game.world_map, 2), bob);

    // Everyone plays again, after a game ended by the clock
    game.tick(10 * 60 * 20);
    let standings = game.results(&hub, 1);
    assert!(
        standings.iter().all(|s| s.1 == 1 && !s.2),
        "a draw: {standings:?}"
    );
    game.tick(20);
    for id in 1..=2 {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    assert_eq!(game.block(10, 64, 1), None, "the corridor cleared");
    assert_eq!(game.block(0, 64, 0), named("gold_block"));
    assert_eq!(game.block(13, 64, 0), named("light_blue_concrete"));
    for id in 1..=2 {
        assert_eq!(feet(&game.world_map, id), GALLERY, "{id} waits");
    }
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}

/// The points of health `player`, as the game equipped it and under the rules it set, loses to a
/// drop of `height` blocks
/// onto the wool at `floor`, pressing the slide and roll key `press` inputs after it starts to
/// fall, `thrown` there by a blow or not.
fn dropped(
    game: &mut Game,
    player: u64,
    floor: IVec3,
    height: f32,
    press: Option<u32>,
    thrown: bool,
) -> u32 {
    let mut faller = game.world_map.players[&player].clone();
    game.mods.sync_rules(&mut game.rules);
    let rules = game.rules;
    faller.forbidden_moves = rules.forbidden_moves();
    let top = floor.as_vec3() + Vec3::new(0.5, 1.0, 0.5);
    faller.position = top + Vec3::Y * (height + PLAYER_HEIGHT / 2.0);
    faller.on_ground = false;
    faller.velocity = Vec3::ZERO;
    faller.fall_distance = 0.0;
    faller.fencing.thrown = thrown;
    for tick in 0..400 {
        let mut input = PlayerFrameInput {
            time_ms: u64::from(tick) * 16,
            delta_ms: 16,
            ..Default::default()
        };
        if press == Some(tick) {
            input.inputs.insert(NetworkAction::SlideOrRoll);
        }
        let outcome = simulate_player_actions(
            &mut faller,
            &mut game.world_map.chunks,
            &input,
            CallerType::Server,
        );
        if let Some(fallen) = outcome.fallen {
            // as the server hurts it (`world::simulation`), under the rules the game set
            return rules.fall_hurt(
                faller
                    .inventory
                    .cushioned_fall(landing_damage(fallen, faller.jump_boost)),
            );
        }
    }
    panic!("never landed");
}

#[test]
fn nothing_softens_a_fall_in_the_pass_and_one_off_a_tower_kills() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    let wool = BlockId::from_name("orange_wool").unwrap();
    for x in -10..=-4 {
        for z in -3..=3 {
            game.put(1, IVec3::new(x, 64, z), wool);
        }
    }
    let floor = IVec3::new(-7, 64, 0);
    let mut softened = Vec::new();
    for height in [10.0, 15.0] {
        for thrown in [false, true] {
            let whole = dropped(&mut game, 1, floor, height, None, thrown);
            // harder than a fall anywhere else
            assert!(
                whole > landing_damage(height, 0),
                "{height}, {thrown}: {whole} against {}",
                landing_damage(height, 0)
            );
            // the key pressed at any time of the fall
            let least = (0..150)
                .map(|press| dropped(&mut game, 1, floor, height, Some(press), thrown))
                .min()
                .unwrap();
            if least < whole {
                softened.push((height, thrown, whole, least));
            }
        }
    }
    assert!(
        softened.is_empty(),
        "(blocks, thrown, whole, softened): {softened:?}"
    );
    // a tower of a dozen blocks, half of what a fall needs anywhere else, kills; a step
    // down off a bridge only stings, and a jump hurts nothing
    assert!(dropped(&mut game, 1, floor, 12.0, None, false) >= MAX_HEALTH);
    assert!(landing_damage(12.0, 0) < MAX_HEALTH / 2);
    let step = dropped(&mut game, 1, floor, 4.0, None, false);
    assert!(step > 0 && step < MAX_HEALTH / 4, "{step}");
    assert_eq!(dropped(&mut game, 1, floor, 2.0, None, false), 0);
}

/// Breach, the variant of the waiting room: the bow traded for fireballs, given once a point,
/// which blow up the wool and never the keystone, wider there.
#[test]
fn in_breach_the_fireballs_of_a_point_blow_up_the_wool_never_the_keystone_nor_come_back_after_a_fall(
) {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let gold = named("gold_block");
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.option(1, "variant breach");
    game.ready(&[1, 2]);
    let fireball = ItemId::from_name("fireball").unwrap();
    let orange = ItemId::from_name("orange_wool").unwrap();
    let blue = named("light_blue_wool").unwrap();
    // each armed with a sword, wool and fireballs, no bow
    let stock = game.count(2, fireball);
    assert!(stock > 0, "fireballs");
    for id in 1..=2 {
        assert_eq!(game.count(id, fireball), stock, "{id}");
        assert_eq!(game.count(id, ItemId::Bow), 0, "{id}");
        assert_eq!(game.count(id, ItemId::Arrow), 0, "{id}");
        assert_eq!(game.count(id, ItemId::IronSword), 1, "{id}");
    }
    assert!(game.count(1, orange) > 0);
    // the keystone is wider than one block, and nobody's
    let keystone = [
        IVec3::new(0, 64, 0),
        IVec3::new(1, 64, 1),
        IVec3::new(-1, 64, -1),
    ];
    for cell in keystone {
        assert_eq!(game.block(cell.x, cell.y, cell.z), gold, "{cell}");
        assert!(!game.world_map.players[&1].may_build_at(cell), "{cell}");
    }
    assert!(game.world_map.players[&2].may_build_at(IVec3::new(2, 64, 2)));

    // Bob throws one at the keystone, his wool laid beside it: the wool goes, the keystone stays
    game.put(2, IVec3::new(2, 64, 2), blue);
    game.use_at(
        2,
        Vec3::new(1.5, 65.0, 4.5),
        Vec3::new(1.5, 64.5, 1.5),
        fireball,
    );
    assert_eq!(game.fireballs(), 1, "thrown");
    game.fly(20);
    assert_eq!(game.fireballs(), 0, "burst");
    assert_eq!(game.block(2, 64, 2), None, "the wool blown up");
    for x in -1..=1 {
        for z in -1..=1 {
            assert_eq!(game.block(x, 64, z), gold, "the keystone ({x}, {z})");
        }
    }
    assert_eq!(game.count(2, fireball), stock - 1);

    // he falls: back at his start with the fireballs he held, not the one thrown
    game.drop_into(2, Vec3::new(5.5, 40.0, 0.5));
    assert_eq!(feet(&game.world_map, 2), BOB_PEN);
    game.until_at(2, BOB_START, 5);
    assert_eq!(game.count(2, fireball), stock - 1, "not given back");

    // Ann's bridge: his others blow it up where they burst, not at the edge of her base
    for x in -11..=-2 {
        game.put(1, IVec3::new(x, 64, 0), named("orange_wool").unwrap());
    }
    for _ in 1..stock {
        game.use_at(
            2,
            Vec3::new(-6.5, 65.0, 3.5),
            Vec3::new(-6.5, 64.5, 0.5),
            fireball,
        );
        game.fly(20);
    }
    assert_eq!(game.count(2, fireball), 0, "all thrown");
    if stock > 1 {
        assert_eq!(game.block(-7, 64, 0), None, "a hole in the bridge");
    }
    assert_eq!(game.block(-11, 64, 0), named("orange_wool"), "far from it");
    assert_eq!(game.block(-12, 64, 0), named("orange_concrete"), "a base");
    // none left: a click throws nothing
    game.use_at(2, BOB_START, Vec3::new(-6.5, 64.5, 0.5), fireball);
    assert_eq!(game.fireballs(), 0);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");

    // a goal: the next point gives everyone the fireballs of a point again, and lays the
    // keystone again
    game.drop_into(1, IN_GIVRE_GOAL);
    game.until_at(2, BOB_START, 10);
    for id in 1..=2 {
        assert_eq!(game.count(id, fireball), stock, "{id}");
    }
    for cell in keystone {
        assert_eq!(game.block(cell.x, cell.y, cell.z), gold, "{cell}");
    }
}

/// Both sides dropping into the other's goal in the same tick: the point is played again, and
/// neither scores, rather than the one listed first.
#[test]
fn both_sides_scoring_in_the_same_tick_replay_the_point_and_score_nothing() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    game.put(
        1,
        IVec3::new(-11, 64, 0),
        BlockId::from_name("orange_wool").unwrap(),
    );
    stand(&mut game.world_map, 1, IN_GIVRE_GOAL);
    stand(&mut game.world_map, 2, IN_BRAISE_GOAL);
    game.tick(1);
    // both wait in their pens, then the point starts again from the bases, its bridges gone
    assert_eq!(feet(&game.world_map, 1), ANN_PEN);
    assert_eq!(feet(&game.world_map, 2), BOB_PEN);
    game.until_at(1, ANN_START, 10);
    assert_eq!(feet(&game.world_map, 2), BOB_START);
    assert_eq!(game.block(-11, 64, 0), None, "the corridor cleared");

    // Ann scores to the end: the game counts her goals only, Bob none
    let mut goals = 0;
    loop {
        game.drop_into(1, IN_GIVRE_GOAL);
        goals += 1;
        game.tick(7 * 20 + 1);
        if feet(&game.world_map, 1) != ANN_START {
            break;
        }
        assert!(goals < 100, "the game ends");
    }
    let standings = game.results(&hub, 1);
    let score = |id| {
        standings
            .iter()
            .find(|s| s.0 == account(id).to_string())
            .unwrap()
            .3
    };
    assert_eq!(score(1), goals, "none from the point replayed");
    assert_eq!(score(2), 0);
}
