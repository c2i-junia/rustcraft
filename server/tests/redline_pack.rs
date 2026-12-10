//! La Ligne Rouge (`games/redline/`), the network pack as a server of the official network runs
//! it: its worldgen lays a lane of each circuit a player in a void world, and its gameplay plays a
//! round on the first circuit, with a hub of the tests. Alone, a runner finds its checkpoint shut
//! until the targets before it are down, strikes them (a blow, an arrow, running into one), each
//! kill giving its moves back, opens the red gate, falls and finds its section's targets up
//! again, and finishes only with every target down, its run kept as a ghost. Three runners have
//! a lane each, their targets their own, and the first gate shuts the last one out. Its mods are
//! built by `just build-mods redline`.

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
use shared::messages::{LangText, RoundVerdict};
use shared::players::accessories::ACTIVE_SLOT;
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockId, ChunkMap, ItemId, MobKind, WorldGenSettings, WorldPreset, WorldRules,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/how-to/run-the-tests.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The feet of a player in the box at the spawn, where the players wait and those out watch.
const BOX: Vec3 = Vec3::new(0.5, 65.0, 0.5);

fn redline_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("redline");
    testing::assert_built(&dir);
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

/// The hub of the test: every phase taken, the results credited, a lobby for everyone, every
/// ghost kept and none to load.
fn hub() -> testing::FakeHub {
    testing::FakeHub::start(|route| match route {
        _ if route.starts_with("PUT /v1/network/ghosts/") => {
            (200, r#"{"best":true,"record":true}"#.into())
        }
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
    uuid::Uuid::from_u128(0xd000 + u128::from(player))
}

fn block(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap()
}

/// The bodies of the requests of `route` the hub got.
fn bodies(hub: &testing::FakeHub, route: &str) -> Vec<String> {
    hub.requests(route)
        .iter()
        .map(|request| {
            request
                .split_once("\r\n\r\n")
                .or_else(|| request.split_once("\n\n"))
                .map_or("", |(_, body)| body)
                .to_string()
        })
        .collect()
}

/// A lane as the world shows it, read from its blocks along its middle row: its checkpoints
/// (the gold start, the light blue pads, the gold finish), each as the feet of a runner on its
/// middle, and the columns of its red gates.
struct Lane {
    z: i32,
    pads: Vec<Vec3>,
    gates: Vec<(i32, i32)>,
}

/// The server of a round, its clock, and the players.
struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
}

impl Game {
    /// A server of La Ligne Rouge reporting to `hub`, with `players` come into the box, its
    /// round started after the countdown and the intro.
    fn start(content: &Path, hub: &testing::FakeHub, players: &[(u64, &str)]) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("redline".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("redline".to_string(), redline_pack())],
            Some(handle),
            // a loaded machine, not the pack, makes a tick or the average of a few slow: the
            // budgets are not what these tests check
            ModLimits {
                tick_ms: 2000,
                average_ms: 2000.0,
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
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::default(),
            ..Default::default()
        };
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
        mods.run_command("seats off", players[0].0, &mut world_map);
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        for &(id, _) in players {
            assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
            assert_eq!(feet(&world_map, id), BOX, "in the box");
        }
        let mut game = Game {
            mods,
            world_map,
            now: 0,
        };
        // the countdown and the intro, until the round takes the players to their starts
        let mut waited = 0;
        while game
            .world_map
            .mod_spawns
            .get(&players[0].0)
            .is_none_or(|at| *at == BOX)
        {
            game.tick(1);
            waited += 1;
            assert!(waited < 60 * 20, "the round never started");
        }
        assert!(game.mods.take_notices().is_empty(), "the round started");
        game
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
            self.world_map.ghosts.tick(&self.world_map.players);
            // the end of the server's tick: the events of the mods (`events_system`), and the
            // budget of the tick closed
            self.mods.events(&mut self.world_map);
            self.mods.end_tick();
        }
    }

    /// Lays the chunks of the lane whose start is `start`, as the worldgen makes them, and reads
    /// it back.
    fn lay_lane(&mut self, start: Vec3) -> Lane {
        let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
        let bottom = generator.underground().bottom();
        let worldgen = self
            .mods
            .worldgen(generator.terrain().clone(), SEED, bottom, Vec::new())
            .expect("the worldgen of the pack");
        let generator = Arc::new(generator.with_mods(worldgen));
        let z = start.z.floor() as i32;
        for cx in 0..=20 {
            for cy in 3..=5 {
                for cz in (z - 8).div_euclid(16)..=(z + 8).div_euclid(16) {
                    let at = IVec3::new(cx, cy, cz);
                    if !self.world_map.chunks.is_chunk_loaded(at) {
                        self.world_map
                            .chunks
                            .insert_chunk(at, generator.generate_chunk(at));
                    }
                }
            }
        }
        // the checkpoints and the gates, along the middle row
        let (gold, pad, gate) = (
            block("gold_block"),
            block("light_blue_wool"),
            block("red_stained_glass"),
        );
        let mut runs: Vec<(i32, i32, i32)> = Vec::new();
        let mut gates = Vec::new();
        for x in 0..21 * 16 {
            for y in 48..96 {
                let here = self.block_at(IVec3::new(x, y, z));
                if here == Some(gold) || here == Some(pad) {
                    match runs.last_mut() {
                        Some(run) if run.1 == x - 1 && run.2 == y => run.1 = x,
                        _ => runs.push((x, x, y)),
                    }
                }
                if here == Some(gate) && gates.last().is_none_or(|&(gx, _)| gx != x) {
                    gates.push((x, y));
                }
            }
        }
        let pads = runs
            .iter()
            .map(|&(x0, x1, y)| {
                Vec3::new((x0 + x1 + 1) as f32 / 2.0, (y + 1) as f32, z as f32 + 0.5)
            })
            .collect();
        Lane { z, pads, gates }
    }

    fn block_at(&self, pos: IVec3) -> Option<BlockId> {
        self.world_map.chunks.get_block(pos).map(|block| block.id)
    }

    /// The targets standing in the lane `lane`, west to east: their ids and their feet.
    fn targets(&self, lane: &Lane) -> Vec<(u128, Vec3)> {
        let kind = MobKind::named("redline_target").expect("the targets' kind");
        let mut targets: Vec<(u128, Vec3)> = self
            .world_map
            .mobs
            .iter()
            .filter(|(_, mob)| mob.kind == kind && (mob.position.z - lane.z as f32).abs() < 8.0)
            .map(|(&id, mob)| (id, mob.position - Vec3::Y * mob.height / 2.0))
            .collect();
        targets.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        targets
    }

    /// The targets of `lane` before the gate `gate`.
    fn section(&self, lane: &Lane, gate: usize) -> Vec<(u128, Vec3)> {
        let x = lane.gates[gate].0 as f32;
        let before = if gate == 0 {
            f32::MIN
        } else {
            lane.gates[gate - 1].0 as f32
        };
        self.targets(lane)
            .into_iter()
            .filter(|(_, at)| at.x < x && at.x > before)
            .collect()
    }

    /// A blow, or an arrow, on the target `id`: its health down.
    fn hit(&mut self, id: u128) {
        self.world_map.mobs.get_mut(&id).unwrap().damage = 1;
    }

    fn put(&mut self, player: u64, at: Vec3) {
        self.world_map.players.get_mut(&player).unwrap().position =
            at + Vec3::Y * PLAYER_HEIGHT / 2.0;
    }

    /// Whether the gate `gate` of `lane` is shut: its middle pane is there.
    fn shut(&self, lane: &Lane, gate: usize) -> bool {
        let (x, y) = lane.gates[gate];
        self.block_at(IVec3::new(x, y, lane.z)) == Some(block("red_stained_glass"))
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
}

fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

/// Hands the answers of the hub to the mods until `done`.
fn wait_hub(game: &mut Game, what: &str, done: impl Fn() -> bool) {
    let mut transfers = PendingTransfers::with_tokens();
    let start = Instant::now();
    loop {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        if done() {
            return;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "never {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Spends the moves a kill gives back: the air jump, the air dash, the dash's cooldown.
fn spend_moves(game: &mut Game, player: u64) {
    let footwork = &mut game.world_map.players.get_mut(&player).unwrap().footwork;
    footwork.air_jumps = 1;
    footwork.air_dashed = true;
    footwork.bracer_cooldown_ms = 900;
}

fn moves_back(game: &Game, player: u64) -> bool {
    let footwork = &game.world_map.players[&player].footwork;
    footwork.air_jumps == 0 && !footwork.air_dashed && footwork.bracer_cooldown_ms == 0
}

#[test]
fn a_run_of_the_red_line_strikes_every_target_to_the_finish() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    let start = game.world_map.mod_spawns[&1];
    let lane = game.lay_lane(start);
    assert_eq!(lane.pads.first(), Some(&start), "the start, gold");
    assert!(lane.pads.len() >= 3 && lane.gates.len() + 1 == lane.pads.len());
    assert!(
        (0..lane.gates.len()).all(|gate| game.shut(&lane, gate)),
        "the gates shut"
    );
    assert_eq!(
        game.block_at(IVec3::new(0, 64, 0)),
        Some(block("glass")),
        "the box"
    );

    // The rules: no blows between players, no hunger, no harm from a fall; the moves on
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "mob_spawning", "fall_damage"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }
    for rule in ["sliding", "mantling", "wall_kicking"] {
        assert_eq!(rules.get(rule), Some(true), "{rule}");
    }
    // the kit: a blade and a bow in hand, the accessories of the moves lent and locked, the
    // dash in the active slot
    let inventory = &game.world_map.players[&1].inventory;
    let held: Vec<ItemId> = inventory
        .inner
        .values()
        .map(|stack| stack.item_id)
        .collect();
    for item in ["dagger", "bow", "arrow", "gust_anklet", "dash_bracer"] {
        let item = ItemId::from_name(item).unwrap();
        assert!(held.contains(&item), "{item:?} in {held:?}");
    }
    assert!(inventory.accessories_locked(), "lent, locked");
    assert_eq!(
        inventory.inner.get(&ACTIVE_SLOT).map(|stack| stack.item_id),
        ItemId::from_name("dash_bracer")
    );

    // The targets come up once their chunks are there, pinned in the air
    game.tick(2);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
    let first = game.section(&lane, 0);
    assert!(first.len() >= 2, "targets before the first gate: {first:?}");
    for (id, _) in &first {
        assert!(game.world_map.mobs[id].pinned);
    }

    // The first checkpoint does not count while its section's targets stand
    game.put(1, lane.pads[1]);
    game.tick(1);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&start), "shut");
    game.put(1, start);
    game.tick(1);

    // A blow strikes one down: gone, and the moves given back at once
    let (blown, _) = first[0];
    spend_moves(&mut game, 1);
    game.hit(blown);
    game.tick(1);
    assert!(!game.world_map.mobs.contains_key(&blown), "struck down");
    assert!(moves_back(&game, 1), "the moves back");
    assert!(game.shut(&lane, 0), "one target still stands");

    // Running into one strikes it down too
    let (run_into, at) = first[1];
    spend_moves(&mut game, 1);
    game.put(1, at - Vec3::X);
    game.tick(1);
    game.put(1, at + Vec3::X);
    game.tick(1);
    assert!(!game.world_map.mobs.contains_key(&run_into), "run into");
    assert!(moves_back(&game, 1));

    // The rest of the section: the red line opens, and the checkpoint counts
    for (id, _) in &first[2..] {
        game.hit(*id);
        game.tick(1);
    }
    game.tick(1);
    assert!(!game.shut(&lane, 0), "the gate open");
    game.put(1, lane.pads[1]);
    game.tick(1);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&lane.pads[1]));

    // A target of the next section down, then a fall: back on the checkpoint, the target up
    // again, the gate behind still open
    let second = game.section(&lane, 1);
    let standing = second.len();
    game.hit(second[0].0);
    game.tick(1);
    assert_eq!(game.section(&lane, 1).len(), standing - 1);
    game.put(1, lane.pads[1] + Vec3::new(10.0, -30.0, 0.0));
    game.tick(3);
    assert_eq!(
        feet(&game.world_map, 1),
        lane.pads[1],
        "back on the checkpoint"
    );
    assert_eq!(game.section(&lane, 1).len(), standing, "up again");
    assert!(!game.shut(&lane, 0));

    // The finish does not count with targets standing
    let finish = *lane.pads.last().unwrap();
    game.put(1, finish);
    game.tick(1);
    assert!(game.world_map.ghosts.is_recording(1), "still running");
    game.put(1, lane.pads[1]);
    game.tick(1);

    // Every section struck down, checkpoint after checkpoint, to the finish
    for gate in 1..lane.gates.len() {
        for (id, _) in game.section(&lane, gate) {
            game.hit(id);
            game.tick(1);
        }
        game.tick(1);
        assert!(!game.shut(&lane, gate), "gate {gate} open");
        game.put(1, lane.pads[gate + 1]);
        game.tick(1);
        assert_eq!(
            game.world_map.mod_spawns.get(&1),
            Some(&lane.pads[gate + 1]),
            "checkpoint {}",
            gate + 1
        );
    }
    assert!(game.targets(&lane).is_empty(), "every target down");
    let notices = game.mods.take_notices();
    assert!(notices.is_empty(), "the pack still runs: {notices:?}");

    // The run goes to the hub as a ghost of the circuit, and the results with its time
    let saved = format!("PUT /v1/network/ghosts/redline-ligne/{}", account(1));
    wait_hub(&mut game, "sent the ghost", || {
        !hub.requests(&saved).is_empty()
    });
    game.tick(2);
    wait_hub(&mut game, "sent the results", || {
        !hub.requests("POST /v1/network/results").is_empty()
    });
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    let ann = &results["results"][0];
    assert_eq!(
        ann["account"].as_str(),
        Some(account(1).to_string().as_str())
    );
    assert_eq!(ann["won"].as_bool(), Some(true));
    assert!(ann["time_ms"].as_u64().is_some(), "her time");
    // alone, a finish with a medal is a victory
    assert_eq!(game.verdict(1), Some(RoundVerdict::Victory));

    // Play again: the title of the finish and the bar over the hotbar go with the round, which
    // would stay their few seconds over the waiting room and the next intro
    let told_ann = |told: Vec<(u64, LangText)>| -> Vec<LangText> {
        told.into_iter()
            .filter(|(to, _)| *to == 1)
            .map(|(_, text)| text)
            .collect()
    };
    let ended = told_ann(game.mods.take_told());
    assert!(
        ended.iter().any(|text| !text.key.is_empty()),
        "the finish told: {ended:?}"
    );
    let chosen = game.mods.run_command("again", 1, &mut game.world_map);
    assert_eq!(chosen.as_deref(), Some(""));
    game.tick(1);
    let again = told_ann(game.mods.take_told());
    // an empty line over the hotbar, then an empty title and the empty line under it
    assert!(
        again
            .windows(3)
            .any(|taken| taken.iter().all(|text| text.key.is_empty())),
        "the bar and the title taken away: {again:?}"
    );
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}

