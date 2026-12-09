//! The Orb (`data/network/orb/`), the network pack as a server of the official network runs it
//! (`--network-pack orb --ephemeral --world-type void`): its worldgen lays the stadium in a void
//! world, and its gameplay plays a match of spell football with a hub of the tests. The orb of
//! ether is moved and touched here as the spells and the bodies would have (`server::mob::orb`,
//! tested there): the test plays the match around it. Its mods are built by `just build-mods
//! orb`.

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
use shared::players::spells::{GlyphSet, MAX_ETHER, SCEPTRE_ETHER};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockId, ChunkMap, ItemId, MobId, MobKind, WorldGenSettings, WorldPreset, WorldRules,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn orb_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/orb");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods orb",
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
    uuid::Uuid::from_u128(0xf600 + u128::from(player))
}

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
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

/// Where the gallery has the players wait, and the spectators watch (`common::WAITING_SPAWN`).
const GALLERY: Vec3 = Vec3::new(0.5, 77.0, -20.5);
/// The kick-off places of a duel: 12 blocks from the centre line, in each half.
const ANN_KICKOFF: Vec3 = Vec3::new(-11.5, 65.0, 0.5);
const BOB_KICKOFF: Vec3 = Vec3::new(12.5, 65.0, 0.5);
/// Where a wizard of Givre knocked out comes back: before its goal.
const BOB_COMEBACK: Vec3 = Vec3::new(28.5, 65.0, 0.5);
/// The centre of an orb wholly in the goal of Givre (east), of Braise (west), and under the
/// pitch.
const IN_GIVRE_GOAL: Vec3 = Vec3::new(33.0, 66.0, 0.5);
const IN_BRAISE_GOAL: Vec3 = Vec3::new(-32.0, 66.0, 0.5);
const UNDER_THE_PITCH: Vec3 = Vec3::new(0.5, 40.0, 0.5);
/// The seconds of a kick-off's countdown, of the cheers of a goal, and of the length of a match.
const KICKOFF_SECS: u64 = 3;
const GOAL_SECS: u64 = 4;
const TIME_SECS: u64 = 360;

