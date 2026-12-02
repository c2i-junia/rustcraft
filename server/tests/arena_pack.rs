//! The Arena (`data/network/arena/`), the network pack as a server of the official network runs
//! it (`--network-pack arena --ephemeral --world-type void`): its worldgen lays the closed hall and
//! its two bases in a void world, and its gameplay plays two rounds of two teams of two, with a hub
//! of the tests: one to 20 eliminations, one to the end of its 5 minutes. Its mods are built by
//! `just build-mods arena`.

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
const SEED: u32 = 11;
/// The players of the rounds: the kit deals the teams in turn, in the order of arrival, so Ann
/// and Cat are Red, Bob and Dan Blue.
const PLAYERS: [(u64, &str); 4] = [(1, "ann"), (2, "bob"), (3, "cat"), (4, "dan")];
const RED: [u64; 2] = [1, 3];
const BLUE: [u64; 2] = [2, 4];

/// The folder of the pack, its mods built.
fn arena_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/arena");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods arena",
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
    uuid::Uuid::from_u128(0xa7e0 + u128::from(player))
}

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

fn block_at(world_map: &ServerWorldMap, pos: IVec3) -> Option<BlockId> {
    world_map.chunks.get_block(pos).map(|block| block.id)
}

/// Whether `player` wears `item`, a piece of armour, in the slot of its piece.
fn wears(world_map: &ServerWorldMap, player: u64, item: &str) -> bool {
    let item = ItemId::from_name(item).unwrap();
    let slot = item.armour().unwrap().piece.slot();
    world_map.players[&player]
        .inventory
        .inner
        .get(&slot)
        .is_some_and(|stack| stack.item_id == item)
}

