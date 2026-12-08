//! The Descent (`data/network/descent/`), the network pack as a server of the official network
//! runs it (`--network-pack descent --ephemeral --world-type void`): its gameplay lays its saved
//! maps (the camp and the five levels under it) in a void world and plays runs with a hub of the
//! tests. The players stand where their moves would have taken them, as a client's moves put
//! them; a guardian is beaten by its damage, as the blows of a player would leave it, and a
//! player dies by its health. Its mod is built by `just build-mods descent`.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::SavedMap;
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockId, ChunkMap, ItemId, MobKind, WorldGenSettings, WorldPreset, WorldRules,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 17;

/// The map of `common`, as the test reads it: the camp's spawn, the lowest corner of each
/// level, and the places of a room from that corner.
const CAMP_SPAWN: Vec3 = Vec3::new(0.5, 97.0, 5.5);
const ENTRY: IVec3 = IVec3::new(10, 1, 33);
const BOSS: IVec3 = IVec3::new(10, 1, 7);
const CAIRN: Vec3 = Vec3::new(19.0, 1.0, 21.5);
/// A cell of the brazier (away from its fire), of the rope and of the well.
const BRAZIER: IVec3 = IVec3::new(14, 1, 20);
const ROPE: IVec3 = IVec3::new(3, 1, 3);
const WELL: IVec3 = IVec3::new(17, 1, 3);
/// Where a revived player stands up, and a cell past the threshold.
const REVIVED: IVec3 = IVec3::new(15, 1, 24);
const PAST_THRESHOLD: IVec3 = IVec3::new(10, 1, 12);
/// The first level's relics and embers, and the second's first relic.
const RELICS_1: [IVec3; 4] = [
    IVec3::new(3, 2, 28),
    IVec3::new(17, 1, 30),
    IVec3::new(8, 1, 18),
    IVec3::new(11, 1, 24),
];
const EMBER_1: IVec3 = IVec3::new(2, 1, 18);

fn room(level: i32) -> IVec3 {
    IVec3::new(-10, 80 - 16 * level, -18)
}

/// The cell `local` of the room of `level`, in the world.
fn cell(level: i32, local: IVec3) -> IVec3 {
    room(level) + local
}

/// Feet standing in the middle of the cell `local` of the room of `level`.
fn on(level: i32, local: IVec3) -> Vec3 {
    cell(level, local).as_vec3() + Vec3::new(0.5, 0.0, 0.5)
}

fn descent_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/descent");
    assert!(
        dir.join("gameplay.wasm").is_file(),
        "{} is not built: run just build-mods descent",
        dir.join("gameplay.wasm").display()
    );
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
    uuid::Uuid::from_u128(0xde5c + u128::from(player))
}

/// A saved map of the pack, read apart from the mod.
fn saved(name: &str) -> SavedMap {
    let path = descent_pack().join(format!("maps/{name}.ron"));
    let text = std::fs::read_to_string(&path).unwrap();
    SavedMap::parse(&text).unwrap_or_else(|err| panic!("{name}: {err}"))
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
            NetworkInstance::Game("descent".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("descent".to_string(), descent_pack())],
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
        // the chunks of the camp and of the five levels, all under the origin
        let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::default(),
            ..Default::default()
        };
        for x in -1..=0 {
            for y in 1..=6 {
                for z in -2..=1 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        // the first call of the mod lays the maps it placed when it started
        mods.events(&mut world_map);
        for &(id, name) in players {
            let player = Player::new(
                id,
                name.into(),
                CAMP_SPAWN + Vec3::Y * 0.9,
                Default::default(),
            );
            world_map.players.insert(id, player);
            world_map.accounts.insert(id, account(id));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
        // players only: the option Bots fills a round by default
        if let Some(&(first, _)) = players.first() {
            mods.run_command("option bots off", first, &mut world_map);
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
            self.mods.events(&mut self.world_map);
            self.mods.end_tick();
        }
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// Everyone says it is ready: the run starts 3 s later, after the intro of 5. Those who
    /// played again are ready already.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(8 * 20 + 2);
    }

    fn id(&self, at: IVec3) -> Option<BlockId> {
        self.world_map.chunks.get_block(at).map(|block| block.id)
    }

    fn feet(&self, player: u64) -> Vec3 {
        self.world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
    }

    /// `player` is where its moves took it, for `ticks` ticks.
    fn stand(&mut self, player: u64, feet: Vec3, ticks: u64) {
        let found = self.world_map.players.get_mut(&player).unwrap();
        found.position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
        self.tick(ticks);
    }

    /// `player` dies, as by a blow.
    fn die(&mut self, player: u64) {
        self.world_map.players.get_mut(&player).unwrap().health = 0;
        self.world_map.mod_events.push(ModEvent::Died {
            player,
            killer: None,
        });
        self.tick(2);
    }

    fn count(&self, kind: MobKind) -> usize {
        self.world_map
            .mobs
            .values()
            .filter(|mob| mob.kind == kind)
            .count()
    }

    /// The guardian `kind` falls to the blows of the cordée.
    fn beat(&mut self, kind: MobKind) {
        let guardian = self
            .world_map
            .mobs
            .values_mut()
            .find(|mob| mob.kind == kind)
            .expect("the guardian is there");
        guardian.damage = guardian.max_health();
        self.tick(1);
    }

    fn holds(&self, player: u64, item: ItemId) -> bool {
        self.world_map.players[&player]
            .inventory
            .inner
            .values()
            .any(|stack| stack.item_id == item)
    }

    /// The results the hub got, once: (account, placement, won, score, stats) of each player.
    fn results(
        &mut self,
        hub: &testing::FakeHub,
    ) -> Vec<(String, u64, bool, i64, serde_json::Value)> {
        self.tick(2);
        let mut transfers = PendingTransfers::with_tokens();
        let start = Instant::now();
        while hub.requests("POST /v1/network/results").is_empty() {
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            assert!(start.elapsed() < WAIT_TIMEOUT, "the run ends");
            thread::sleep(Duration::from_millis(10));
        }
        let [request] = &hub.requests("POST /v1/network/results")[..] else {
            panic!("the results once");
        };
        let body = request
            .split_once("\r\n\r\n")
            .or_else(|| request.split_once("\n\n"))
            .map_or("", |(_, body)| body);
        let results: serde_json::Value = serde_json::from_str(body).unwrap();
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
                    result["stats"].clone(),
                )
            })
            .collect()
    }
}

