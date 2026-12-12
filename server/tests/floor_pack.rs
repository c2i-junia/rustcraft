//! Collapse (`games/floor/`, once Breaking Ground), the network pack as a server of the
//! official network runs it (`--network-pack floor --ephemeral --world-type void`): its worldgen
//! lays the three floors of snow in a void world, and its gameplay plays a whole game of three
//! rounds with three players, from the waiting to the way back to the lobby, and a duel, with a
//! hub of the tests. The players stand where a client would have put them; a fall is a drop of
//! their feet. Its mods are built by `just build-mods floor`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::markup::lang_line;
use shared::messages::ServerToClientMessage;
use shared::players::blocks::UsedItem;
use shared::players::effects::EffectKind;
use shared::players::game_mode::{DamageSource, GameMode, MAX_HEALTH};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The folder of the pack, its mods built.
fn floor_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("floor");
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
    uuid::Uuid::from_u128(0xf100 + u128::from(player))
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

/// A server of Collapse reporting to `hub`, the content in `content`, with the chunks of
/// its map.
fn floor_server(content: &Path, hub: &testing::FakeHub) -> (Mods, ServerWorldMap) {
    let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
    let handle = NetworkHandle::new(
        link,
        NetworkInstance::Game("floor".into()),
        Duration::from_millis(20),
    );
    let mut mods = Mods::start_on_network(
        Some(content),
        &[("floor".to_string(), floor_pack())],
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
    for x in -1..=0 {
        for y in 0..=4 {
            for z in -1..=0 {
                let at = IVec3::new(x, y, z);
                world_map
                    .chunks
                    .insert_chunk(at, generator.generate_chunk(at));
            }
        }
    }
    (mods, world_map)
}

/// The players `players` come, spawned over the origin as a void world puts them.
fn come(mods: &mut Mods, world_map: &mut ServerWorldMap, players: &[(u64, &str)]) {
    mods.events(world_map);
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
    mods.events(world_map);
    // players only: the option Bots fills a round by default
    if let Some(&(first, _)) = players.first() {
        mods.run_command("seats off", first, world_map);
    }
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}

/// The clock of a test: ticks the mods `ticks` times, their clock set as the server sets it,
/// and the ghosts as `ghosts_system` does, keeping the messages of their replays.
#[derive(Default)]
struct Clock(u64, Vec<(u64, ServerToClientMessage)>);

impl Clock {
    fn tick(&mut self, ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap) {
        for _ in 0..ticks {
            self.0 += 1;
            mods.set_now(self.0);
            mods.tick(self.0, world_map);
            mods.end_tick();
            let chunks = Some(&mut world_map.chunks);
            self.1
                .extend(world_map.ghosts.tick_world(&world_map.players, chunks));
        }
    }

    /// Ticks the mods until the replay of the round is sent to each of `players` (`client::replay`
    /// draws it from what it received): a window that goes forward, someone shown first. Then
    /// each player saw enough (`/replayed`), and the rest of its passes is skipped. Gives the
    /// ticks it took.
    fn replay(&mut self, players: &[u64], mods: &mut Mods, world_map: &mut ServerWorldMap) -> u64 {
        let mut sent = Vec::new();
        for waited in 0..=20 * 20 {
            for (player, view) in mods.take_replays() {
                if let Some(view) = view {
                    assert!(
                        view.from < view.to && !view.focus.is_empty(),
                        "the replay to {player}: {view:?}"
                    );
                    sent.push(player);
                }
            }
            if players.iter().all(|player| sent.contains(player)) {
                for &player in players {
                    mods.run_command("replayed", player, world_map);
                }
                return waited;
            }
            self.tick(1, mods, world_map);
        }
        panic!("the replay of the round to {players:?}, sent to {sent:?}");
    }

    /// Ticks the mods until `done`, for at most `ticks`.
    fn until(
        &mut self,
        what: &str,
        ticks: u64,
        mods: &mut Mods,
        world_map: &mut ServerWorldMap,
        done: impl Fn(&ServerWorldMap) -> bool,
    ) {
        for _ in 0..ticks {
            if done(world_map) {
                return;
            }
            self.tick(1, mods, world_map);
        }
        assert!(done(world_map), "{what}");
    }

    /// Ticks the mods `ticks` times, the players of 1 and 2 kept at `feet` and in full health
    /// before each tick: they dodge every hazard.
    fn dodge(
        &mut self,
        ticks: u64,
        feet: &[Vec3; 2],
        mods: &mut Mods,
        world_map: &mut ServerWorldMap,
    ) {
        for _ in 0..ticks {
            for (id, feet) in [(1, feet[0]), (2, feet[1])] {
                stand(world_map, id, feet);
                world_map.players.get_mut(&id).unwrap().health = MAX_HEALTH;
            }
            self.tick(1, mods, world_map);
        }
    }
}

/// Whether `player` holds a shovel of the game: diamond, or golden in a round of rocket shovels.
fn has_shovel(world_map: &ServerWorldMap, player: u64) -> bool {
    let shovels = ["diamond_shovel", "golden_shovel"].map(|name| ItemId::from_name(name).unwrap());
    world_map.players[&player]
        .inventory
        .inner
        .values()
        .any(|stack| shovels.contains(&stack.item_id))
}

/// Puts the feet of `player` at `feet`, as its client would have moved it.
fn stand(world_map: &mut ServerWorldMap, player: u64, feet: Vec3) {
    world_map.players.get_mut(&player).unwrap().position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
}

/// The results the hub got, once: (account, placement, won, score).
fn results(
    hub: &testing::FakeHub,
    mods: &mut Mods,
    world_map: &mut ServerWorldMap,
    transfers: &mut PendingTransfers,
) -> Vec<(String, u64, bool, i64)> {
    wait_hub(mods, world_map, transfers, "sent the results", |_| {
        !hub.requests("POST /v1/network/results").is_empty()
    });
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

#[test]
fn a_game_of_collapse_from_the_waiting_to_the_lobby() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);

    // The map: three floors of snow, and the glass box over them, in a void world
    let snow = BlockId::from_name("snow").unwrap();
    let glass = BlockId::from_name("glass").unwrap();
    for y in [50, 38, 26] {
        assert_eq!(block_at(&world_map, IVec3::new(0, y, 0)), Some(snow), "{y}");
        assert_eq!(
            block_at(&world_map, IVec3::new(-14, y, 0)),
            Some(snow),
            "{y}"
        );
        assert_eq!(block_at(&world_map, IVec3::new(0, y + 1, 0)), None);
    }
    assert_eq!(block_at(&world_map, IVec3::new(0, 64, 0)), Some(glass));
    assert_eq!(block_at(&world_map, IVec3::new(0, 20, 0)), None);
    assert_eq!(block_at(&world_map, IVec3::new(-15, 50, -15)), None);

    // The rules of the game
    let mut rules = WorldRules::default();
    mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "mob_spawning", "item_drops", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }

    // Three players come, spawned over the origin as a void world puts them
    come(
        &mut mods,
        &mut world_map,
        &[(1, "ann"), (2, "bob"), (3, "cat")],
    );
    for id in 1..=3 {
        assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
        assert_eq!(
            feet(&world_map, id),
            Vec3::new(0.5, 65.0, 0.5),
            "in the box"
        );
    }

    // The countdown of 20 s and the intro of 5, then the round: each player at its place on the
    // top floor, which is 23 wide for three; 3 s later the go, a shovel in hand
    let mut clock = Clock::default();
    clock.tick(25 * 20 - 1, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1).y, 65.0, "not yet");
    clock.tick(2, &mut mods, &mut world_map);
    assert_eq!(block_at(&world_map, IVec3::new(-11, 50, 0)), Some(snow));
    assert_eq!(
        block_at(&world_map, IVec3::new(-12, 50, 0)),
        None,
        "11 wide"
    );
    for round in 1..=3 {
        let mut starts = Vec::new();
        for id in 1..=3 {
            let at = feet(&world_map, id);
            assert_eq!(at.y, 51.0, "round {round}: {id} on the top floor");
            assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
            let under = IVec3::new(at.x.floor() as i32, 50, at.z.floor() as i32);
            assert_eq!(block_at(&world_map, under), Some(snow), "{id} on snow");
            starts.push(under);
        }
        starts.dedup();
        assert_eq!(starts.len(), 3, "each its own place: {starts:?}");
        clock.tick(3 * 20, &mut mods, &mut world_map);
        for id in 1..=3 {
            assert_eq!(world_map.players[&id].game_mode, GameMode::Survival, "{id}");
            assert!(has_shovel(&world_map, id), "{id} has a shovel");
        }

        // After the first seconds, the snow under a player's feet crumbles
        clock.tick(4 * 20, &mut mods, &mut world_map);
        assert_eq!(block_at(&world_map, starts[0]), Some(snow), "not yet");
        clock.tick(2 * 20, &mut mods, &mut world_map);
        for (id, under) in starts.iter().enumerate() {
            assert_eq!(block_at(&world_map, *under), None, "under {}", id + 1);
        }
        assert_eq!(
            block_at(&world_map, IVec3::new(0, 50, 0)),
            Some(snow),
            "only there"
        );

        // Bob falls below the last floor: out, back in the box
        world_map.players.get_mut(&2).unwrap().position.y = 10.0;
        clock.tick(1, &mut mods, &mut world_map);
        assert_eq!(world_map.players[&2].game_mode, GameMode::Adventure);
        assert_eq!(feet(&world_map, 2), Vec3::new(0.5, 65.0, 0.5));
        assert_eq!(world_map.players[&3].game_mode, GameMode::Survival);

        // Cat dies (the void): out too, and Ann, the last one standing, wins the round
        clock.tick(1, &mut mods, &mut world_map);
        world_map
            .players
            .get_mut(&3)
            .unwrap()
            .hurt(100, DamageSource::Void);
        mods.events(&mut world_map);
        mods.events(&mut world_map);
        clock.tick(1, &mut mods, &mut world_map);
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        for id in 1..=3 {
            assert_eq!(feet(&world_map, id), Vec3::new(0.5, 65.0, 0.5), "{id}");
        }
        assert_eq!(block_at(&world_map, IVec3::new(0, 50, 0)), None, "cleared");
        if round == 3 {
            // the end of the game plays again
            clock.replay(&[1, 2, 3], &mut mods, &mut world_map);
        }
        if round < 3 {
            // the next round, 5 s later
            clock.tick(5 * 20, &mut mods, &mut world_map);
        }
    }
    let mut transfers = PendingTransfers::with_tokens();
    let standings: Vec<(String, u64, bool)> =
        results(&hub, &mut mods, &mut world_map, &mut transfers)
            .into_iter()
            .map(|(account, placement, won, _)| (account, placement, won))
            .collect();
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true),
            (account(3).to_string(), 2, false),
            (account(2).to_string(), 3, false),
        ],
        "the last out first"
    );
    assert_eq!(
        world_map.players[&1].game_mode,
        GameMode::Adventure,
        "the podium"
    );

    // The results for 15 s, then everyone goes back to the lobby
    clock.tick(15 * 20, &mut mods, &mut world_map);
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent everyone to the lobby",
        |transfers| transfers.pending().len() == 3,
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
    assert_eq!(sent, [1, 2, 3]);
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

