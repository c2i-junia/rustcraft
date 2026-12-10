//! Bombercraft (`games/bombercraft/`), the network pack as a server of the official
//! network runs it (`--network-pack bombercraft --ephemeral --world-type void`): its worldgen
//! lays the arena and the gallery in a void world, and its gameplay plays real rounds with a hub
//! of the tests. The right clicks with the bombs are sent as the client would have; the rest is
//! the pack's. Its mods are built by `just build-mods bombercraft`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::blocks::UsedItem;
use shared::players::effects::EffectKind;
use shared::players::game_mode::{DeathCause, GameMode, MAX_HEALTH};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

use crate::pack_harness;

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/how-to/run-the-tests.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 11;
const TICKS: u64 = 20;

/// The height of the arena's floor, and of the gallery's (`common::FLOOR_Y`, `GALLERY_Y`).
const FLOOR_Y: i32 = 64;
const GALLERY_Y: i32 = 78;
/// Where the gallery has the players wait, and the spectators watch (`common::WAITING_SPAWN`).
const GALLERY: Vec3 = Vec3::new(0.5, 79.0, 0.5);
/// The side of the small arena, in cells, which a round of up to four takes by default; its
/// cell `(i, j)` is the column `(i - SMALL / 2, j - SMALL / 2)`.
const SMALL: i32 = 15;
/// The ticks of a bomb's fuse, of its flames, and of the rounds (`common::FUSE_TICKS`...).
const FUSE: u64 = 50;
const FLAMES: u64 = 12;
const SUDDEN_DEATH_SECS: u64 = 90;
const ARCADE_SECS: u64 = 180;
const FIRST_WAVE_SECS: u64 = 3;
const WAVE_BREAK_SECS: u64 = 4;

/// The folder of the pack, its mods built.
fn bombercraft_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("bombercraft");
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
    uuid::Uuid::from_u128(0xb000 + u128::from(player))
}

fn named(name: &str) -> Option<BlockId> {
    BlockId::from_name(name)
}

/// The column of the cell `(i, j)` of the small arena.
fn column((i, j): (i32, i32)) -> (i32, i32) {
    (i - SMALL / 2, j - SMALL / 2)
}

/// The feet of a body standing on the cell `(i, j)` of the small arena.
fn on(cell: (i32, i32)) -> Vec3 {
    let (x, z) = column(cell);
    Vec3::new(x as f32 + 0.5, (FLOOR_Y + 1) as f32, z as f32 + 0.5)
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

/// One player's line of the results the hub got.
#[derive(Debug)]
struct Line {
    placement: u64,
    won: bool,
    score: i64,
    stats: serde_json::Value,
}

/// A server of Bombercraft reporting to `hub`, with the chunks of its arena, and `players`
/// come.
struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
    bomb: ItemId,
}

