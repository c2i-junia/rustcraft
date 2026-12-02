//! Rail Rush (`data/network/rail/`), the network pack as a server of the official network runs it
//! (`--network-pack rail --ephemeral --world-type void`): its worldgen lays the beds, the
//! inverters, the signals and the stands of the circuits in a void world, its gameplay lays their
//! rails and plays a duel and a grand prix with a hub of the tests. The riders stand where their
//! minecart would have carried them, as a client's moves put them; a minecart itself is rolled by
//! the engine's rails (`shared::world::rails::roll`) on the rails the game laid, the signal
//! powering its boosters. Its mods are built by `just build-mods rail`.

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
use shared::messages::ServerToClientMessage;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::rails::{self, Drive, RailShape, RIDER_PUSH, RIDER_PUSH_SPEED};
use shared::world::signal::{SignalContext, SignalSim};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, MobKind, WorldGenSettings, WorldPreset,
    WorldRules,
};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn rail_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/rail");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods rail",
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

/// The hub of the test: every phase taken, the results credited, no ghost kept, a lobby for
/// everyone.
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
    uuid::Uuid::from_u128(0xf700 + u128::from(player))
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

/// The first circuit's lane 0, as `common` lays it: the start, the stations before its two
/// forks, its junctions, its merges and the finish, on x (z 0, y 64); and the gap of the first
/// shortcut.
const START: i32 = 0;
const STATIONS: [i32; 2] = [3, 38];
const JUNCTIONS: [i32; 2] = [9, 44];
const MERGES: [i32; 2] = [18, 53];
const FINISH: i32 = 68;
const GAP: [i32; 3] = [13, 14, 15];
/// The stand of the first circuit, where the players wait and watch.
const STAND_Y: f32 = 73.0;
/// The lanes, on z, and the circuits.
const LANE_GAP: i32 = 18;
const CIRCUIT_GAP: i32 = 200;

/// Feet on the rail of the cell at `x` of the first circuit's `lane`.
fn on_rail(x: i32, lane: i32) -> Vec3 {
    Vec3::new(x as f32 + 0.5, 64.0, (lane * LANE_GAP) as f32 + 0.5)
}

/// A server of Rail Rush reporting to `hub`, with the chunks of `lanes` of each circuit, and
/// `players` come.
struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
    /// The ghosts that started to show since the last look, to each player.
    ghosts_started: usize,
}