#[test]
fn two_players_ready_skip_the_countdown() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);
    come(&mut mods, &mut world_map, &[(1, "ann"), (2, "bob")]);
    let mut clock = Clock::default();
    // the countdown of 20 s runs; a second later, both say they are ready
    clock.tick(20, &mut mods, &mut world_map);
    for id in [1, 2] {
        let answer = mods.run_command("start", id, &mut world_map);
        assert_eq!(answer.as_deref(), Some(""), "everyone was told");
    }
    // the round starts 3 s later and its intro of 5, not 19
    clock.tick(8 * 20 - 1, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1).y, 65.0, "not yet");
    clock.tick(2, &mut mods, &mut world_map);
    for id in [1, 2] {
        assert_eq!(feet(&world_map, id).y, 51.0, "{id} on the top floor");
    }
    assert!(mods.take_notices().is_empty(), "the pack still runs");
}

/// A duel of three rounds: a point a second up and 30 for the last one up, so that a narrow
/// loss still counts; each round's modifier, low gravity or rocket shovels; the top floor that
/// falls whole at 30 s, red 5 s before.
#[test]
fn a_duel_of_collapse_counts_the_seconds_up() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);
    come(&mut mods, &mut world_map, &[(1, "ann"), (2, "bob")]);
    let mut clock = Clock::default();
    for id in [1, 2] {
        mods.run_command("start", id, &mut world_map);
    }
    // 3 s and the intro of 5
    clock.tick(8 * 20 + 1, &mut mods, &mut world_map);
    // floors of 17 for two
    let snow = BlockId::from_name("snow").unwrap();
    assert_eq!(block_at(&world_map, IVec3::new(-8, 38, 0)), Some(snow));
    assert_eq!(block_at(&world_map, IVec3::new(-9, 38, 0)), None);
    let golden = ItemId::from_name("golden_shovel").unwrap();
    let mut rockets = 0;
    // round by round, who falls and after how many seconds of the go
    for (round, (faller, secs)) in [(2, 40), (1, 50), (2, 5)].into_iter().enumerate() {
        clock.tick(3 * 20, &mut mods, &mut world_map);
        let starts = [feet(&world_map, 1), feet(&world_map, 2)];
        // the modifier: rocket shovels launch their holder, else low gravity
        let rocket = world_map.players[&1]
            .inventory
            .inner
            .values()
            .any(|stack| stack.item_id == golden);
        if rocket {
            rockets += 1;
            let used = UsedItem {
                item: golden,
                target: None,
                against: None,
            };
            mods.use_item(1, used, &mut world_map);
            assert!(world_map.players[&1].velocity.y > 5.0, "launched");
            world_map.players.get_mut(&1).unwrap().velocity = Vec3::ZERO;
            mods.use_item(1, used, &mut world_map);
            assert_eq!(world_map.players[&1].velocity, Vec3::ZERO, "recharging");
        } else {
            assert!(
                world_map.players[&1].effects.level(EffectKind::JumpBoost) > 0,
                "round {round}: low gravity"
            );
        }
        // the players dodge the hazards where they are, on a floor
        let mut at = starts;
        if secs > 25 {
            clock.dodge(25 * 20 + 1, &at, &mut mods, &mut world_map);
            let top = block_at(&world_map, IVec3::new(0, 50, 0));
            assert_eq!(
                top,
                BlockId::from_name("red_concrete"),
                "the top floor warns"
            );
            clock.dodge(5 * 20, &at, &mut mods, &mut world_map);
            assert_eq!(
                block_at(&world_map, IVec3::new(-8, 50, 0)),
                None,
                "it falls"
            );
            at = at.map(|feet| Vec3::new(feet.x, 39.0, feet.z));
            clock.dodge((secs - 30) * 20 - 1, &at, &mut mods, &mut world_map);
        } else {
            clock.dodge(secs * 20, &at, &mut mods, &mut world_map);
        }
        clock.1.clear();
        world_map.players.get_mut(&faller).unwrap().position.y = 10.0;
        clock.tick(2, &mut mods, &mut world_map);
        assert_eq!(feet(&world_map, 1), Vec3::new(0.5, 65.0, 0.5), "round over");
        if round == 2 {
            // The last fall of the game plays again on the client of each player, the floors
            // as they were: gone from the world, not from what the client received
            clock.replay(&[1, 2], &mut mods, &mut world_map);
            assert_eq!(block_at(&world_map, IVec3::new(-8, 50, 0)), None);
        }
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        if round < 2 {
            clock.tick(5 * 20, &mut mods, &mut world_map);
        }
    }
    assert!(
        (1..=2).contains(&rockets),
        "never twice in a row: {rockets}"
    );
    // Ann: 40 + 30, 50, 5 + 30; Bob: 40, 50 + 30, 5
    let mut transfers = PendingTransfers::with_tokens();
    let standings = results(&hub, &mut mods, &mut world_map, &mut transfers);
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, 155),
            (account(2).to_string(), 2, false, 125),
        ]
    );
}