impl Game {
    fn start(content: &Path, hub: &testing::FakeHub, players: &[(u64, &str)]) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("bombercraft".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("bombercraft".to_string(), bombercraft_pack())],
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
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        Game {
            mods,
            world_map,
            now: 0,
            bomb: ItemId::from_name("tnt").unwrap(),
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.simulate();
            self.deliver();
        }
    }

    /// The simulation of the next tick, the mods' included: what they did is in the world, the
    /// deaths not told yet.
    fn simulate(&mut self) {
        self.now += 1;
        self.mods.set_now(self.now);
        self.mods.tick(self.now, &mut self.world_map);
    }

    /// The end of the tick `simulate` ran: the events of the mods (`events_system`), the deaths
    /// told, and the budget of the tick closed.
    fn deliver(&mut self) {
        self.mods.events(&mut self.world_map);
        self.mods.end_tick();
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(8 * TICKS + 1);
        assert!(self.mods.take_notices().is_empty(), "the round runs");
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        self.world_map
            .chunks
            .get_block(IVec3::new(x, y, z))
            .map(|block| block.id)
    }

    /// The block at the feet of a body on the cell `(i, j)` of the small arena.
    fn on_cell(&self, cell: (i32, i32)) -> Option<BlockId> {
        let (x, z) = column(cell);
        self.block(x, FLOOR_Y + 1, z)
    }

    /// The floor of the cell `(i, j)` of the small arena.
    fn floor(&self, cell: (i32, i32)) -> Option<BlockId> {
        let (x, z) = column(cell);
        self.block(x, FLOOR_Y, z)
    }

    /// How many bombs `player` holds.
    fn bombs(&self, player: u64) -> u32 {
        self.world_map.players[&player]
            .inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == self.bomb)
            .map(|stack| stack.nb)
            .sum()
    }

    /// The bombs blinking in the world.
    fn blinking(&self) -> usize {
        self.world_map.tnt.primed.len()
    }

    /// `player` goes to `at` (its feet), as its walk would have taken it.
    fn put(&mut self, player: u64, at: Vec3) {
        let body = self.world_map.players.get_mut(&player).unwrap();
        body.position = at + Vec3::Y * PLAYER_HEIGHT / 2.0;
    }

    /// `player` right-clicks with its bombs, as its client would have told the server.
    /// `player` right-clicks with its bombs aiming at nothing within reach, as its client would
    /// have told the server: the bomb goes at its feet.
    fn drop_bomb(&mut self, player: u64) {
        let used = UsedItem {
            item: self.bomb,
            target: None,
            against: None,
        };
        self.mods.use_item(player, used, &mut self.world_map);
    }

    /// `player` right-clicks with its bombs aiming at the top of the block under `against`: a
    /// block would be placed at `against`.
    fn aim_bomb(&mut self, player: u64, against: IVec3) {
        let used = UsedItem {
            item: self.bomb,
            target: Some(against - IVec3::Y),
            against: Some(against),
        };
        self.mods.use_item(player, used, &mut self.world_map);
    }

    /// The columns of the bombs blinking in the world.
    fn bomb_columns(&self) -> Vec<(i32, i32)> {
        self.world_map
            .tnt
            .primed
            .values()
            .map(|primed| (primed.at.x.floor() as i32, primed.at.z.floor() as i32))
            .collect()
    }

    fn dead_or_away(&self, player: u64) -> bool {
        let body = &self.world_map.players[&player];
        body.is_dead() || feet(&self.world_map, player).y >= GALLERY_Y as f32
    }

    /// The results the hub got, once, by player.
    fn results(&mut self, hub: &testing::FakeHub, within: u64) -> Vec<(u64, Line)> {
        self.tick(within);
        let mut transfers = PendingTransfers::with_tokens();
        let start = Instant::now();
        while hub.requests("POST /v1/network/results").is_empty() {
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            assert!(start.elapsed() < WAIT_TIMEOUT, "the round ends");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
        let [results] = &bodies(hub, "POST /v1/network/results")[..] else {
            panic!("the results once");
        };
        let results: serde_json::Value = serde_json::from_str(results).unwrap();
        let accounts: Vec<u64> = self.world_map.players.keys().copied().collect();
        results["results"]
            .as_array()
            .expect("a list of results")
            .iter()
            .map(|result| {
                let id = accounts
                    .iter()
                    .copied()
                    .find(|&id| account(id).to_string() == result["account"].as_str().unwrap())
                    .expect("a player of the round");
                let line = Line {
                    placement: result["placement"].as_u64().unwrap(),
                    won: result["won"].as_bool().unwrap(),
                    score: result["score"].as_i64().unwrap(),
                    stats: result["stats"].clone(),
                };
                (id, line)
            })
            .collect()
    }
}

fn line(results: &[(u64, Line)], player: u64) -> &Line {
    &results.iter().find(|(id, _)| *id == player).unwrap().1
}