impl Game {
    fn start(content: &Path, hub: &testing::FakeHub, players: &[(u64, &str)], lanes: i32) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("rail".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("rail".to_string(), rail_pack())],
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
        for circuit in 0..3 {
            let z0 = circuit * CIRCUIT_GAP;
            let z1 = z0 + (lanes - 1) * LANE_GAP;
            for x in -1..=11 {
                for y in 3..=4 {
                    for z in (z0 - 8).div_euclid(16)..=(z1 + 8).div_euclid(16) {
                        let at = IVec3::new(x, y, z);
                        world_map
                            .chunks
                            .insert_chunk(at, generator.generate_chunk(at));
                    }
                }
            }
        }
        mods.events(&mut world_map);
        for &(id, name) in players {
            let player = Player::new(
                id,
                name.into(),
                Vec3::new(-6.5, 73.9, 0.5),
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
            ghosts_started: 0,
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
            self.mods.events(&mut self.world_map);
            self.mods.end_tick();
            let messages = self.world_map.ghosts.tick(&self.world_map.players);
            self.ghosts_started += messages
                .iter()
                .filter(|(_, message)| matches!(message, ServerToClientMessage::GhostStart(_)))
                .count();
        }
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(8 * 20 + 1);
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockData> {
        self.world_map
            .chunks
            .get_block(IVec3::new(x, y, z))
            .copied()
    }

    fn id(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        self.block(x, y, z).map(|block| block.id)
    }

    fn shape(&self, x: i32, y: i32, z: i32) -> Option<RailShape> {
        self.block(x, y, z)
            .filter(|block| rails::is_rail(Some(block)))
            .map(|block| rails::shape(&block))
    }

    /// Whether `player` rides a minecart.
    fn seated(&self, player: u64) -> bool {
        self.world_map.players[&player]
            .riding
            .is_some_and(|riding| self.world_map.mobs.contains_key(&riding.mob))
    }

    /// `player` is carried to `feet`, looking `look`: the next tick sees it there.
    fn ride_to(&mut self, player: u64, feet: Vec3, look: Vec3) {
        let found = self.world_map.players.get_mut(&player).unwrap();
        found.position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
        found.camera_transform = Transform::default().looking_to(look, Vec3::Y);
        self.tick(1);
    }

    /// `player` rides the first circuit's lane `lane` from its start to its finish, through the
    /// first fork's shortcut when `short`, a tick a checkpoint.
    fn ride_circuit(&mut self, player: u64, lane: i32, short: bool) {
        let ahead = Vec3::X;
        let toward_signal = Vec3::new(0.6, 0.0, -0.8);
        for f in 0..2 {
            self.ride_to(player, on_rail(STATIONS[f], lane), ahead);
            let look = if short && f == 0 {
                toward_signal
            } else {
                ahead
            };
            self.ride_to(player, on_rail(JUNCTIONS[f] - 2, lane), look);
            self.ride_to(player, on_rail(MERGES[f], lane), ahead);
        }
        self.ride_to(player, on_rail(FINISH, lane), ahead);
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

/// The seconds a minecart pushed by its rider takes from the start of the first circuit's lane 0
/// to its finish, rolled by the engine on the rails the game laid, the shortcuts taken as
/// `short` says; none when it falls or never gets there.
fn roll_circuit(chunks: &mut ChunkMap, short: [bool; 2]) -> Option<f32> {
    // the rails of the forks as the rider chose, and the brake of the start let go
    let rail = |shape: RailShape| BlockData {
        level: shape.level(),
        ..BlockData::new(BlockId::Rail, BlockDirection::Front)
    };
    for f in 0..2 {
        let [junction, merge] = if short[f] {
            [RailShape::EastWest; 2]
        } else if f == 0 {
            [RailShape::SouthWest, RailShape::SouthEast]
        } else {
            [RailShape::NorthWest, RailShape::NorthEast]
        };
        chunks.set_block(IVec3::new(JUNCTIONS[f], 64, 0), rail(junction));
        chunks.set_block(IVec3::new(MERGES[f], 64, 0), rail(merge));
    }
    chunks.set_block(IVec3::new(START, 64, 0), rail(RailShape::EastWest));
    // the signal powers the boosters from their inverters
    let mut sim = SignalSim::default();
    let loaded: Vec<IVec3> = chunks.chunk_positions().collect();
    for chunk in loaded {
        sim.load_chunk(chunks, chunk);
    }
    for _ in 0..40 {
        sim.step(chunks, &SignalContext::default());
    }
    let half = MobKind::Minecart.size() / 2.0;
    let mut foot = Vec3::new(START as f32 + 0.5, 64.0, 0.5);
    let mut velocity = Vec3::ZERO;
    let mut along = Vec3::X;
    for tick in 0..90 * 20 {
        // the rider looks where it goes, the forward key held
        let drive = Drive {
            push: along.with_y(0.0).normalize_or_zero() * RIDER_PUSH,
            push_speed: RIDER_PUSH_SPEED,
            ..Default::default()
        };
        let rolled = rails::roll(chunks, foot, half, velocity, drive, 0.05);
        foot = rolled.foot;
        velocity = rolled.velocity;
        if let Some(way) = rolled.along {
            along = way;
        }
        if foot.y < 54.0 {
            return None;
        }
        let at_finish = Vec3::new(FINISH as f32 + 0.5, 64.0, 0.5);
        if foot.with_y(64.0).distance(at_finish) < 1.0 {
            return Some(tick as f32 / 20.0);
        }
    }
    None
}

#[test]
fn a_duel_of_rail_rush_one_rides_then_the_other_against_the_ghost() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")], 1);

    // The map: the beds of the first circuit and its boosters' inverters, the signal of each
    // fork, the gap of the first shortcut, and the stand
    assert_eq!(game.id(0, 63, 0), named("spruce_planks"));
    assert_eq!(game.id(3, 64, 1), named("inverter"), "a booster's");
    assert_eq!(game.id(JUNCTIONS[0], 64, -1), named("lime_concrete"));
    assert_eq!(game.id(GAP[0], 63, 0), named("yellow_terracotta"));
    assert_eq!(game.id(-6, 72, 0), named("glass"));
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [("pvp", false), ("hunger", false), ("fall_damage", false)] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }

    // Both ready: Ann rides first, seated on a minecart at the start, held by its brake; Bob
    // watches from the stand. The rails are laid, the forks on their main line
    game.ready(&[1, 2]);
    assert!(game.seated(1), "Ann on her minecart");
    assert!(!game.seated(2));
    assert!(
        feet(&game.world_map, 2).y >= STAND_Y - 0.01,
        "Bob on the stand"
    );
    assert_eq!(game.id(START, 64, 0), named("powered_rail"), "the brake");
    assert_eq!(game.id(3, 64, 0), named("powered_rail"), "a booster");
    assert_eq!(game.shape(JUNCTIONS[0], 64, 0), Some(RailShape::SouthWest));
    assert_eq!(game.shape(MERGES[0], 64, 0), Some(RailShape::SouthEast));
    assert_eq!(game.shape(GAP[0], 64, 0), Some(RailShape::EastWest));
    // the go, 3 s later: the brake lets go
    game.tick(3 * 20);
    assert_eq!(game.id(START, 64, 0), named("rail"));

    // A sneak off the minecart seats her again; at the first fork she looks toward the signal:
    // the junction and the merge turn to the shortcut, and back as she looks ahead
    game.world_map.players.get_mut(&1).unwrap().riding = None;
    game.tick(1);
    assert!(game.seated(1), "seated again");
    game.ride_to(1, on_rail(STATIONS[0], 0), Vec3::X);
    game.ride_to(1, on_rail(5, 0), Vec3::new(0.6, 0.0, -0.8));
    assert_eq!(game.shape(JUNCTIONS[0], 64, 0), Some(RailShape::EastWest));
    assert_eq!(game.shape(MERGES[0], 64, 0), Some(RailShape::EastWest));
    game.ride_to(1, on_rail(6, 0), Vec3::X);
    assert_eq!(game.shape(JUNCTIONS[0], 64, 0), Some(RailShape::SouthWest));
    // on the shortcut she falls through its gap: a new minecart at the station, the fork on
    // its main line again
    game.ride_to(1, on_rail(7, 0), Vec3::new(0.6, 0.0, -0.8));
    game.ride_to(1, Vec3::new(13.5, 50.0, 0.5), Vec3::X);
    assert!(game.seated(1));
    assert!(feet(&game.world_map, 1).distance(on_rail(STATIONS[0], 0)) < 1.5);
    assert_eq!(game.shape(JUNCTIONS[0], 64, 0), Some(RailShape::SouthWest));

    // 7 s into the run the first shortcut closes: its gap goes, its signal turns red; it opens
    // again 3 s later
    game.tick(7 * 20 - game.now % 20);
    let start_tick: u64 = 8 * 20 + 1 + 3 * 20;
    game.tick((start_tick + 7 * 20 + 2).saturating_sub(game.now));
    assert_eq!(game.id(GAP[1], 64, 0), None, "the gap's rail");
    assert_eq!(game.id(GAP[1], 63, 0), None, "and its bed");
    assert_eq!(game.id(JUNCTIONS[0], 64, -1), named("red_concrete"));
    game.tick(3 * 20);
    assert_eq!(game.id(GAP[1], 64, 0), named("rail"));
    assert_eq!(game.id(GAP[1], 63, 0), named("yellow_terracotta"));

    // Ann rides to the finish on the main line: her time; then Bob's turn, against her ghost,
    // shown to both
    game.ride_circuit(1, 0, false);
    assert!(!game.seated(1), "off at the finish");
    assert!(feet(&game.world_map, 1).y >= STAND_Y - 0.01, "on the stand");
    game.ghosts_started = 0;
    game.tick(5 * 20 + 2);
    assert!(game.seated(2), "Bob boards");
    assert_eq!(
        game.id(START, 64, 0),
        named("powered_rail"),
        "the brake again"
    );
    game.tick(3 * 20);
    assert_eq!(game.ghosts_started, 2, "Ann's ghost, to each");
    // Bob takes the first shortcut, open, and is faster: the first circuit is his
    game.ride_circuit(2, 0, true);
    assert!(!game.seated(2));

    // The two next circuits, nobody finishing: Bob wins the duel, one circuit to none
    for _ in 0..4 {
        let mut waited = 0;
        while !(game.seated(1) || game.seated(2)) {
            assert!(waited < 6 * 20, "a rider boards each heat");
            game.tick(1);
            waited += 1;
        }
        game.tick(3 * 20 + 76 * 20);
    }
    let standings = game.results(&hub, 1);
    assert_eq!(
        standings,
        [
            (account(2).to_string(), 1, true, 1),
            (account(1).to_string(), 2, false, 0),
        ]
    );
    let stats = bodies(&hub, "POST /v1/network/results").concat();
    assert!(stats.contains("\"shortcuts\""), "{stats}");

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

/// Three ride a grand prix at once, each on its lane; then they play again.
#[test]
fn a_grand_prix_of_three_each_on_its_lane_then_played_again() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let players = [(1, "ann"), (2, "bob"), (3, "cid")];
    let mut game = Game::start(content.path(), &hub, &players, 3);
    game.ready(&[1, 2, 3]);
    // each seated on its lane's start, a lane apart
    for id in 1..=3 {
        assert!(game.seated(id), "{id} boards");
        let lane = (id - 1) as i32;
        assert!(feet(&game.world_map, id).distance(on_rail(START, lane)) < 1.5);
        assert_eq!(game.id(3, 64, lane * LANE_GAP), named("powered_rail"));
    }
    game.tick(3 * 20);
    // Cid's way through the first fork does not turn Ann's
    game.ride_to(3, on_rail(STATIONS[0], 2), Vec3::X);
    game.ride_to(3, on_rail(5, 2), Vec3::new(0.6, 0.0, -0.8));
    assert_eq!(
        game.shape(JUNCTIONS[0], 64, 2 * LANE_GAP),
        Some(RailShape::EastWest)
    );
    assert_eq!(game.shape(JUNCTIONS[0], 64, 0), Some(RailShape::SouthWest));
    // Cid first, Ann second, Bob never
    game.ride_circuit(3, 2, true);
    game.ride_circuit(1, 0, false);
    game.tick(76 * 20);
    // the two next circuits, nobody finishing: Cid 10, Ann 8, Bob 0
    for _ in 0..2 {
        game.tick(5 * 20 + 3 * 20 + 76 * 20);
    }
    let standings = game.results(&hub, 5 * 20);
    assert_eq!(
        standings,
        [
            (account(3).to_string(), 1, true, 10),
            (account(1).to_string(), 2, false, 8),
            (account(2).to_string(), 3, false, 0),
        ]
    );

    // Everyone plays again: the minecarts go, everyone waits on the stand
    game.tick(20);
    for id in 1..=3 {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    assert!(game.world_map.mobs.is_empty(), "no minecart left");
    for id in 1..=3 {
        assert!(!game.seated(id));
        assert!(feet(&game.world_map, id).y >= STAND_Y - 0.01, "{id} waits");
    }
}

/// The engine's minecart rolls the first circuit the game laid, from the start to the finish,
/// sped up by its boosters, on the main line and through the shortcuts, faster through them.
#[test]
fn a_minecart_rolls_the_first_circuit_on_the_rails_the_game_laid() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")], 1);
    game.ready(&[1]);
    game.tick(20);
    let main = roll_circuit(&mut game.world_map.chunks, [false, false]).expect("the main line");
    let short = roll_circuit(&mut game.world_map.chunks, [true, true]).expect("the shortcuts");
    assert!(short + 2.0 < main, "{short} s against {main} s");
    assert!((10.0..40.0).contains(&main), "{main} s");
    // a booster speeds the minecart past what the rider's push gives
    let booster = game.block(3, 64, 0).unwrap();
    assert_eq!(booster.level & rails::POWERED, rails::POWERED, "powered");
}
