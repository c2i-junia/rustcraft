//! The Skyway (`data/network/skyway/`), the network pack as a server of the official network runs
//! it (`--network-pack skyway --ephemeral --world-type void`): its worldgen lays the waiting box
//! and the start in a void world, its gameplay places the four modules of the month's course
//! (saved maps) and plays a round with two players and a hub of the tests. An operator's
//! `/skyway <course>` lays another course while the players wait, so that the tests know theirs.
//! One runs the course checkpoint by checkpoint (teleported from zone to zone, no move replayed),
//! gets the kit of each checkpoint, falls and comes back to its last checkpoint with that kit, its
//! flaps and stamina whole, and finishes; the other stops at the start, and the round ends at its
//! time limit; the finisher's run goes to the hub as a ghost of the Skyway's own course. A second
//! round lays two courses in turn, the second with another module in every section, the first
//! taken out of the world, and its zipline strung; the course forced stays the next round, until
//! `/skyway month`. Its mods are built by `just build-mods skyway`.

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
use shared::players::accessories::{passive_slots, ACTIVE_SLOT, BACK_SLOT, PASSIVE_SLOT_START};
use shared::players::game_mode::GameMode;
use shared::players::inventory::OFFHAND_SLOT;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::zipline::Zipline;
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 11;

/// A course of `common` as the test reads it (`Course::of_layout`).
struct Course {
    /// Its number, which names its ghosts.
    layout: usize,
    /// The feet on the start, the three checkpoints and the finish, each module laid against the
    /// checkpoint before it.
    points: [Vec3; 5],
    /// The height under which a runner whose last checkpoint is each one fell.
    falls: [f32; 5],
    /// A cell of the key features of its modules, and their block.
    features: &'static [(i32, i32, i32, &'static str)],
    /// The posts of the islets' zipline, top first.
    zipline: [IVec3; 2],
}

/// The first course: piste-hurdles, cheminee-flue, iles-swings, vol-spire.
const COURSE_00: Course = Course {
    layout: 0,
    points: [
        Vec3::new(10.5, 65.0, 0.5),
        Vec3::new(61.5, 65.0, 0.5),
        Vec3::new(82.5, 95.0, 0.5),
        Vec3::new(152.5, 95.0, 0.5),
        Vec3::new(198.5, 99.0, 0.5),
    ],
    falls: [60.0, 60.0, 80.0, 90.0, 90.0],
    features: &[
        // a wall to mantle, and the expert line's
        (33, 65, 0, "lime_wool"),
        (16, 65, 4, "purple_concrete"),
        // the chimney and the ice
        (71, 68, 0, "basalt"),
        (77, 77, 0, "ice"),
        // an anchor, lit, and a mushroom
        (97, 101, 0, "iron_block"),
        (97, 101, -1, "hanging_lantern"),
        (97, 101, 1, "hanging_lantern"),
        (110, 86, 0, "bounce_mushroom_cap"),
        // the brazier, and the edge of a ring lying under the glide
        (177, 96, 2, "campfire"),
        (166, 105, 0, "ember_heart"),
    ],
    zipline: [IVec3::new(117, 105, 0), IVec3::new(150, 97, 0)],
};

/// The last course, another module in every section: piste-chute, cheminee-steps,
/// iles-archipelago, vol-canyon.
const COURSE_80: Course = Course {
    layout: 80,
    points: [
        Vec3::new(10.5, 65.0, 0.5),
        Vec3::new(61.5, 67.0, 0.5),
        Vec3::new(87.5, 97.0, 0.5),
        Vec3::new(176.5, 97.0, 0.5),
        Vec3::new(236.5, 99.0, 0.5),
    ],
    falls: [60.0, 62.0, 82.0, 92.0, 92.0],
    features: &[
        // the chute's slabs, the chimney and the ice
        (38, 70, 4, "hewn_stone_slab"),
        (71, 70, 0, "basalt"),
        (74, 75, 0, "ice"),
        // the anchors of both lines, and the mushroom
        (100, 102, 0, "iron_block"),
        (124, 102, 4, "iron_block"),
        (124, 102, 5, "hanging_lantern"),
        (134, 88, 0, "bounce_mushroom_cap"),
        // the brazier, and the edge of a ring lying under the glide
        (208, 98, 1, "campfire"),
        (198, 106, 0, "ember_heart"),
    ],
    zipline: [IVec3::new(141, 107, 0), IVec3::new(174, 99, 0)],
};

