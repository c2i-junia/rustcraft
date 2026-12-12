//! The Wall (`games/wall/`), the network pack as a server of the official network runs it
//! (`--network-pack wall --ephemeral --world-type void`): its worldgen lays the platform and the
//! gallery in a void world, and its gameplay plays a duel of rounds, and a game alone, with a hub
//! of the tests. The players stand where a client would have put them; a fall off the platform is
//! a drop of their feet, as gravity would, and the walls, movers, push them as the movement does
//! (`shared::players::pushing`). Its mods are built by `just build-mods wall`.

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

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn wall_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("wall");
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
    uuid::Uuid::from_u128(0x7e00 + u128::from(player))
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
const GALLERY: Vec3 = Vec3::new(15.5, 68.0, 0.5);

/// A server of The Wall reporting to `hub`, with the chunks of its map, and `players` come.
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
            NetworkInstance::Game("wall".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("wall".to_string(), wall_pack())],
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
        for x in -1..=1 {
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
            mods.run_command("seats off", first, &mut world_map);
        }
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        Game {
            mods,
            world_map,
            now: 0,
        }
    }

    /// The real-time tick of the server: three to a world tick.
    fn realtime(&self) -> u64 {
        self.world_map.realtime
    }

    fn tick(&mut self, ticks: u64) {
        let span = shared::WORLD_TICK_RATIO;
        for _ in 0..ticks {
            self.now += 1;
            // the inputs of the world tick, which the walls push the players by
            self.world_map.realtime += span;
            let tick = self.world_map.realtime;
            let ServerWorldMap {
                players, chunks, ..
            } = &mut self.world_map;
            for player in players.values_mut() {
                shared::players::pushing::push_by_movers(player, chunks, tick, span);
            }
            self.mods.tick(self.now, &mut self.world_map);
        }
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5 s.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick((3 + 5) * 20 + 1);
        assert!(self.mods.take_notices().is_empty(), "the round runs");
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        block_at(&self.world_map, IVec3::new(x, y, z))
    }

    /// The slice the first wall on its way is over and the columns of its holes at the feet's
    /// level, once one shows within `ticks`.
    fn wall(&mut self, ticks: u64) -> (i32, Vec<i32>) {
        for _ in 0..ticks {
            let tick = self.realtime() as f64;
            if let Some(wall) = self
                .world_map
                .chunks
                .movers()
                .iter()
                .find(|mover| mover.present(tick))
            {
                let z = wall.origin_at(tick).z.floor() as i32;
                let cells = wall.cells_at(tick);
                let holes = (-4..=4)
                    // the row at the feet: the cells are from the foot of the wall
                    .filter(|&x| !cells.iter().any(|cell| cell.at == IVec3::new(x, 0, 0)))
                    .collect();
                return (z, holes);
            }
            self.tick(1);
        }
        panic!("no wall came");
    }

    /// Whether a wall is on its way.
    fn walls_shown(&self) -> bool {
        let tick = self.realtime() as f64;
        self.world_map
            .chunks
            .movers()
            .iter()
            .any(|mover| mover.present(tick))
    }

    /// Ticks through the end of the game (the replay, the winners, the results) until the hub
    /// sent each of the `players` to a lobby: however long the end lasts, not a count of ticks.
    fn end_in_the_lobby(&mut self, players: usize) {
        let mut transfers = PendingTransfers::with_tokens();
        let sent = |transfers: &PendingTransfers| transfers.pending().len() == players;
        // two minutes of the game at most, then the answer of the hub, which comes in its time
        for _ in 0..2 * 60 * 20 {
            self.tick(1);
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            if sent(&transfers) {
                return;
            }
        }
        wait_hub(
            &mut self.mods,
            &mut self.world_map,
            &mut transfers,
            "sent everyone to the lobby",
            sent,
        );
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
fn a_duel_on_the_wall_from_the_waiting_end_in_the_lobby() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // The map: the widest platform over the void, the gallery east of it
    let trim = BlockId::from_name("gray_concrete").unwrap();
    let floor = BlockId::from_name("white_concrete").unwrap();
    assert_eq!(game.block(0, 64, 0), Some(floor));
    assert_eq!(game.block(8, 64, 0), Some(trim), "the edge, 17 wide");
    assert_eq!(game.block(0, 64, 8), None, "the void past its end");
    assert_eq!(
        game.block(15, 67, 0),
        BlockId::from_name("glass"),
        "the gallery"
    );
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "mob_spawning", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }
    for id in 1..=2 {
        assert_eq!(
            feet(&game.world_map, id),
            GALLERY,
            "{id} waits in the gallery"
        );
    }

    // Both ready: the platform narrows to 9 for two, each at its place across its middle
    game.ready(&[1, 2]);
    assert_eq!(game.block(4, 64, 0), Some(trim), "9 wide");
    assert_eq!(game.block(5, 64, 0), None);
    assert_eq!(feet(&game.world_map, 1), Vec3::new(-1.25, 65.0, 0.5));
    assert_eq!(feet(&game.world_map, 2), Vec3::new(2.25, 65.0, 0.5));
    for id in 1..=2 {
        assert_eq!(game.world_map.players[&id].game_mode, GameMode::Adventure);
    }

    // 3 s later the first wall comes from the north, a doorway three wide and two high
    let (z, holes) = game.wall(4 * 20);
    assert!(z < -7, "it shows before the platform: {z}");
    assert_eq!(holes.len(), 3, "{holes:?}");
    // Ann stands in its doorway, Bob in a column of blocks
    let door = holes[0] as f32 + 1.5;
    let solid = (-4..=4)
        .find(|x| !holes.contains(x) && !holes.contains(&(x - 1)) && !holes.contains(&(x + 1)));
    let solid = solid.expect("a column of blocks away from the door") as f32 + 0.5;
    stand(&mut game.world_map, 1, Vec3::new(door, 65.0, 0.5));
    stand(&mut game.world_map, 2, Vec3::new(solid, 65.0, 0.5));
    // it goes by: Ann stays where she was, Bob is pushed ahead of it, off the platform's end
    let mut pushed = false;
    // the first wall goes by in 21 steps of 5 ticks, before the second comes
    for _ in 0..22 * 5 {
        game.tick(1);
        let bob = feet(&game.world_map, 2);
        if bob.z > 0.5 {
            pushed = true;
        }
    }
    assert!(pushed, "Bob was pushed");
    assert_eq!(
        feet(&game.world_map, 1),
        Vec3::new(door, 65.0, 0.5),
        "Ann went through"
    );
    let bob = feet(&game.world_map, 2);
    assert!(bob.z > 7.5, "Bob over the void: {bob}");
    assert_eq!(bob.x, solid, "pushed straight on");
    assert!(
        !game.walls_shown(),
        "the wall is taken away past the platform"
    );

    // Bob falls: out, to the gallery; Ann wins the first round
    stand(&mut game.world_map, 2, Vec3::new(solid, 50.0, 10.0));
    game.tick(1);
    assert_eq!(feet(&game.world_map, 2), GALLERY, "Bob watches");
    // the second round, 5 s later: both back at their places
    game.tick(5 * 20 + 1);
    assert_eq!(feet(&game.world_map, 1), Vec3::new(-1.25, 65.0, 0.5));
    assert_eq!(feet(&game.world_map, 2), Vec3::new(2.25, 65.0, 0.5));
    // a fall before the walls come only puts back at the place
    stand(&mut game.world_map, 2, Vec3::new(2.25, 50.0, 0.5));
    game.tick(1);
    assert_eq!(feet(&game.world_map, 2), Vec3::new(2.25, 65.0, 0.5));
    // once they come, Bob falls again: Ann has won two rounds of three, the game
    game.tick(3 * 20);
    stand(&mut game.world_map, 2, Vec3::new(2.25, 50.0, 0.5));
    let standings = game.results(&hub, 20);
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 2),
            (account(2).to_string(), 2, false, 0),
        ]
    );

    // The results show a while, then everyone goes back to the lobby
    game.tick(20);
    assert!(
        hub.requests("POST /v1/network/lobby").is_empty(),
        "the results show"
    );
    game.end_in_the_lobby(2);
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