/// Two players play again: the floors are laid whole again for the next game, which starts on
/// floors for two once its intro is over; each game is reported.
#[test]
fn two_players_play_again_on_the_floors_laid_again() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);
    let snow = BlockId::from_name("snow").unwrap();
    come(&mut mods, &mut world_map, &[(1, "ann"), (2, "bob")]);
    let mut clock = Clock::default();
    for id in [1, 2] {
        mods.run_command("start", id, &mut world_map);
    }
    clock.tick(8 * 20 + 1, &mut mods, &mut world_map);
    // three rounds, each lost by Bob at the go
    for round in 0..3 {
        clock.tick(3 * 20, &mut mods, &mut world_map);
        world_map.players.get_mut(&2).unwrap().position.y = 10.0;
        clock.tick(2, &mut mods, &mut world_map);
        if round < 2 {
            clock.tick(5 * 20, &mut mods, &mut world_map);
        }
    }
    let mut transfers = PendingTransfers::with_tokens();
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent the results",
        |_| hub.requests("POST /v1/network/results").len() == 1,
    );
    assert_eq!(block_at(&world_map, IVec3::new(0, 50, 0)), None, "cleared");
    clock.tick(20, &mut mods, &mut world_map);
    for id in [1, 2] {
        let chosen = mods.run_command("again", id, &mut world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    clock.tick(1, &mut mods, &mut world_map);
    // the floors as the worldgen laid them, the widest
    for y in [50, 38, 26] {
        for x in -14..=14 {
            let cell = IVec3::new(x, y, 0);
            assert_eq!(block_at(&world_map, cell), Some(snow), "{cell}");
        }
    }
    for id in [1, 2] {
        assert_eq!(
            feet(&world_map, id),
            Vec3::new(0.5, 65.0, 0.5),
            "in the box"
        );
    }
    // ready again, they play on: the countdown of 3 s, the intro, the floors for two
    clock.tick(8 * 20 + 1, &mut mods, &mut world_map);
    for id in [1, 2] {
        assert_eq!(feet(&world_map, id).y, 51.0, "{id} on the top floor");
    }
    assert_eq!(block_at(&world_map, IVec3::new(-9, 50, 0)), None, "17 wide");
    // the go: a shovel again; only the first game was reported so far, Ann first
    clock.tick(3 * 20, &mut mods, &mut world_map);
    assert!(has_shovel(&world_map, 1));
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    let results: Vec<serde_json::Value> = bodies(&hub, "POST /v1/network/results")
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["results"][0]["account"], account(1).to_string());
    assert_eq!(results[0]["results"][0]["score"], 90, "3 rounds of 30");
}