fn holds(world_map: &ServerWorldMap, player: u64, item: &str) -> bool {
    let item = ItemId::from_name(item).unwrap();
    world_map.players[&player]
        .inventory
        .inner
        .values()
        .any(|stack| stack.item_id == item)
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

/// A server of the arena, with its map, and the hub it reports to.
struct Arena {
    _content: tempfile::TempDir,
    hub: testing::FakeHub,
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
}

impl Arena {
    fn start() -> Self {
        let content = content();
        let hub = hub();
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("arena".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content.path()),
            &[("arena".to_string(), arena_pack())],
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
            for y in 2..=4 {
                for z in -1..=0 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        Self {
            _content: content,
            hub,
            mods,
            world_map,
            now: 0,
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.tick(self.now, &mut self.world_map);
            // the end of the server's tick: the events of the mods (`events_system`)
            self.mods.events(&mut self.world_map);
        }
    }

    /// The four players come, wait for the countdown of 20 s, and the round starts.
    fn play(&mut self) {
        self.come(&PLAYERS);
        for (id, _) in PLAYERS {
            assert_eq!(self.world_map.players[&id].game_mode, GameMode::Adventure);
            assert_eq!(
                feet(&self.world_map, id),
                Vec3::new(0.5, 65.0, 0.5),
                "in the box"
            );
        }
        // 5 s once full: 4 players are not, 20 s, then the intro of 5
        self.tick(25 * 20 + 1);
        assert!(holds(&self.world_map, 1, "iron_sword"), "the round started");
    }

    /// `players` come, and wait in the box.
    fn come(&mut self, players: &[(u64, &str)]) {
        self.mods.events(&mut self.world_map);
        for &(id, name) in players {
            let player = Player::new(
                id,
                name.into(),
                Vec3::new(0.5, 66.0, 0.5),
                Default::default(),
            );
            self.world_map.players.insert(id, player);
            self.world_map.accounts.insert(id, account(id));
            self.world_map.mod_events.push(ModEvent::Joined(id));
        }
        self.mods.events(&mut self.world_map);
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// `player` runs `/start`, and gets the answer of the mod.
    fn start_vote(&mut self, player: u64) -> String {
        self.mods
            .run_command("start", player, &mut self.world_map)
            .expect("the kit's /start")
    }

    /// `killer` kills `victim`, which stays dead: its client does not ask to respawn.
    fn slay(&mut self, victim: u64, killer: u64) {
        self.world_map
            .players
            .get_mut(&victim)
            .unwrap()
            .hurt(100, DamageSource::Player(killer));
        self.mods.events(&mut self.world_map);
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// `killer` kills `victim`, which comes back to life at once, in its team's room.
    fn kill(&mut self, victim: u64, killer: u64) {
        self.slay(victim, killer);
        // what the server does with a request to respawn (`handlers::respawn`)
        let spawn = self.world_map.mod_spawns[&victim] + Vec3::Y * PLAYER_HEIGHT / 2.0;
        self.world_map
            .players
            .get_mut(&victim)
            .unwrap()
            .respawn(spawn);
        self.world_map.mod_events.push(ModEvent::Respawned(victim));
        self.mods.events(&mut self.world_map);
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    fn results_sent(&self) -> bool {
        !self.hub.requests("POST /v1/network/results").is_empty()
    }

    /// The standings the hub got, once: (account, placement, won, score).
    fn standings(&mut self) -> Vec<(String, u64, bool, i64)> {
        let mut transfers = PendingTransfers::with_tokens();
        let hub = &self.hub;
        wait_hub(
            &mut self.mods,
            &mut self.world_map,
            &mut transfers,
            "sent the results",
            |_| !hub.requests("POST /v1/network/results").is_empty(),
        );
        let [results] = &bodies(&self.hub, "POST /v1/network/results")[..] else {
            panic!("the results once");
        };
        let results: serde_json::Value = serde_json::from_str(results).unwrap();
        let mut standings: Vec<(String, u64, bool, i64)> = results["results"]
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
        standings.sort();
        standings
    }

    /// The results for 15 s, then everyone goes back to the lobby.
    fn back_to_the_lobby(&mut self) {
        self.tick(15 * 20);
        let mut transfers = PendingTransfers::with_tokens();
        wait_hub(
            &mut self.mods,
            &mut self.world_map,
            &mut transfers,
            "sent everyone to the lobby",
            |transfers| transfers.pending().len() == 4,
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
        assert_eq!(sent, [1, 2, 3, 4]);
        let phases: Vec<String> = bodies(&self.hub, "PUT /v1/network/phase")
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
}

fn expected(
    winners: [u64; 2],
    winning: i64,
    losers: [u64; 2],
    losing: i64,
) -> Vec<(String, u64, bool, i64)> {
    let mut expected: Vec<_> = winners
        .iter()
        .map(|&id| (account(id).to_string(), 1, true, winning))
        .chain(
            losers
                .iter()
                .map(|&id| (account(id).to_string(), 2, false, losing)),
        )
        .collect();
    expected.sort();
    expected
}

#[test]
fn a_round_of_the_arena_to_twenty_eliminations() {
    let mut arena = Arena::start();

    // The map: a closed hall over the void, a base at each end, the boxes over its glass roof
    let world_map = &arena.world_map;
    let block = |name: &str| BlockId::from_name(name).unwrap();
    assert_eq!(
        block_at(world_map, IVec3::new(0, 40, 0)),
        Some(block("stone"))
    );
    assert_eq!(
        block_at(world_map, IVec3::new(-20, 40, 0)),
        Some(block("red_concrete"))
    );
    assert_eq!(
        block_at(world_map, IVec3::new(20, 40, 0)),
        Some(block("blue_concrete"))
    );
    assert_eq!(
        block_at(world_map, IVec3::new(25, 43, 0)),
        Some(block("cobblestone"))
    );
    assert_eq!(
        block_at(world_map, IVec3::new(0, 47, -10)),
        Some(block("glass"))
    );
    assert_eq!(block_at(world_map, IVec3::new(0, 41, 0)), None);
    assert_eq!(
        block_at(world_map, IVec3::new(0, 64, 0)),
        Some(block("glass"))
    );
    assert_eq!(block_at(world_map, IVec3::new(0, 30, 0)), None, "the void");

    // The rules of the game: the players fight, and nothing else
    let mut rules = WorldRules::default();
    arena.mods.sync_rules(&mut rules);
    assert_eq!(rules.get("pvp"), Some(true));
    for rule in ["hunger", "mob_spawning", "item_drops", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }

    // The round: each player in its team's base, armed, in Adventure
    arena.play();
    for id in RED.into_iter().chain(BLUE) {
        let at = feet(&arena.world_map, id);
        let red = RED.contains(&id);
        assert_eq!(at.y, 41.0, "{id} on the floor");
        assert!(
            (at.x - if red { -19.5 } else { 20.5 }).abs() <= 2.0,
            "{id} in its base: {at}"
        );
        assert_eq!(arena.world_map.players[&id].game_mode, GameMode::Adventure);
        for item in ["iron_sword", "bow", "arrow"] {
            assert!(holds(&arena.world_map, id, item), "{id} holds {item}");
        }
        for piece in [
            "iron_helmet",
            "iron_chestplate",
            "iron_leggings",
            "iron_boots",
        ] {
            assert!(wears(&arena.world_map, id, piece), "{id} wears {piece}");
        }
    }

    // The teams are the server's: no friendly fire
    let duels = &arena.world_map.duels;
    assert!(!duels.may_hurt(1, 3), "Red does not hurt Red");
    assert!(!duels.may_hurt(4, 2), "Blue does not hurt Blue");
    assert!(
        duels.may_hurt(1, 2) && duels.may_hurt(2, 3),
        "Red and Blue fight"
    );

    // Ann kills Bob: not out, Bob waits in Blue's room with nothing in hand, then goes back to
    // his base armed again 5 s after his death
    arena.kill(2, 1);
    assert_eq!(
        feet(&arena.world_map, 2),
        Vec3::new(12.5, 65.0, 0.5),
        "Blue's room"
    );
    assert!(!holds(&arena.world_map, 2, "iron_sword"));
    arena.tick(5 * 20 - 2);
    assert!(!holds(&arena.world_map, 2, "iron_sword"), "not yet");
    arena.tick(2);
    let at = feet(&arena.world_map, 2);
    assert!(at.y == 41.0 && at.x > 17.0, "back in his base: {at}");
    assert!(holds(&arena.world_map, 2, "iron_sword"));
    assert!(wears(&arena.world_map, 2, "iron_helmet"));

    // A player killed by its teammate (as an arrow of a world without teams would) scores
    // nothing; Red reaches 20 with its twentieth elimination of a Blue
    arena.kill(3, 1);
    arena.tick(5 * 20);

    // Cat kills Dan, who does not click Respawn: 5 s after his death the arena brings him back
    // itself, in his base, armed and armoured
    arena.slay(4, 3);
    arena.tick(5 * 20 - 2);
    assert!(arena.world_map.players[&4].is_dead(), "not yet");
    arena.tick(2);
    assert!(!arena.world_map.players[&4].is_dead(), "brought back");
    let at = feet(&arena.world_map, 4);
    assert!(at.y == 41.0 && at.x > 17.0, "back in his base: {at}");
    assert!(holds(&arena.world_map, 4, "iron_sword"));
    assert!(wears(&arena.world_map, 4, "iron_boots"));
    assert!(arena.mods.take_notices().is_empty(), "the pack still runs");

    for round in 2..19 {
        arena.kill(BLUE[round % 2], RED[round % 2]);
        arena.tick(5 * 20);
    }
    assert!(!arena.results_sent(), "Red has 19");
    assert_eq!(arena.world_map.players[&4].game_mode, GameMode::Adventure);
    arena.kill(4, 3);
    arena.tick(1);
    let standings = arena.standings();
    assert_eq!(standings, expected(RED, 20, BLUE, 0), "Red won");
    arena.back_to_the_lobby();
}

#[test]
fn a_round_of_the_arena_to_the_end_of_its_time() {
    let mut arena = Arena::start();
    arena.play();

    // Blue leads 2 to 1 when the time is up
    arena.kill(1, 2);
    arena.kill(3, 4);
    arena.kill(2, 3);
    arena.tick(5 * 20);
    // the kit counts at most 10 s per tick: a jump of 10 s per tick of the test
    let start = arena.now;
    let jump = |arena: &mut Arena, ticks: u64| {
        arena.now += ticks;
        let now = arena.now;
        arena.mods.tick(now, &mut arena.world_map);
    };
    // the round started a tick before `play` returned, and the deaths took 5 s
    let elapsed = 5 * 20 + 1;
    let mut left = 5 * 60 * 20 - elapsed;
    while left > 200 {
        jump(&mut arena, 200);
        left -= 200;
    }
    jump(&mut arena, left - 1);
    assert!(!arena.results_sent(), "not yet: {}", arena.now - start);
    jump(&mut arena, 1);
    let standings = arena.standings();
    assert_eq!(standings, expected(BLUE, 2, RED, 1), "Blue won on time");
    arena.back_to_the_lobby();
}

#[test]
fn two_friends_start_the_arena_one_against_one_by_vote() {
    let mut arena = Arena::start();
    arena.come(&PLAYERS[..2]);
    // two of the four the countdown takes: it does not run
    arena.tick(30 * 20);
    assert!(!holds(&arena.world_map, 1, "iron_sword"), "still waiting");

    // both say they are ready: the round starts 3 s later, Ann Red, Bob Blue
    assert_eq!(arena.start_vote(1), "");
    arena.tick(5 * 20);
    assert!(
        !holds(&arena.world_map, 1, "iron_sword"),
        "Bob is not ready"
    );
    assert_eq!(arena.start_vote(2), "");
    // 3 s and the intro of 5
    arena.tick(8 * 20 - 1);
    assert!(!holds(&arena.world_map, 1, "iron_sword"), "not yet");
    arena.tick(2);
    for (id, x) in [(1, -19.5), (2, 20.5)] {
        assert!(holds(&arena.world_map, id, "iron_sword"), "{id} armed");
        let at = feet(&arena.world_map, id);
        assert!((at.x - x).abs() <= 2.0, "{id} in its base: {at}");
    }
    assert!(arena.world_map.duels.may_hurt(1, 2), "Red and Blue fight");

    // once the round runs, /start is refused
    assert_eq!(arena.start_vote(1), "The game has already started");
}