/// Three sappers: a bomb blows a cross that kills the one in it and spares the one away, sets
/// off another bomb in its arms, and gives both back; a sapper on its own bomb is out, and the
/// last standing wins with its kill.
#[test]
fn a_bomb_blows_a_cross_kills_who_stands_in_it_and_sets_off_the_next() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob"), (3, "cid")]);

    // The gallery over the empty arena: its glass floor, the floor, walls and pillars below
    assert_eq!(game.block(0, GALLERY_Y, 0), named("glass"), "the gallery");
    assert!(game.block(5, FLOOR_Y, 5).is_some(), "the floor");
    assert_eq!(game.block(-11, FLOOR_Y + 1, 3), named("polished_basalt"));
    assert_eq!(game.block(-9, FLOOR_Y + 1, -9), named("obsidian"));
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [
        ("pvp", false),
        ("blast_breaking", false),
        ("item_drops", false),
        ("mantling", false),
    ] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }
    for id in 1..=3 {
        assert_eq!(feet(&game.world_map, id), GALLERY, "{id} waits");
    }

    // The round: the small arena, walled in the large one's box, each sapper in a corner of
    // its own with a bomb in hand
    game.ready(&[1, 2, 3]);
    let corners = [(1, 1), (SMALL - 2, SMALL - 2), (SMALL - 2, 1)].map(on);
    let mut starts: Vec<Vec3> = (1..=3).map(|id| feet(&game.world_map, id)).collect();
    for corner in corners {
        assert!(starts.contains(&corner), "{corner} in {starts:?}");
        starts.retain(|&start| start != corner);
    }
    let (x, z) = column((0, 3));
    assert_eq!(game.block(x, FLOOR_Y + 1, z), named("polished_basalt"));
    assert_eq!(game.block(x - 1, FLOOR_Y + 1, z), named("polished_basalt"));
    for id in 1..=3 {
        let body = &game.world_map.players[&id];
        assert_eq!(body.game_mode, GameMode::Adventure);
        assert_eq!(game.bombs(id), 1);
        assert!(body.effects.level(EffectKind::FireResistance) > 0);
    }
    for cell in [(1, 1), (2, 1), (3, 1), (1, 2), (1, 3)] {
        assert_eq!(
            game.on_cell(cell),
            None,
            "{cell:?}: the corner's shelter is clear"
        );
    }
    assert_eq!(game.on_cell((2, 2)), named("obsidian"), "a pillar");

    // Ann drops her bomb in her corner, and cannot drop a second; Bob stands two cells along
    // its arm
    game.put(1, on((1, 1)));
    game.put(2, on((3, 1)));
    game.put(3, on((SMALL - 2, SMALL - 2)));
    game.drop_bomb(1);
    assert_eq!(game.blinking(), 1);
    assert_eq!(game.bombs(1), 0);
    game.drop_bomb(1);
    assert_eq!(game.blinking(), 1, "one bomb in hand");
    // she steps past Bob, out of the arm
    game.put(1, on((4, 1)));

    // Cid comes and drops his in the other arm, then runs off
    game.tick(TICKS);
    game.put(3, on((1, 3)));
    game.drop_bomb(3);
    assert_eq!(game.blinking(), 2);
    assert_eq!(game.bombs(3), 0);
    game.put(3, GALLERY);

    // Ann's goes off at the end of its fuse, Cid's with it: both have theirs back, the arms
    // burn, and Bob, in one, is out of the round
    game.tick(FUSE - TICKS - 1);
    assert!(!game.dead_or_away(2), "not before the fuse");
    assert_eq!(game.on_cell((1, 1)), None, "the bomb blinks: no block");
    game.simulate();
    let bob = &game.world_map.players[&2];
    assert!(bob.is_dead(), "Bob is hit");
    assert_eq!(
        bob.death_cause,
        Some(DeathCause::BlownUp),
        "blown up, as the death screen says"
    );
    let ann = &game.world_map.players[&1];
    assert_eq!(
        ann.health, MAX_HEALTH,
        "beside him, out of the arm, Ann is unhurt"
    );
    game.deliver();
    assert_eq!(game.bombs(1), 1, "Ann's back");
    assert_eq!(
        game.bombs(3),
        1,
        "Cid's back with the chain, before its own fuse"
    );
    for cell in [(1, 1), (3, 1), (1, 3)] {
        assert_eq!(game.on_cell(cell), named("fire"), "{cell:?} burns");
    }
    assert!(game.dead_or_away(2), "Bob is blown up");
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
    game.tick(FLAMES);
    for cell in [(1, 1), (3, 1), (1, 3)] {
        assert_eq!(game.on_cell(cell), None, "{cell:?}: the flames are out");
    }
    assert!(game.dead_or_away(2), "Bob watches from the gallery");

    // Cid stands on his own bomb: he is out, and Ann wins with Bob's kill
    game.put(3, on((1, 1)));
    game.drop_bomb(3);
    let results = game.results(&hub, FUSE + 2 * TICKS);
    let (ann, bob, cid) = (line(&results, 1), line(&results, 2), line(&results, 3));
    assert_eq!((ann.placement, ann.won, ann.score), (1, true, 1), "{ann:?}");
    assert_eq!(
        (cid.placement, cid.won, cid.score),
        (2, false, 0),
        "the last out"
    );
    assert_eq!((bob.placement, bob.won, bob.score), (3, false, 0));
    assert_eq!(ann.stats["kills"], 1);
    assert_eq!(cid.stats["kills"], 0, "his own bomb is no kill");
    for id in 1..=3 {
        let body = &game.world_map.players[&id];
        assert!(!body.is_dead(), "{id}: no death screen over the results");
    }
}