/// Whether a wall of the sweeping walls stands over the top floor, on the line of z of each
/// player.
fn walls_up(world_map: &ServerWorldMap) -> bool {
    let walls = ["orange_concrete", "light_blue_concrete"].map(BlockId::from_name);
    (-14..=14).any(|x| {
        (-14..=14)
            .any(|z| (51..=53).any(|y| walls.contains(&block_at(world_map, IVec3::new(x, y, z)))))
    })
}

/// Two friends choose a best of 3 of Collapse with the sweeping walls in every round: each of
/// the three rounds of each game sweeps walls, Ann wins the first game, the second begins by
/// itself after short results, its intro first, and once Ann takes it too the series is over:
/// each game reported, then the way back to the lobby.
#[test]
fn a_best_of_3_of_collapse_with_walls_only() {
    let content = content();
    let hub = hub();
    let (mut mods, mut world_map) = floor_server(content.path(), &hub);
    come(&mut mods, &mut world_map, &[(1, "ann"), (2, "bob")]);
    let mut clock = Clock::default();
    for (id, line) in [(1, "option match bo3"), (2, "option hazards walls")] {
        let answer = mods.run_command(line, id, &mut world_map);
        assert_eq!(answer.as_deref(), Some(""), "everyone was told");
    }
    let refused = mods.run_command("option hazards fog", 1, &mut world_map);
    assert_eq!(
        refused.as_deref(),
        Some(
            lang_line(
                "minigame.command.one_of",
                &["hazards", "mixed, colours, walls, embers"]
            )
            .as_str()
        )
    );
    for id in [1, 2] {
        mods.run_command("start", id, &mut world_map);
    }
    // 3 s and the intro of 5
    clock.tick(8 * 20 + 1, &mut mods, &mut world_map);
    let locked = mods.run_command("option match", 1, &mut world_map);
    assert_eq!(
        locked.as_deref(),
        Some(lang_line("minigame.command.rules_set", &[]).as_str())
    );
    let mut transfers = PendingTransfers::with_tokens();
    for game in 1..=2 {
        for id in [1, 2] {
            assert_eq!(
                feet(&world_map, id).y,
                51.0,
                "game {game}: {id} on the top floor"
            );
        }
        // three rounds, each with its walls, each lost by Bob
        for round in 0..3 {
            clock.tick(3 * 20, &mut mods, &mut world_map);
            let at = [feet(&world_map, 1), feet(&world_map, 2)];
            clock.dodge(5 * 20 + 2 * 20, &at, &mut mods, &mut world_map);
            assert!(walls_up(&world_map), "game {game}, round {round}: walls");
            world_map.players.get_mut(&2).unwrap().position.y = 10.0;
            clock.tick(2, &mut mods, &mut world_map);
            if round < 2 {
                clock.tick(5 * 20, &mut mods, &mut world_map);
            } else {
                // the last fall of the game plays again
                clock.replay(&[1, 2], &mut mods, &mut world_map);
            }
        }
        wait_hub(
            &mut mods,
            &mut world_map,
            &mut transfers,
            "sent the results of the game",
            |_| hub.requests("POST /v1/network/results").len() == game,
        );
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        if game == 1 {
            // no Play again between two games of a series
            let again = mods.run_command("again", 2, &mut world_map);
            assert_eq!(
                again.as_deref(),
                Some(lang_line("minigame.command.series", &[]).as_str())
            );
            // the turn about the winner, the results, then the intro of the next game
            assert_eq!(feet(&world_map, 1), Vec3::new(0.5, 65.0, 0.5), "in the box");
            clock.until("the next game", 30 * 20, &mut mods, &mut world_map, |w| {
                feet(w, 1).y == 51.0
            });
        }
    }
    // the series won: the full results, then everyone back to the lobby
    clock.tick(20, &mut mods, &mut world_map);
    assert!(hub.requests("POST /v1/network/lobby").is_empty());
    clock.tick(15 * 20, &mut mods, &mut world_map);
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent both to the lobby",
        |_| hub.requests("POST /v1/network/lobby").len() == 2,
    );
    let results: Vec<serde_json::Value> = bodies(&hub, "POST /v1/network/results")
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    for (round, game) in results.iter().enumerate() {
        // each game a round of its own for the hub
        assert_eq!(game["round"].as_u64().unwrap_or(0), round as u64);
        assert_eq!(game["results"][0]["account"], account(1).to_string());
        assert_eq!(game["results"][0]["won"], true);
    }
}