#[test]
fn a_cordee_of_two_beats_a_guardian_revives_a_partner_and_climbs_back_with_the_loot() {
    let content = content();
    let hub = hub();
    let named = |name| BlockId::from_name(name);
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // every map of the pack reads against the content, and the camp and the levels stand in
    // the world as saved
    for (name, at) in [
        ("camp", IVec3::new(-7, 96, -7)),
        ("level1", room(0)),
        ("level2", room(1)),
        ("level5", room(4)),
    ] {
        let map = saved(name);
        for x in 0..map.size.x {
            for y in 0..map.size.y {
                for z in 0..map.size.z {
                    let local = IVec3::new(x, y, z);
                    let here = game.id(at + local);
                    assert_eq!(here, map.cell(local).map(|b| b.id), "{name} at {local}");
                }
            }
        }
    }
    for name in ["level3", "level4"] {
        assert!(saved(name).blocks() > 0);
    }
    assert_eq!(saved("level1").marks["enter"], ENTRY);
    assert_eq!(saved("level1").marks["boss"], BOSS);
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for (rule, value) in [
        ("pvp", false),
        ("mob_spawning", false),
        ("item_drops", false),
    ] {
        assert_eq!(rules.get(rule), Some(value), "{rule}");
    }
    // Every move, made for the descent
    assert_eq!(rules.forbidden_moves(), Default::default());
    for id in [1, 2] {
        assert_eq!(game.feet(id), CAMP_SPAWN, "{id} waits on the camp");
    }

    // Both ready: down to the first level's entry, armed, its hall's Stumplings coming
    game.ready(&[1, 2]);
    for id in [1, 2] {
        assert_eq!(game.feet(id), on(0, ENTRY), "{id} at the entry");
        assert!(game.holds(id, ItemId::IronSword), "{id} has its sword");
    }
    assert_eq!(game.count(MobKind::Stumpling), 3, "two, and one for Bob");

    // Ann gathers two relics and an ember heart: they leave the hall
    for at in [RELICS_1[2], RELICS_1[3], EMBER_1] {
        assert!(game.id(cell(0, at)).is_some(), "a pickup at {at}");
        game.stand(1, on(0, at), 1);
        assert_eq!(game.id(cell(0, at)), None, "taken at {at}");
    }
    assert_eq!(
        game.id(cell(0, RELICS_1[0])),
        named("crystal_cluster"),
        "the others stay"
    );

    // Bob falls: he waits in the cairn, with nothing in hand
    game.stand(2, on(0, ENTRY), 1);
    game.die(2);
    let cairn = room(0).as_vec3() + CAIRN;
    assert_eq!(game.feet(2), cairn, "Bob in the cairn");
    assert!(!game.world_map.players[&2].is_dead());
    assert!(!game.holds(2, ItemId::IronSword));
    // Ann on the brazier for 3 s brings him back, for half the loot (1 of 2)
    game.stand(1, on(0, BRAZIER), 2 * 20);
    assert_eq!(game.feet(2), cairn, "not yet");
    game.tick(25);
    assert_eq!(game.feet(2), on(0, REVIVED), "Bob back on his feet");
    assert!(game.holds(2, ItemId::IronSword), "and armed again");

    // Ann crosses the threshold: the Hollow King wakes, with a Stumpling for Bob
    let stumplings = game.count(MobKind::Stumpling);
    game.stand(1, on(0, PAST_THRESHOLD), 2);
    assert_eq!(game.count(MobKind::HollowKing), 1, "the guardian");
    let king = game
        .world_map
        .mobs
        .values()
        .find(|mob| mob.kind == MobKind::HollowKing)
        .unwrap();
    assert!(king.position.distance(on(0, BOSS)) < 2.0, "at its mark");
    assert_eq!(game.count(MobKind::Stumpling), stumplings + 1, "its escort");

    // the rope does nothing while it stands; beaten, its escort and the hall's mobs go
    game.stand(1, on(0, ROPE), 1);
    game.stand(2, on(0, ROPE), 4 * 20);
    assert!(
        hub.requests("POST /v1/network/results").is_empty(),
        "no climb yet"
    );
    game.beat(MobKind::HollowKing);
    assert_eq!(game.count(MobKind::Stumpling), 0, "the level is quiet");

    // both on the rope for 3 s: back up to the camp with the loot (2 relics, 1 of them paid
    // for Bob, and the hoard of 2)
    game.tick(3 * 20 + 2);
    for id in [1, 2] {
        assert_eq!(game.feet(id), CAMP_SPAWN, "{id} back on the camp");
    }
    let results = game.results(&hub);
    let ann = (account(1).to_string(), 1, true, 3);
    let bob = (account(2).to_string(), 1, true, 3);
    assert_eq!(
        results
            .iter()
            .map(|(a, p, w, s, _)| (a.clone(), *p, *w, *s))
            .collect::<Vec<_>>(),
        [ann, bob]
    );
    assert_eq!(
        results[0].4,
        serde_json::json!({"guardians": 1, "depth": 1, "banked": 3, "revives": 1})
    );
    assert_eq!(
        results[1].4,
        serde_json::json!({"guardians": 1, "depth": 1, "banked": 3, "revives": 0})
    );

    // both play again: the relics are back, and the level stands as saved
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    for at in [RELICS_1[2], RELICS_1[3], EMBER_1] {
        assert!(game.id(cell(0, at)).is_some(), "back at {at}");
    }
    // playing again is being ready: a new run after the intro and the countdown
    game.ready(&[]);
    assert_eq!(game.feet(1), on(0, ENTRY), "a new run");
    assert_eq!(
        game.count(MobKind::HollowKing),
        0,
        "the last run's guardian is gone"
    );
}