/// Alone, `/start` starts the game after the intro: an endless round, scored by the walls passed, that
/// wins nothing.
#[test]
fn alone_the_wall_is_endless_practice() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    game.ready(&[1]);
    assert_eq!(feet(&game.world_map, 1).y, 65.0, "on the platform");
    // Ann stands in the hole of each wall of the first two waves, which go by
    for _ in 0..2 {
        let (_, holes) = game.wall(5 * 20);
        let x = holes[0] as f32 + 0.5;
        stand(&mut game.world_map, 1, Vec3::new(x, 65.0, 0.5));
        let mut waited = 0;
        while game.walls_shown() {
            game.tick(1);
            waited += 1;
            assert!(waited <= 25 * 6, "the wall goes by");
        }
        assert_eq!(
            feet(&game.world_map, 1),
            Vec3::new(x, 65.0, 0.5),
            "never pushed"
        );
    }
    stand(&mut game.world_map, 1, Vec3::new(0.5, 50.0, 0.5));
    let standings = game.results(&hub, 20);
    assert_eq!(standings, [(account(1).to_string(), 1, false, 2)]);
}

/// Alone, Play again: the results end at once, the platform is laid whole again (its widest,
/// a hole the walls left filled), Ann waits again ready in the gallery, and her second game is
/// reported as the round after the first.
#[test]
fn alone_the_wall_plays_again_on_the_platform_laid_again() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    let trim = BlockId::from_name("gray_concrete").unwrap();
    let floor = BlockId::from_name("white_concrete").unwrap();
    game.ready(&[1]);
    assert_eq!(game.block(5, 64, 0), None, "9 wide alone");
    // once the walls come, she falls
    game.wall(5 * 20);
    stand(&mut game.world_map, 1, Vec3::new(0.5, 50.0, 0.5));
    game.results(&hub, 20);
    // a hole in the floor
    game.world_map.chunks.remove_block(IVec3::new(0, 64, 0));

    let chosen = game.mods.run_command("again", 1, &mut game.world_map);
    assert_eq!(chosen.as_deref(), Some(""), "Ann chose to play again");
    game.tick(1);
    assert_eq!(game.block(0, 64, 0), Some(floor), "the hole filled");
    assert_eq!(game.block(8, 64, 0), Some(trim), "17 wide again");
    assert!(!game.walls_shown());
    assert_eq!(feet(&game.world_map, 1), GALLERY, "back in the gallery");
    assert_eq!(game.world_map.players[&1].game_mode, GameMode::Adventure);

    // ready already: 3 s, the intro, then the second game, on the platform for one
    game.tick((3 + 5) * 20 + 1);
    assert_eq!(feet(&game.world_map, 1).y, 65.0, "on the platform");
    assert_eq!(game.block(5, 64, 0), None, "9 wide alone");
    game.wall(5 * 20);
    stand(&mut game.world_map, 1, Vec3::new(0.5, 50.0, 0.5));
    game.tick(20);
    let mut transfers = PendingTransfers::with_tokens();
    wait_hub(
        &mut game.mods,
        &mut game.world_map,
        &mut transfers,
        "sent the second results",
        |_| hub.requests("POST /v1/network/results").len() == 2,
    );
    let results: Vec<serde_json::Value> = bodies(&hub, "POST /v1/network/results")
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(results[0].get("round"), None, "the first as before");
    assert_eq!(results[1]["round"], 1);
    assert!(transfers.pending().is_empty(), "Ann stayed");
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}