/// Alone, the arcade: waves of mobs far from the sapper, killed by its bombs for points; the
/// crates broken hide power-ups, a bomb more among them; the clock ends a round won.
#[test]
fn alone_the_arcade_sends_waves_the_bombs_kill_and_the_crates_hide_power_ups() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    game.ready(&[1]);
    let started = game.now;
    assert_eq!(feet(&game.world_map, 1), on((1, 1)));
    assert!(game.world_map.mobs.is_empty(), "no wave before its time");

    // The first wave comes in, away from Ann's corner
    game.tick(FIRST_WAVE_SECS * TICKS + 1);
    let first = game.world_map.mobs.len();
    assert!(first > 0, "the first wave");
    let cells: Vec<(i32, i32)> = game
        .world_map
        .mobs
        .values()
        .map(|mob| {
            let (x, z) = (mob.position.x.floor() as i32, mob.position.z.floor() as i32);
            (x + SMALL / 2, z + SMALL / 2)
        })
        .collect();
    for &(i, j) in &cells {
        assert!(i + j > 4, "({i}, {j}) far from Ann's corner");
    }

    // Ann bombs each of them from under its feet, and watches from the gallery
    for cell in cells {
        game.put(1, on(cell));
        game.drop_bomb(1);
        game.put(1, GALLERY);
        game.tick(FUSE + FLAMES);
    }
    assert!(game.world_map.mobs.is_empty(), "the wave is cleared");
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
    game.tick(WAVE_BREAK_SECS * TICKS + 1);
    assert!(
        game.world_map.mobs.len() > first,
        "a larger second wave after the break"
    );

    // Ann breaks crates until one leaves a bomb more: she picks it up and holds two
    let crate_block = named("brick_wall");
    let crystal = named("crystal_cluster");
    let red_pad = named("red_concrete");
    let mut found = false;
    for _ in 0..SMALL * 2 {
        let Some(cell) = next_to_a_crate(&game, crate_block) else {
            break;
        };
        game.put(1, on(cell));
        game.drop_bomb(1);
        game.put(1, GALLERY);
        game.tick(FUSE + FLAMES + 1);
        let power_ups: Vec<(i32, i32)> = cells_of()
            .filter(|&cell| game.on_cell(cell) == crystal)
            .collect();
        for cell in power_ups {
            let bomb_more = game.floor(cell) == red_pad;
            let held = game.bombs(1);
            game.put(1, on(cell));
            game.tick(1);
            assert_eq!(game.on_cell(cell), None, "picked up");
            if bomb_more {
                assert_eq!(game.bombs(1), held + 1, "a bomb more in hand");
                found = true;
            }
        }
        if found {
            break;
        }
    }
    assert!(found, "a crate hid a bomb more");

    // The clock runs out with Ann standing: she wins with her points, for her waves cleared
    let left = (started + ARCADE_SECS * TICKS).saturating_sub(game.now);
    game.put(1, GALLERY);
    let results = game.results(&hub, left + TICKS);
    let ann = line(&results, 1);
    assert_eq!((ann.placement, ann.won), (1, true), "{ann:?}");
    assert!(ann.score > 0);
    assert!(ann.stats["waves"].as_i64().unwrap() >= 1, "{ann:?}");
    assert!(ann.stats["crates"].as_i64().unwrap() >= 1, "{ann:?}");
    assert!(ann.stats["power_ups"].as_i64().unwrap() >= 1, "{ann:?}");
}

