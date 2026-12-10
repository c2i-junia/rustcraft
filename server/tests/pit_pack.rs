//! The Pit (`games/pit/`), the network pack as a server of the official network runs it
//! (`--network-pack pit --ephemeral --world-type void`): its worldgen digs the shaft and the
//! gallery in a void world, and its gameplay lays the strata of a round, opens the lid and plays
//! a dive alone and a race, with a hub of the tests. The players stand where a client would have
//! put them, and their air moves are what the engine would have made of their inputs: a slam is
//! its flag and its count of the Footwork. Its mods are built by `just build-mods pit`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::messages::{LangText, RoundVerdict};
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, WorldGenSettings, WorldPreset, WorldRules,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/how-to/run-the-tests.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The lid of the shaft (`common::RIM_Y`), the floor of its bottom (`common::BOTTOM_Y`), the
/// half of its width (`common::HALF`), and where the gallery has the players wait
/// (`common::WAITING_SPAWN`).
const RIM_Y: i32 = 176;
const BOTTOM_Y: i32 = -16;
const HALF: i32 = 8;
const GALLERY: Vec3 = Vec3::new(0.5, 182.0, 15.5);
/// The seconds on the lid before it opens (`common::READY_SECS`), and the longest a round lasts
/// (`common::ROUND_CAP_SECS`).
const READY_SECS: u64 = 3;
/// Enough ticks for a round to end once nobody dives any more: the title of its end shows a
/// while first (`CLOSING_TICKS`).
const ENDS_WITHIN: u64 = 3 * 20;
/// Enough ticks for the results to show after the round ended: the camera turns about the
/// winners first (`Settings::winners_secs`).
const RESULTS_WITHIN: u64 = 5 * 20;
/// Enough ticks for the game to lay its whole shaft again (`LAYERS_A_TICK` chunk layers a tick).
const LAYERS_TICKS: u64 = 20;
const ROUND_CAP_SECS: u64 = 150;

/// The folder of the pack, its mods built.
fn pit_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("pit");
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
    uuid::Uuid::from_u128(0x9100 + u128::from(player))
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

/// Puts the feet of `player` at `feet`, in the air or on the ground, as its client would have
/// moved it.
fn stand(world_map: &mut ServerWorldMap, player: u64, feet: Vec3, on_ground: bool) {
    let player = world_map.players.get_mut(&player).unwrap();
    player.position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
    player.on_ground = on_ground;
}

/// The blocks a slam shatters: the stained glass of the strata.
fn glass() -> Vec<BlockId> {
    [
        "cyan_stained_glass",
        "light_blue_stained_glass",
        "lime_stained_glass",
    ]
    .iter()
    .filter_map(|name| BlockId::from_name(name))
    .collect()
}

/// A server of The Pit reporting to `hub`, with the chunks of its shaft and its gallery, and
/// `players` come.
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
            NetworkInstance::Game("pit".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("pit".to_string(), pit_pack())],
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
        // the whole shaft, from under its bottom to over its rim, and the gallery south of it
        for x in -1..=0 {
            for y in (BOTTOM_Y.div_euclid(16))..=((RIM_Y + 16).div_euclid(16)) {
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

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5 s, the
    /// divers on the lid.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick((3 + 5) * 20 + 1);
        let notices = self.mods.take_notices();
        assert!(notices.is_empty(), "the round runs: {notices:?}");
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        self.world_map
            .chunks
            .get_block(IVec3::new(x, y, z))
            .map(|block| block.id)
    }

    /// The cells of the middle of the shaft, well inside its walls.
    fn middle() -> impl Iterator<Item = (i32, i32)> {
        (-HALF + 2..=HALF - 2).flat_map(|x| (-HALF + 2..=HALF - 2).map(move |z| (x, z)))
    }

    /// The height of the first stratum under the lid.
    fn first_stratum(&self) -> i32 {
        (BOTTOM_Y + 1..RIM_Y)
            .rev()
            .find(|&y| Self::middle().any(|(x, z)| self.block(x, y, z).is_some()))
            .expect("a stratum under the lid")
    }

    /// What the game told `player` since the last call: titles (the title, then its line), lines
    /// over the hotbar and chat lines, in order.
    fn told(&mut self, player: u64) -> Vec<LangText> {
        self.mods
            .take_told()
            .into_iter()
            .filter(|(to, _)| *to == player)
            .map(|(_, text)| text)
            .collect()
    }

    /// The verdict the last results showed `player`, if any since the last call.
    fn verdict(&mut self, player: u64) -> Option<RoundVerdict> {
        self.mods
            .take_verdicts()
            .into_iter()
            .rev()
            .find(|(who, _)| *who == player)
            .map(|(_, verdict)| verdict)
    }

    /// The results the hub got, once, by placement: the account, the placement, whether it won,
    /// the score.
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
        standings.sort_by_key(|standing| standing.1);
        standings
    }
}