/// The feet of a player in the box at the spawn, where the players wait and those out watch.
const BOX: Vec3 = Vec3::new(0.5, 65.0, 0.5);
/// The longest a round lasts (`common::TIME_LIMIT_SECS`).
const TIME_LIMIT_SECS: u64 = 4 * 60;

/// The folder of the pack, its mods built.
fn skyway_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/skyway");
    for file in ["gameplay.wasm", "worldgen.wasm"] {
        assert!(
            dir.join(file).is_file(),
            "{} is not built: run just build-mods skyway",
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
    uuid::Uuid::from_u128(0x5c7a + u128::from(player))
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

/// The block under `feet`.
fn under(feet: Vec3) -> IVec3 {
    IVec3::new(
        feet.x.floor() as i32,
        feet.y as i32 - 1,
        feet.z.floor() as i32,
    )
}

struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    now: u64,
    /// The ticks since the round started.
    elapsed: u64,
}

impl Game {
    /// A server of The Skyway reporting to `hub`, the chunks of the box and of the courses loaded
    /// (the modules of the month's laid in them by the first call of the mod), with `players`
    /// come into the box at the spawn and waiting, and `course` laid by an operator's `/skyway`.
    fn start(
        content: &Path,
        hub: &testing::FakeHub,
        players: &[(u64, &str)],
        course: &Course,
    ) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("skyway".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("skyway".to_string(), skyway_pack())],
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
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::default(),
            ..Default::default()
        };
        // the chunks of the box and of the course, from the start to the finish
        let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
        let bottom = generator.underground().bottom();
        let worldgen = mods
            .worldgen(generator.terrain().clone(), SEED, bottom, Vec::new())
            .expect("the worldgen of the pack");
        let generator = Arc::new(generator.with_mods(worldgen));
        for x in -1..=15 {
            for y in 3..=7 {
                for z in -1..=0 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        // the first call of the mod lays the modules it placed when it started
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
        assert!(mods.take_notices().is_empty(), "the pack still runs");
        for &(id, _) in players {
            assert_eq!(world_map.players[&id].game_mode, GameMode::Adventure);
            assert_eq!(feet(&world_map, id), BOX, "in the box");
        }
        let mut game = Game {
            mods,
            world_map,
            now: 0,
            elapsed: 0,
        };
        game.lay(course);
        game
    }

    /// An operator's `/skyway <course>`, while the players wait: the course laid.
    fn lay(&mut self, course: &Course) {
        let answer = self.command(&format!("skyway {}", course.layout));
        let name = format!("skyway-{:02}", course.layout);
        assert!(
            answer.starts_with(&lang_line("skyway.command.course_now", &[&name])),
            "{answer}"
        );
        assert_eq!(
            self.command("skyway"),
            answer.replace("skyway.command.course_now", "skyway.command.course")
        );
    }

    /// The answer of the mod's command `line`, run by an operator.
    fn command(&mut self, line: &str) -> String {
        let answer = self
            .mods
            .run_command(line, 1, &mut self.world_map)
            .expect("the pack's command");
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
        answer
    }

    /// The countdown of 20 s and the intro of 5: the round starts.
    fn begin(&mut self) {
        self.tick(25 * 20, 1);
        self.elapsed = 0;
    }

    /// `ticks` ticks of the server, each `step` ticks of its clock after the last.
    fn tick(&mut self, ticks: u64, step: u64) {
        for _ in 0..ticks {
            self.now += step;
            self.mods.tick(self.now, &mut self.world_map);
            // the recordings of the ghosts, as `ghosts_system` takes them
            self.world_map.ghosts.tick(&self.world_map.players);
            self.elapsed += step;
        }
        assert!(self.mods.take_notices().is_empty(), "the pack still runs");
    }

    /// Puts the feet of `player` at `feet`, as if it moved there, for a tick.
    fn put(&mut self, player: u64, feet: Vec3) {
        let found = self.world_map.players.get_mut(&player).unwrap();
        found.position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
        self.tick(1, 1);
    }

    fn block(&self, at: IVec3) -> Option<BlockId> {
        self.world_map.chunks.get_block(at).map(|block| block.id)
    }

    fn feet(&self, player: u64) -> Vec3 {
        feet(&self.world_map, player)
    }

    /// The item in the inventory slot `slot` of `player`.
    fn slot(&self, player: u64, slot: u32) -> Option<ItemId> {
        let inventory = &self.world_map.players[&player].inventory;
        inventory.inner.get(&slot).map(|stack| stack.item_id)
    }

    /// What `player` carries beside the accessories of the body (`body`): its inventory's
    /// items, its off hand and its passive slots, its active slot and its back. Its accessory
    /// slots are locked, lent by the game.
    fn kit(&self, player: u64) -> (Vec<ItemId>, Option<ItemId>, Option<ItemId>) {
        let found = &self.world_map.players[&player];
        assert!(found.inventory.accessories_locked(), "lent, locked");
        let carried = (0..36)
            .chain([OFFHAND_SLOT])
            .chain(passive_slots())
            .filter_map(|slot| found.inventory.inner.get(&slot))
            .map(|stack| stack.item_id)
            .filter(|item| !BODY.contains(item))
            .collect();
        (
            carried,
            self.slot(player, ACTIVE_SLOT),
            self.slot(player, BACK_SLOT),
        )
    }

    /// The accessories of the body `player` wears in its passive slots, in their order.
    fn body(&self, player: u64) -> Vec<ItemId> {
        let inventory = &self.world_map.players[&player].inventory;
        passive_slots()
            .filter_map(|slot| inventory.inner.get(&slot))
            .map(|stack| stack.item_id)
            .filter(|item| BODY.contains(item))
            .collect()
    }
}

/// The accessories of the body the Skyway lends (`common::body`), in their order.
const BODY: [ItemId; 4] = [
    ItemId::GripGloves,
    ItemId::SlideGreaves,
    ItemId::CramponSoles,
    ItemId::KneePads,
];

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

/// Checks the map of `course` in the world: the glass box, the gold start, the light blue
/// checkpoints and the gold finish, the key features of its modules, and its zipline's posts.
fn check_map(game: &Game, course: &Course) {
    let id = |name: &str| BlockId::from_name(name).unwrap();
    let points = &course.points;
    assert_eq!(game.block(IVec3::new(0, 64, 0)), Some(id("glass")));
    assert_eq!(game.block(under(points[0])), Some(id("gold_block")));
    for feet in &points[1..4] {
        assert_eq!(
            game.block(under(*feet)),
            Some(id("light_blue_wool")),
            "{feet}"
        );
    }
    assert_eq!(game.block(under(points[4])), Some(id("gold_block")));
    for &(x, y, z, name) in course.features {
        assert_eq!(game.block(IVec3::new(x, y, z)), Some(id(name)), "{name}");
    }
    for post in course.zipline {
        assert_eq!(game.block(post), Some(id("zipline_post")));
    }
}

/// A point under the fall line of the section after the checkpoint `index` of `course`, along
/// the way.
fn fallen(course: &Course, index: usize) -> Vec3 {
    let [from, to] = [course.points[index], course.points[(index + 1).min(4)]];
    Vec3::new((from.x + to.x) / 2.0, course.falls[index] - 5.0, 0.5)
}

#[test]
fn a_round_of_the_skyway_with_its_kit_from_the_start_to_the_finish() {
    let content = content();
    let hub = hub();
    let course = &COURSE_00;
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")], course);
    game.begin();
    let id = |name: &str| BlockId::from_name(name).unwrap();
    let points = &course.points;

    // The map of the course, with the key feature of each module
    check_map(&game, course);

    // The rules: The Maze's, every move on but the ether runes
    let mut rules = WorldRules::default();
    game.mods.sync_rules(&mut rules);
    for rule in [
        "pvp",
        "hunger",
        "mob_spawning",
        "item_drops",
        "fall_damage",
        "blinking",
    ] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }
    for rule in [
        "sliding",
        "mantling",
        "wall_kicking",
        "gliding",
        "flapping",
        "grappling",
        "ziplining",
        "bouncing",
        "climbing",
    ] {
        assert_eq!(rules.get(rule), Some(true), "{rule}");
    }

    // The round: both on the start, in adventure, with nothing
    let (axe, grapple, wings) = (ItemId::IceAxe, ItemId::ChainGrapple, ItemId::Elytra);
    for player in 1..=2 {
        assert_eq!(
            game.world_map.players[&player].game_mode,
            GameMode::Adventure
        );
        let at = game.feet(player);
        assert_eq!(game.block(under(at)), Some(id("gold_block")), "{at}");
        assert_eq!(game.world_map.mod_spawns.get(&player), Some(&points[0]));
        assert_eq!(game.kit(player), (vec![], None, None));
        assert_eq!(game.body(player), BODY, "the four of the body, lent");
    }

    // the islets' zipline is strung once its posts are loaded
    game.tick(20, 1);
    let zipline = Zipline::new(course.zipline[0], course.zipline[1]);
    assert!(game.world_map.chunks.ziplines().contains(&zipline));

    // Ann falls off before the first checkpoint: back on the start, still with nothing
    game.put(1, fallen(course, 0));
    assert_eq!(game.feet(1), points[0], "back on the start");
    assert_eq!(game.kit(1), (vec![], None, None));

    // The first checkpoint: the ice axes, worn in a passive slot, in place of the knee pads
    game.put(1, points[1]);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[1]));
    assert_eq!(game.kit(1), (vec![axe], None, None));
    assert_eq!(game.body(1), BODY[..3]);
    assert_eq!(game.slot(1, PASSIVE_SLOT_START), Some(axe));

    // She loses her axes, spends her stamina and her flaps, and falls: back on the first
    // checkpoint, with the axes, her stamina full and her flaps whole
    {
        let ann = game.world_map.players.get_mut(&1).unwrap();
        ann.inventory.inner.remove(&PASSIVE_SLOT_START);
        ann.footwork.climb_spent_ms = 9000;
        ann.footwork.flaps = 2;
    }
    game.put(1, fallen(course, 1));
    assert_eq!(game.feet(1), points[1], "back on the first checkpoint");
    assert_eq!(game.kit(1), (vec![axe], None, None));
    let footwork = &game.world_map.players[&1].footwork;
    assert_eq!((footwork.climb_spent_ms, footwork.flaps), (0, 0));

    // Bob, still at the start, picks up a grapple another threw: taken back at once
    game.world_map
        .players
        .get_mut(&2)
        .unwrap()
        .inventory
        .add_item_to_inventory(shared::world::ItemStack {
            item_id: grapple,
            item_type: grapple.get_default_type(),
            nb: 1,
        });
    game.tick(1, 1);
    assert_eq!(game.kit(2), (vec![], None, None));

    // The second checkpoint: the grapple, in the active slot, beside the axes
    game.tick(20, 1);
    game.put(1, points[2]);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[2]));
    assert_eq!(game.kit(1), (vec![axe], Some(grapple), None));

    // The third: the Ember Wings, on the back
    game.tick(20, 1);
    game.put(1, points[3]);
    assert_eq!(game.kit(1), (vec![axe], Some(grapple), Some(wings)));
    // a fall from Le Grand Vol takes her back there, with the wings
    game.put(1, fallen(course, 3));
    assert_eq!(game.feet(1), points[3], "back on the third checkpoint");
    assert_eq!(game.kit(1), (vec![axe], Some(grapple), Some(wings)));

    // The finish: she keeps her kit
    game.tick(20, 1);
    game.put(1, points[4]);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[4]));
    assert_eq!(game.kit(1), (vec![axe], Some(grapple), Some(wings)));
    let finish_ms = game.elapsed * 50;
    // her run goes to the hub as a ghost of the Skyway's course, never The Maze's
    let mut transfers = PendingTransfers::with_tokens();
    let saved = format!("PUT /v1/network/ghosts/skyway-00/{}", account(1));
    let start = Instant::now();
    while hub.requests(&saved).is_empty() {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        assert!(start.elapsed() < WAIT_TIMEOUT, "never sent the ghost");
        thread::sleep(Duration::from_millis(10));
    }
    let [upload] = &bodies(&hub, &saved)[..] else {
        panic!("the ghost once");
    };
    let upload: rustcraft_protocol::api::GhostUpload = serde_json::from_str(upload).unwrap();
    assert_eq!(upload.time_ms, finish_ms);
    for player in 1..=2 {
        let asked = format!("GET /v1/network/ghosts/skyway-00/{}", account(player));
        assert_eq!(hub.requests(&asked).len(), 1, "{asked}");
    }
    assert!(
        hub.requests("POST /v1/network/results").is_empty(),
        "Bob still runs"
    );

    // The time is up after 4 minutes: the round ends, its results sent once
    game.tick(TIME_LIMIT_SECS * 20 / 200, 200);
    let start = Instant::now();
    while hub.requests("POST /v1/network/results").is_empty() {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        assert!(start.elapsed() < WAIT_TIMEOUT, "never sent the results");
        thread::sleep(Duration::from_millis(10));
    }
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    let standings: Vec<(String, u64, bool, Option<u64>, i64)> = results["results"]
        .as_array()
        .expect("a list of results")
        .iter()
        .map(|result| {
            (
                result["account"].as_str().unwrap().to_string(),
                result["placement"].as_u64().unwrap(),
                result["won"].as_bool().unwrap(),
                result["time_ms"].as_u64(),
                result["score"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true, Some(finish_ms), 4),
            (account(2).to_string(), 2, false, None, 0),
        ],
        "the finisher first, with her time and her checkpoints"
    );

    // The results for 15 s, then everyone goes back to the lobby; no second report
    game.tick(15 * 20, 1);
    let start = Instant::now();
    loop {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        if transfers.pending().len() == 2 {
            break;
        }
        assert!(
            start.elapsed() < WAIT_TIMEOUT,
            "never sent everyone to the lobby"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let mut sent: Vec<u64> = transfers
        .pending()
        .iter()
        .map(|transfer| {
            assert_eq!(transfer.address, "203.0.113.7:25000");
            transfer.client
        })
        .collect();
    sent.sort();
    assert_eq!(sent, [1, 2]);
    assert_eq!(hub.requests("POST /v1/network/results").len(), 1, "once");
}

#[test]
fn another_course_lays_other_modules_with_their_zipline_and_the_same_kit() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")], &COURSE_00);
    // A first round on the first course, its zipline strung, which Ann runs to the finish
    game.begin();
    game.tick(20, 1);
    let first = Zipline::new(COURSE_00.zipline[0], COURSE_00.zipline[1]);
    assert!(game.world_map.chunks.ziplines().contains(&first));
    assert_eq!(
        game.command("skyway 80"),
        lang_line("skyway.command.between_rounds", &[])
    );
    for feet in &COURSE_00.points[1..] {
        game.tick(20, 1);
        game.put(1, *feet);
    }
    // she plays again: the players wait for the next round
    game.tick(20, 1);
    assert_eq!(game.command("again"), "");
    game.tick(20, 1);

    // The operator lays the last course, another module in every section: the first one goes
    // (the server cuts its cable with its posts) and the new one is laid
    let course = &COURSE_80;
    game.lay(course);
    assert!(game
        .command("skyway 81")
        .starts_with(&lang_line("minigame.command.usage", &["/skyway"])));
    check_map(&game, course);
    // the features of the first course the last one leaves empty
    for &(x, y, z, name) in &COURSE_00.features[3..] {
        let at = IVec3::new(x, y, z);
        assert_eq!(game.block(at), None, "the first course's {name} at {at}");
    }
    for post in COURSE_00.zipline {
        assert_eq!(game.block(post), None, "the first course's post at {post}");
    }

    // The second round: the new course's zipline strung, the course kept until the next one
    game.begin();
    game.tick(20, 1);
    let second = Zipline::new(course.zipline[0], course.zipline[1]);
    assert!(game.world_map.chunks.ziplines().contains(&second));
    assert!(game
        .command("skyway")
        .starts_with(&lang_line("skyway.command.course", &["skyway-80"])));
    let points = &course.points;
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[0]));

    // the kit of each checkpoint, given again by a fall into each section
    let (axe, grapple, wings) = (ItemId::IceAxe, ItemId::ChainGrapple, ItemId::Elytra);
    let kits = [
        (vec![], None, None),
        (vec![axe], None, None),
        (vec![axe], Some(grapple), None),
        (vec![axe], Some(grapple), Some(wings)),
    ];
    for (index, kit) in kits.into_iter().enumerate() {
        if index > 0 {
            game.tick(20, 1);
            game.put(1, points[index]);
            assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[index]));
        }
        assert_eq!(game.kit(1), kit, "{index}");
        game.put(1, fallen(course, index));
        assert_eq!(game.feet(1), points[index], "back on {index}");
        assert_eq!(game.kit(1), kit, "{index}");
    }
    // the finish: a ghost of this course
    game.tick(20, 1);
    game.put(1, points[4]);
    let mut transfers = PendingTransfers::with_tokens();
    let saved = format!("PUT /v1/network/ghosts/skyway-80/{}", account(1));
    let start = Instant::now();
    while hub.requests(&saved).is_empty() {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        assert!(start.elapsed() < WAIT_TIMEOUT, "never sent the ghost");
        thread::sleep(Duration::from_millis(10));
    }

    // A course an operator forced stays round after round, the month's not laid in its place
    game.tick(20, 1);
    assert_eq!(game.command("again"), "");
    game.tick(20, 1);
    game.begin();
    game.tick(20, 1);
    assert!(game
        .command("skyway")
        .starts_with(&lang_line("skyway.command.course", &["skyway-80"])));
    game.put(1, points[4]);
    game.tick(20, 1);
    assert_eq!(game.command("again"), "");
    game.tick(20, 1);
    // `/skyway month` lays the month's again, which the next rounds keep to
    let month = game.command("skyway month");
    assert!(
        month.starts_with(&lang_line("skyway.command.course_now", &["skyway-"])),
        "{month}"
    );
    game.begin();
    game.tick(20, 1);
    assert_eq!(
        game.command("skyway"),
        month.replace("skyway.command.course_now", "skyway.command.course")
    );
}