/// The cells of the small arena.
fn cells_of() -> impl Iterator<Item = (i32, i32)> {
    (1..SMALL - 1).flat_map(|i| (1..SMALL - 1).map(move |j| (i, j)))
}

/// A free cell beside a crate of the small arena, if one is left.
fn next_to_a_crate(game: &Game, crate_block: Option<BlockId>) -> Option<(i32, i32)> {
    cells_of()
        .filter(|&cell| game.on_cell(cell) == crate_block)
        .flat_map(|(i, j)| [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)])
        .find(|&cell| {
            (1..SMALL - 1).contains(&cell.0)
                && (1..SMALL - 1).contains(&cell.1)
                && game.on_cell(cell).is_none()
                && game.world_map.mobs.values().all(|mob| {
                    let (x, z) = column(cell);
                    mob.position.x.floor() as i32 != x || mob.position.z.floor() as i32 != z
                })
        })
}

/// A bomb goes where its sapper aims, as a block would be placed: on a free cell of the arena,
/// never on a pillar, a wall or out of the maze.
#[test]
fn a_bomb_goes_on_the_free_cell_its_sapper_aims_at() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    game.put(1, on((1, 1)));
    let above = |cell, height| {
        let (x, z) = column(cell);
        IVec3::new(x, FLOOR_Y + height, z)
    };

    // The top of a pillar, the top of the outer wall and the gallery take no bomb
    game.aim_bomb(1, above((2, 2), 4));
    game.aim_bomb(1, above((0, 1), 5));
    game.aim_bomb(1, IVec3::new(0, GALLERY_Y + 1, 0));
    assert!(game.bomb_columns().is_empty(), "{:?}", game.bomb_columns());
    assert_eq!(game.bombs(1), 1);

    // The floor two cells along: the bomb is there, not at her feet
    game.aim_bomb(1, above((3, 1), 1));
    assert_eq!(game.bomb_columns(), [column((3, 1))]);
    assert_eq!(game.bombs(1), 0);
    game.put(1, GALLERY);
    game.tick(FUSE + 1);
    assert_eq!(
        game.on_cell((3, 1)),
        named("fire"),
        "it blows where it lies"
    );
    assert_eq!(game.bombs(1), 1);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}