/// Alone: the divers wait in the gallery, stand on the lid, which opens after the countdown; a
/// slam shatters the glass of a stratum about it and gives the gusts back, and the bottom ends
/// the run with its points; Play again shuts the lid and takes the end's title away.
#[test]
fn alone_a_slam_shatters_the_glass_the_bottom_ends_the_run_and_play_again_clears_it() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);

    // The map: the shaft open down to its bottom, the gallery south of it
    assert_eq!(
        feet(&game.world_map, 1),
        GALLERY,
        "Ann waits in the gallery"
    );
    assert!(
        game.block(0, BOTTOM_Y, 0).is_some(),
        "the floor of the bottom"
    );
    assert!(
        game.block(HALF + 1, RIM_Y - 40, 0).is_some(),
        "the wall of the shaft"
    );
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }
    for rule in ["slamming", "gusting", "air_jumping"] {
        assert_eq!(rules.get(rule), Some(true), "{rule}");
    }

    // Ready: Ann on the shut lid, which holds her until the go
    game.ready(&[1]);
    let on_lid = feet(&game.world_map, 1);
    assert_eq!(on_lid.y, (RIM_Y + 1) as f32, "on the lid");
    assert!(game.block(0, RIM_Y, 0).is_some(), "the lid shut");
    assert_eq!(game.world_map.players[&1].game_mode, GameMode::Adventure);
    let stratum = game.first_stratum();
    assert!(stratum < RIM_Y - 3, "room under the lid to slam");
    let glass = glass();
    let (x, z) = Game::middle()
        .find(|&(x, z)| {
            game.block(x, stratum, z)
                .is_some_and(|block| glass.contains(&block))
        })
        .expect("glass on the first stratum");
    game.tick(READY_SECS * 20);
    assert!(game.block(0, RIM_Y, 0).is_none(), "the lid opens at the go");

    // A slam over the glass: it shatters under her before she lands, and her gusts come back
    let player = game.world_map.players.get_mut(&1).unwrap();
    player.footwork.gust_spent_ms = u32::MAX / 2;
    player.footwork.slamming = true;
    stand(
        &mut game.world_map,
        1,
        Vec3::new(x as f32 + 0.5, (stratum + 4) as f32, z as f32 + 0.5),
        false,
    );
    game.tick(1);
    assert!(game.block(x, stratum, z).is_none(), "shattered under her");
    assert_eq!(
        game.world_map.players[&1].footwork.gust_spent_ms, 0,
        "the hit gives every gust back"
    );
    let far = Game::middle().find(|&(fx, fz)| {
        (fx - x).abs() + (fz - z).abs() >= 6
            && game
                .block(fx, stratum, fz)
                .is_some_and(|block| glass.contains(&block))
    });
    let (fx, fz) = far.expect("only the glass about her shatters");

    // Stood on the glass left, without a slam: it holds a while, then cracks under her
    game.world_map
        .players
        .get_mut(&1)
        .unwrap()
        .footwork
        .slamming = false;
    stand(
        &mut game.world_map,
        1,
        Vec3::new(fx as f32 + 0.5, (stratum + 1) as f32, fz as f32 + 0.5),
        true,
    );
    game.tick(2);
    assert!(
        game.block(fx, stratum, fz).is_some(),
        "it holds her a while"
    );
    let mut waited = 0;
    while game.block(fx, stratum, fz).is_some() {
        game.tick(1);
        waited += 1;
        assert!(waited < 20 * 20, "the glass cracks under her");
    }

    // The bottom: the run ends, won, with the points of the glass
    stand(
        &mut game.world_map,
        1,
        Vec3::new(0.5, (BOTTOM_Y + 1) as f32, 0.5),
        true,
    );
    game.tick(1);
    let ended = game.told(1);
    assert!(
        ended.iter().any(|text| text.key.starts_with("pit.medal.")),
        "the medal of the dive as a title: {ended:?}"
    );
    let standings = game.results(&hub, ENDS_WITHIN);
    let [(who, 1, true, points)] = &standings[..] else {
        panic!("Ann alone, at the bottom: {standings:?}");
    };
    assert_eq!(who, &account(1).to_string());
    assert!(*points > 0, "the glass and the time count: {points}");
    // alone, a medal is a victory, never the kit's draw of a round nobody won
    game.tick(RESULTS_WITHIN);
    assert_eq!(game.verdict(1), Some(RoundVerdict::Victory));

    // Play again: the lid shut again, and the combo over the hotbar and any title taken away,
    // which would stay their few seconds over the waiting room and the intro
    game.told(1);
    let chosen = game.mods.run_command("again", 1, &mut game.world_map);
    assert_eq!(chosen.as_deref(), Some(""), "Ann chose to play again");
    game.tick(1);
    let again = game.told(1);
    // an empty line over the hotbar, then an empty title and the empty line under it
    assert!(
        again
            .windows(3)
            .any(|taken| taken.iter().all(|text| text.key.is_empty())),
        "the bar and the title taken away: {again:?}"
    );
    game.tick(LAYERS_TICKS);
    assert!(game.block(0, RIM_Y, 0).is_some(), "the lid shut again");
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}