#[test]
fn alone_down_the_well_to_the_second_level_until_the_ember_goes_out() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")]);
    game.ready(&[1]);
    assert_eq!(game.feet(1), on(0, ENTRY));
    assert_eq!(game.count(MobKind::Stumpling), 2, "two alone");
    assert!(
        !game.world_map.players[&1].effects.is_empty(),
        "alone, she strikes harder"
    );

    // the threshold, the Hollow King alone, and the well
    game.stand(1, on(0, PAST_THRESHOLD), 2);
    assert_eq!(game.count(MobKind::Stumpling), 2, "no escort alone");
    game.beat(MobKind::HollowKing);
    game.stand(1, on(0, WELL), 3 * 20 + 2);
    assert_eq!(game.feet(1), on(1, ENTRY), "down at the second level");
    assert_eq!(game.count(MobKind::Shardling), 2, "its Shardlings");

    // the ember burns out (240 s and 30 for the guardian, less what went by): the run is lost,
    // its loot with it
    let start = game.now;
    while hub.requests("POST /v1/network/results").is_empty() && game.now - start < 300 * 20 {
        game.tick(20);
    }
    assert!(game.now - start > 200 * 20, "it burnt a while");
    assert_eq!(game.feet(1), CAMP_SPAWN, "back on the camp");
    let results = game.results(&hub);
    assert_eq!(results.len(), 1);
    let (_, placement, won, score, stats) = &results[0];
    assert_eq!((*placement, *won, *score), (1, false, 0), "the loot lost");
    assert_eq!(
        *stats,
        serde_json::json!({"guardians": 1, "depth": 2, "banked": 0, "revives": 0})
    );
}

#[test]
fn the_last_one_standing_falling_loses_the_run() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);
    game.die(1);
    assert_eq!(
        game.feet(1),
        room(0).as_vec3() + CAIRN,
        "Ann waits in the cairn"
    );
    assert!(hub.requests("POST /v1/network/results").is_empty());
    game.die(2);
    for id in [1, 2] {
        assert_eq!(game.feet(id), CAMP_SPAWN, "{id} back on the camp");
    }
    let results = game.results(&hub);
    assert!(results
        .iter()
        .all(|(_, placement, won, score, _)| (*placement, *won, *score) == (1, false, 0)));
}