/// A duel to the sudden death: the arena warns of its outer ring, then closes it from the
/// corner on, and crushes the sapper still there; the one in the middle wins.
#[test]
fn the_sudden_death_closes_the_arena_on_the_sapper_left_in_its_corner() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    let started = game.now;
    let middle = (SMALL / 2, SMALL / 2);
    game.put(1, on((1, 1)));
    game.put(2, on(middle));
    let floor = game.floor((1, 1));

    // Just before the sudden death, the corner's floor warns of it
    game.tick((started + SUDDEN_DEATH_SECS * TICKS).saturating_sub(game.now + 2));
    assert_eq!(game.on_cell((1, 1)), None);
    assert!(!game.dead_or_away(1));
    assert_ne!(game.floor((1, 1)), floor, "the warning");
    assert_eq!(game.floor((1, 1)), named("yellow_concrete"));

    // It closes: a wall where Ann stood, Ann crushed, and Bob wins
    let results = game.results(&hub, 3 * TICKS);
    assert_eq!(game.on_cell((1, 1)), named("polished_basalt"), "closed");
    assert_ne!(
        game.on_cell(middle),
        named("polished_basalt"),
        "the middle is spared"
    );
    let (ann, bob) = (line(&results, 1), line(&results, 2));
    assert_eq!((bob.placement, bob.won), (1, true), "{bob:?}");
    assert_eq!((ann.placement, ann.won), (2, false), "{ann:?}");
    assert!(
        !game.world_map.players[&1].is_dead(),
        "Ann watches the results, brought back"
    );
}

/// The game on the bench, as `just bench bombercraft` opens it: a client joins the bench's
/// server alone, starts the arcade, and its right click with the bombs in hand drops one at its
/// feet, which blows there and ends its arcade with a defeat.
#[test]
fn on_the_bench_a_right_click_drops_a_bomb_that_blows_and_loses_the_arcade() {
    let tmp = tempfile::tempdir().unwrap();
    let data = shared::paths::source_assets();
    bombercraft_pack();
    let paths = shared::GameFolderPaths {
        game_folder_path: tmp.path().to_path_buf(),
        assets_folder_path: data,
    };
    let socket = server::acquire_local_ephemeral_udp_socket(std::net::IpAddr::V4(
        std::net::Ipv4Addr::LOCALHOST,
    ))
    .unwrap();
    let addr = socket.local_addr().unwrap();
    server::testing::generation_at_full_priority();
    let config = shared::GameServerConfig {
        world_name: "solo".to_string(),
        is_solo: true,
        solo_host: None,
        saves: None,
        max_render_distance: 2,
        max_players: shared::MAX_PLAYERS,
        new_world: Default::default(),
        auth: Default::default(),
        content: shared::ContentSource::WatchedFiles,
        mods: shared::ModSource::Packs,
    };
    let server =
        thread::spawn(move || server::bench::run(socket, config, paths, "bombercraft").unwrap());
    let mut client = pack_harness::TestClient::join(addr, "ann");
    client.send(shared::messages::ClientToServerMessage::ChatMessage(
        shared::messages::ChatMessageRequest {
            content: "/start".to_string(),
        },
    ));
    // the arcade's bar, once the intro is over
    client.wait_for("the arcade", |message| match message {
        shared::messages::ServerToClientMessage::RoundHud(Some(hud))
            if hud.objective == "bombercraft.hud.arcade" =>
        {
            Some(())
        }
        _ => None,
    });
    // in her corner, the bombs in the first slot
    let (x, z) = column((1, 1));
    let at = IVec3::new(x, FLOOR_Y + 1, z);
    let eye = on((1, 1)) + Vec3::Y * PLAYER_HEIGHT;
    client.right_click(pack_harness::camera(eye, false));
    client.wait_for_world("the flames of the bomb", |world| {
        pack_harness::block_of(world, at) == named("fire")
    });
    // caught on it before the clock, alone: the arcade is lost, not drawn
    let verdict = client.wait_for("the results", |message| match message {
        shared::messages::ServerToClientMessage::RoundResults(Some(results)) => {
            Some(results.verdict)
        }
        _ => None,
    });
    assert_eq!(verdict, shared::messages::RoundVerdict::Defeat);
    client.exit(server);
}