/// Three race: the magma puts one out at once, the first at the bottom wins, and the ember
/// ceiling catches the one who stayed at the top; those out are ranked by how deep they went.
#[test]
fn a_race_down_the_pit_ranks_the_arrival_then_the_depth_of_those_out() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob"), (3, "cat")]);
    game.ready(&[1, 2, 3]);
    let spots: Vec<Vec3> = (1..=3).map(|id| feet(&game.world_map, id)).collect();
    for spot in &spots {
        assert_eq!(spot.y, (RIM_Y + 1) as f32, "on the lid");
    }
    assert!(
        spots[0].distance(spots[1]) > 1.0 && spots[1].distance(spots[2]) > 1.0,
        "apart: {spots:?}"
    );
    // a step off the lid before the go puts back on it
    stand(&mut game.world_map, 2, Vec3::new(0.5, 150.0, 0.5), false);
    game.tick(1);
    assert_eq!(feet(&game.world_map, 2), spots[1], "back on the lid");
    game.tick(READY_SECS * 20);
    assert!(game.block(0, RIM_Y, 0).is_none(), "the lid opens at the go");

    // Cat lands on magma: out, to the gallery
    let magma = BlockId::from_name("magma").unwrap();
    game.world_map.chunks.set_block(
        IVec3::new(0, 100, 0),
        BlockData::new(magma, BlockDirection::Front),
    );
    stand(&mut game.world_map, 3, Vec3::new(0.5, 101.0, 0.5), true);
    game.tick(1);
    assert_eq!(feet(&game.world_map, 3), GALLERY, "Cat watches");

    // Bob reaches the bottom; Ann stays at the top, where the ceiling comes down on her
    stand(
        &mut game.world_map,
        2,
        Vec3::new(0.5, (BOTTOM_Y + 1) as f32, 0.5),
        true,
    );
    game.tick(1);
    assert_eq!(
        feet(&game.world_map, 2).y,
        (BOTTOM_Y + 1) as f32,
        "Bob stays at the bottom"
    );
    let mut waited = 0;
    while feet(&game.world_map, 1) != GALLERY {
        game.tick(1);
        waited += 1;
        assert!(waited < ROUND_CAP_SECS * 20, "the ceiling catches Ann");
    }
    let burning = (RIM_Y + 1..RIM_Y + 12).any(|y| game.block(0, y, 0) == Some(magma));
    assert!(burning, "the ember ceiling over the lid");

    let standings = game.results(&hub, ENDS_WITHIN);
    let order: Vec<(String, u64, bool)> = standings
        .iter()
        .map(|(who, placement, won, _)| (who.clone(), *placement, *won))
        .collect();
    assert_eq!(
        order,
        [
            (account(2).to_string(), 1, true),
            (account(3).to_string(), 2, false),
            (account(1).to_string(), 3, false),
        ]
    );
}

/// Alone, the ember ceiling catches a diver who stays at the top: the run ends without a medal,
/// which is a defeat and not the kit's draw of a round nobody won, and the title that says so is
/// taken away before the results show, not left over them.
#[test]
fn alone_the_ceiling_ends_a_dive_without_a_medal_in_a_defeat_its_title_gone_before_the_results() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    game.ready(&[1]);
    game.tick(READY_SECS * 20);
    assert!(game.block(0, RIM_Y, 0).is_none(), "the lid opens at the go");
    game.told(1);

    // Ann stays where the lid was, without a slam: the ceiling comes down on her
    let mut waited = 0;
    while feet(&game.world_map, 1) != GALLERY {
        game.tick(1);
        waited += 1;
        assert!(waited < ROUND_CAP_SECS * 20, "the ceiling catches Ann");
    }
    let caught = game.told(1);
    assert!(
        caught.iter().any(|text| text.key == "pit.out.ceiling"),
        "why the run ended, as a title: {caught:?}"
    );
    let standings = game.results(&hub, ENDS_WITHIN);
    assert_eq!(standings, [(account(1).to_string(), 1, false, 0)]);
    // before the results: an empty line over the hotbar, then an empty title and its line
    let closed = game.told(1);
    assert!(
        closed
            .windows(3)
            .any(|taken| taken.iter().all(|text| text.key.is_empty())),
        "the title of the end taken away: {closed:?}"
    );
    game.tick(RESULTS_WITHIN);
    assert_eq!(game.verdict(1), Some(RoundVerdict::Defeat));
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}