#[test]
fn three_runners_race_in_lanes_of_their_own_and_the_first_gate_shuts_the_last_out() {
    let content = content();
    let hub = hub();
    let players = [(1, "ann"), (2, "bob"), (3, "cid")];
    let mut game = Game::start(content.path(), &hub, &players);
    let lanes: Vec<Lane> = players
        .iter()
        .map(|&(id, _)| {
            let start = game.world_map.mod_spawns[&id];
            game.lay_lane(start)
        })
        .collect();
    // a lane each, apart
    let mut zs: Vec<i32> = lanes.iter().map(|lane| lane.z).collect();
    zs.dedup();
    assert_eq!(zs.len(), players.len(), "a lane each");
    game.tick(2);
    // each lane its own targets, as many
    let counts: HashMap<i32, usize> = lanes
        .iter()
        .map(|lane| (lane.z, game.targets(lane).len()))
        .collect();
    assert!(counts
        .values()
        .all(|&count| count > 0 && count == counts[&lanes[0].z]));

    // Ann clears her first section: her gate opens, the others' stay shut
    for (id, _) in game.section(&lanes[0], 0) {
        game.hit(id);
        game.tick(1);
    }
    game.tick(1);
    assert!(!game.shut(&lanes[0], 0));
    assert!(
        game.shut(&lanes[1], 0) && game.shut(&lanes[2], 0),
        "her kills only"
    );
    assert_eq!(
        game.section(&lanes[1], 0).len(),
        game.section(&lanes[2], 0).len()
    );
    // her kills count for nobody else: Bob on his first checkpoint, shut
    game.put(2, lanes[1].pads[1]);
    game.tick(1);
    assert_ne!(game.world_map.mod_spawns.get(&2), Some(&lanes[1].pads[1]));

    // Ann passes the first gate, then Bob, his section cleared: Cid is out, back in the box
    game.put(1, lanes[0].pads[1]);
    game.tick(1);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&lanes[0].pads[1]));
    for (id, _) in game.section(&lanes[1], 0) {
        game.hit(id);
        game.tick(1);
    }
    game.tick(1);
    game.put(2, lanes[1].pads[1]);
    game.tick(2);
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
    assert_eq!(game.world_map.mod_spawns.get(&2), Some(&lanes[1].pads[1]));
    assert_eq!(feet(&game.world_map, 3), BOX, "Cid out, in the box");
}

#[test]
fn alone_a_run_the_clock_ends_short_of_the_finish_is_a_defeat_not_a_draw() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    let start = game.world_map.mod_spawns[&1];
    let lane = game.lay_lane(start);
    game.tick(2);
    // a target down, and no further: the clock runs out on the start
    let (first, _) = game.section(&lane, 0)[0];
    game.hit(first);
    game.tick(1);
    let mut verdict = None;
    let mut waited = 0;
    while verdict.is_none() {
        game.tick(20);
        verdict = game.verdict(1);
        waited += 1;
        assert!(waited < 15 * 60, "the round never ended");
    }
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
    assert_eq!(verdict, Some(RoundVerdict::Defeat));
    wait_hub(&mut game, "sent the results", || {
        !hub.requests("POST /v1/network/results").is_empty()
    });
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    assert_eq!(results["results"][0]["won"].as_bool(), Some(false));
}