/// A server of The Orb reporting to `hub`, with the chunks of its stadium, and `players` come.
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
            NetworkInstance::Game("orb".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("orb".to_string(), orb_pack())],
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
        for x in -3..=2 {
            for y in 2..=6 {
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
            let player = Player::new(id, name.into(), GALLERY, Default::default());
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

    /// Everyone says it is ready: the match starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(8 * 20 + 1);
        assert!(self.mods.take_notices().is_empty(), "the match runs");
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        self.world_map
            .chunks
            .get_block(IVec3::new(x, y, z))
            .map(|block| block.id)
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

    /// The orbs of ether in the world.
    fn orbs(&self) -> Vec<MobId> {
        let mut orbs: Vec<MobId> = self
            .world_map
            .mobs
            .iter()
            .filter(|(_, mob)| mob.kind == MobKind::EtherOrb)
            .map(|(&id, _)| id)
            .collect();
        orbs.sort_unstable();
        orbs
    }

    /// The one orb of the match, and where it is.
    fn orb(&self) -> (MobId, Vec3) {
        let [orb] = self.orbs()[..] else {
            panic!("one orb: {:?}", self.orbs());
        };
        (orb, self.world_map.mobs[&orb].position)
    }

    /// `player` touches the orb, as a spell or a body of its would have; the next tick sees it.
    fn touch(&mut self, player: u64) {
        let (orb, _) = self.orb();
        self.world_map.mobs.get_mut(&orb).unwrap().touched = Some((player, 0));
        self.tick(1);
    }

    /// The orb goes to `at`, last touched by `player`: the next tick sees it.
    fn shoot(&mut self, player: u64, at: Vec3) {
        let (orb, _) = self.orb();
        let mob = self.world_map.mobs.get_mut(&orb).unwrap();
        mob.touched = Some((player, 0));
        mob.position = at;
        self.tick(1);
    }

    /// `player` shoots into the goal at `at`, then the cheers and the next kick-off go by: the
    /// orb is on the centre spot again.
    fn goal(&mut self, player: u64, at: Vec3) {
        self.shoot(player, at);
        assert!(self.orbs().is_empty(), "the orb goes at the goal");
        self.tick((GOAL_SECS + KICKOFF_SECS) * 20 + 1);
        assert_eq!(self.orbs().len(), 1, "a new kick-off");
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
fn a_duel_of_the_orb_with_an_own_goal_an_out_and_a_knockout_won_at_five() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // The stadium: the grass pitch and its centre line, the rune circle, the walls, each goal
    // framed with gold and netted with its side's glass, the gallery
    assert_eq!(game.block(5, 64, 5), named("grass"));
    assert_eq!(game.block(0, 64, 10), named("white_concrete"), "the line");
    assert_eq!(game.block(4, 64, 0), named("rune_stone"));
    assert_eq!(game.block(0, 66, 18), named("polished_basalt"), "a wall");
    assert_eq!(game.block(31, 66, 0), None, "the mouth of Givre's goal");
    assert_eq!(game.block(31, 66, 5), named("gold_block"), "its frame");
    assert_eq!(game.block(-36, 66, 0), named("orange_stained_glass"));
    assert_eq!(game.block(36, 66, 0), named("light_blue_stained_glass"));
    assert_eq!(game.block(0, 76, -20), named("glass"), "the gallery");
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [
        ("pvp", true),
        ("hunger", false),
        ("fall_damage", false),
        ("blast_breaking", true),
        ("blinking", false),
    ] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }
    for id in 1..=2 {
        assert_eq!(feet(&game.world_map, id), GALLERY, "{id} waits");
    }

    // Both ready: Ann for Braise in the west half, Bob for Givre in the east, in survival, each
    // with a staff in hand, every glyph and a full ether; the orb drops after the countdown
    game.ready(&[1, 2]);
    assert_eq!(feet(&game.world_map, 1), ANN_KICKOFF);
    assert_eq!(feet(&game.world_map, 2), BOB_KICKOFF);
    let staff = ItemId::from_name("wizard_staff").unwrap();
    for id in 1..=2 {
        let player = &game.world_map.players[&id];
        assert_eq!(player.game_mode, GameMode::Survival);
        assert_eq!(game.count(id, staff), 1);
        assert_eq!(player.spellbook.known, GlyphSet::ALL);
        assert_eq!(player.spellbook.ether, MAX_ETHER);
        assert!(
            !player.may_build_at(IVec3::new(3, 65, 3)),
            "no block of one's own"
        );
    }
    assert!(game.orbs().is_empty(), "not before the countdown");
    game.tick(KICKOFF_SECS * 20 + 1);
    let (_, at) = game.orb();
    assert!(
        (at.x - 0.5).abs() < 1e-3 && (at.z - 0.5).abs() < 1e-3,
        "{at}"
    );
    assert!(at.y > 65.0, "over the centre spot: {at}");

    // The spells dig and build the pitch; Ann scores in Givre's goal: the pitch is laid again,
    // and a new kick-off follows
    game.world_map.chunks.remove_block(IVec3::new(5, 64, 5));
    game.world_map.chunks.remove_block(IVec3::new(5, 63, 5));
    let stone = shared::world::BlockData::new(
        named("stone").unwrap(),
        shared::world::BlockDirection::Front,
    );
    game.world_map
        .chunks
        .set_block(IVec3::new(-3, 65, 2), stone);
    game.goal(1, IN_GIVRE_GOAL);
    assert_eq!(game.block(5, 64, 5), named("grass"), "the crater filled");
    assert_eq!(game.block(5, 63, 5), named("dirt"));
    assert_eq!(game.block(-3, 65, 2), None, "the bulwark gone");
    assert_eq!(feet(&game.world_map, 1), ANN_KICKOFF);
    assert_eq!(feet(&game.world_map, 2), BOB_KICKOFF);

    // An orb under the pitch is out: it drops on the centre spot again 2 s later
    game.shoot(2, UNDER_THE_PITCH);
    assert!(game.orbs().is_empty());
    game.tick(2 * 20 + 1);
    let (_, at) = game.orb();
    assert!(at.y > 70.0, "high over the centre spot: {at}");

    // Bob pushes the orb into his own goal: Braise scores, and Bob no goal
    game.goal(2, IN_GIVRE_GOAL);

    // Ann knocks Bob out: he comes back at once before his goal, armed again
    game.world_map
        .players
        .get_mut(&2)
        .unwrap()
        .hurt(100, DamageSource::Player(1));
    game.tick(2);
    assert!(!game.world_map.players[&2].is_dead(), "brought back");
    assert_eq!(feet(&game.world_map, 2), BOB_COMEBACK);
    assert_eq!(game.count(2, staff), 1);
    assert_eq!(game.world_map.players[&2].spellbook.ether, MAX_ETHER);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");

    // Bob answers in Braise's goal, then Ann scores two more and the fifth: five take the match
    game.goal(2, IN_BRAISE_GOAL);
    for _ in 0..2 {
        game.touch(2);
        game.goal(1, IN_GIVRE_GOAL);
    }
    game.shoot(1, IN_GIVRE_GOAL);
    let standings = game.results(&hub, GOAL_SECS * 20 + 2);
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 5),
            (account(2).to_string(), 2, false, 1),
        ]
    );
    // the goals, the assists and the knock-outs of each, for the trophies and the challenges
    assert_eq!(
        stats(&hub),
        [
            serde_json::json!({"goals": 4, "assists": 0, "knockouts": 1}),
            serde_json::json!({"goals": 1, "assists": 0, "knockouts": 0}),
        ]
    );
    // the orb is gone, and the glyphs lent are taken back
    assert!(game.orbs().is_empty());

    // The results for 15 s, then everyone goes back to the lobby
    game.tick(15 * 20);
    let mut transfers = PendingTransfers::with_tokens();
    let start = Instant::now();
    while transfers.pending().len() != 2 {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "never sent everyone to the lobby"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

/// Two against one: the one holds the Ember Sceptre and its ether; an assisted goal, then the
/// clock ends the match for the side ahead.
#[test]
fn two_against_one_with_the_sceptre_an_assist_and_the_clock() {
    let content = content();
    let hub = hub();
    let players = [(1, "ann"), (2, "bob"), (3, "cid")];
    let mut game = Game::start(content.path(), &hub, &players);
    game.ready(&[1, 2, 3]);
    let west: Vec<u64> = (1..=3)
        .filter(|&id| feet(&game.world_map, id).x < 0.5)
        .collect();
    let east: Vec<u64> = (1..=3)
        .filter(|&id| feet(&game.world_map, id).x > 0.5)
        .collect();
    let (pair, alone, pair_scores_at) = match (west.len(), east.len()) {
        (2, 1) => (west, east[0], IN_GIVRE_GOAL),
        (1, 2) => (east, west[0], IN_BRAISE_GOAL),
        sides => panic!("two against one: {sides:?}"),
    };
    let staff = ItemId::from_name("wizard_staff").unwrap();
    let sceptre = ItemId::from_name("ember_sceptre").unwrap();
    assert_eq!(game.count(alone, sceptre), 1);
    assert_eq!(game.count(alone, staff), 0);
    assert_eq!(
        game.world_map.players[&alone].spellbook.ether,
        SCEPTRE_ETHER
    );
    for &id in &pair {
        assert_eq!(game.count(id, staff), 1);
        assert_eq!(game.count(id, sceptre), 0);
    }

    // The pair passes and scores: a goal and an assist
    game.tick(KICKOFF_SECS * 20 + 1);
    game.touch(pair[0]);
    game.touch(alone);
    game.touch(pair[0]);
    game.goal(pair[1], pair_scores_at);

    // The time runs out with the pair ahead
    let standings = game.results(&hub, TIME_SECS * 20);
    let won: Vec<(String, bool)> = standings
        .iter()
        .map(|(account, _, won, _)| (account.clone(), *won))
        .collect();
    for (id, side_won) in [(pair[0], true), (pair[1], true), (alone, false)] {
        assert!(
            won.contains(&(account(id).to_string(), side_won)),
            "{id}: {standings:?}"
        );
    }
    let by_account: Vec<(String, serde_json::Value)> = standings
        .iter()
        .map(|s| s.0.clone())
        .zip(stats(&hub))
        .collect();
    let of = |id: u64| {
        by_account
            .iter()
            .find(|(account_id, _)| *account_id == account(id).to_string())
            .map(|(_, stats)| stats.clone())
            .unwrap()
    };
    assert_eq!(of(pair[1])["goals"], 1);
    assert_eq!(of(pair[0])["assists"], 1, "the pass before");
    assert_eq!(of(alone)["goals"], 0);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}
