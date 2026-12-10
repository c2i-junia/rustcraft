//! The Skyway (`games/skyway/`), the network pack as a server of the official network runs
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
use server::{PendingTransfers, SavedMap, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::markup::lang_line;
use shared::players::accessories::{passive_slots, ACTIVE_SLOT, BACK_SLOT, PASSIVE_SLOT_START};
use shared::players::game_mode::GameMode;
use shared::players::inventory::OFFHAND_SLOT;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::zipline::Zipline;
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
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
        Vec3::new(173.5, 95.0, 0.5),
        Vec3::new(219.5, 99.0, 0.5),
    ],
    falls: [60.0, 60.0, 80.0, 90.0, 90.0],
    features: &[
        // a wall to mantle, and the expert line's
        (33, 65, 0, "lime_wool"),
        (16, 65, 4, "purple_concrete"),
        // the chimney and the ice
        (71, 68, 0, "basalt"),
        (77, 77, 0, "ice"),
        // an anchor, lit, and the expert line's mushroom
        (97, 101, 0, "iron_block"),
        (97, 101, -1, "hanging_lantern"),
        (97, 101, 1, "hanging_lantern"),
        (89, 87, 4, "bounce_mushroom_cap"),
        // the brazier, and the edge of a ring lying under the glide
        (197, 96, 0, "campfire"),
        (187, 105, 0, "ember_heart"),
    ],
    zipline: [IVec3::new(138, 105, 0), IVec3::new(171, 97, 0)],
};

/// The last course, another module in every section: piste-chute, cheminee-steps,
/// iles-archipelago, vol-canyon.
const COURSE_80: Course = Course {
    layout: 80,
    points: [
        Vec3::new(10.5, 65.0, 0.5),
        Vec3::new(61.5, 67.0, 0.5),
        Vec3::new(87.5, 97.0, 0.5),
        Vec3::new(177.5, 97.0, 0.5),
        Vec3::new(237.5, 99.0, 0.5),
    ],
    falls: [60.0, 62.0, 82.0, 92.0, 92.0],
    features: &[
        // the chute's slabs, the chimney and the ice
        (38, 70, 4, "hewn_stone_slab"),
        (71, 70, 0, "basalt"),
        (74, 75, 0, "ice"),
        // the anchors of both lines, and the mushroom
        (101, 103, 0, "iron_block"),
        (101, 104, 4, "iron_block"),
        (101, 104, 5, "hanging_lantern"),
        (134, 88, 0, "bounce_mushroom_cap"),
        // the brazier, and the edge of a ring lying under the glide
        (208, 98, -1, "campfire"),
        (199, 106, 0, "ember_heart"),
    ],
    zipline: [IVec3::new(142, 107, 0), IVec3::new(175, 99, 0)],
};

/// The feet of a player in the box at the spawn, where the players wait and those out watch.
const BOX: Vec3 = Vec3::new(0.5, 65.0, 0.5);
/// The longest a round lasts (`common::TIME_LIMIT_SECS`).
const TIME_LIMIT_SECS: u64 = 10 * 60;

/// The folder of the pack, its mods built.
fn skyway_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("skyway");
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
        // and those of the advanced route, beside it
        let route = advanced();
        let [low, high] = [route.low, route.high].map(|at| at.div_euclid(IVec3::splat(16)));
        for x in low.x..=high.x {
            for y in low.y..=high.y {
                for z in low.z..=high.z {
                    let at = IVec3::new(x, y, z);
                    if !world_map.chunks.is_chunk_loaded(at) {
                        world_map
                            .chunks
                            .insert_chunk(at, generator.generate_chunk(at));
                    }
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

    /// Everything `player` carries, sorted: its inventory, its off hand and every accessory slot.
    fn lent(&self, player: u64) -> Vec<ItemId> {
        let inventory = &self.world_map.players[&player].inventory;
        assert!(inventory.accessories_locked(), "lent, locked");
        let mut items: Vec<ItemId> = (0..36)
            .chain([OFFHAND_SLOT, ACTIVE_SLOT, BACK_SLOT])
            .chain(passive_slots())
            .filter_map(|slot| inventory.inner.get(&slot))
            .map(|stack| stack.item_id)
            .collect();
        items.sort();
        items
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

/// The feet on the first rest of the module `name` laid past a checkpoint whose feet are
/// `checkpoint`: its `start` mark is against the pad, two blocks from its middle.
fn rest_after(checkpoint: Vec3, name: &str) -> Vec3 {
    let path = skyway_pack().join("maps").join(format!("{name}.ron"));
    let map = SavedMap::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    checkpoint + Vec3::X * 2.0 + (map.marks["rest_1"] - map.marks["start"]).as_vec3()
}

/// A point under the fall line of the section after the checkpoint `index` of `course`, along
/// the way.
fn fallen(course: &Course, index: usize) -> Vec3 {
    let [from, to] = [course.points[index], course.points[(index + 1).min(4)]];
    Vec3::new((from.x + to.x) / 2.0, course.falls[index] - 5.0, 0.5)
}

/// The advanced route as the test reads it from the pack (`maps/adv-*.ron`, `runs/adv-*.ron`),
/// its stages laid one after the other from its gold start as `common::lay` lays them.
struct Advanced {
    /// The feet on the start, on each checkpoint and on the finish.
    points: Vec<Vec3>,
    /// The height under which a runner whose last checkpoint is each one fell.
    falls: Vec<f32>,
    /// What each stage lends: the `kit` of its runs.
    kits: Vec<Vec<ItemId>>,
    /// The lowest and the highest cells of the route.
    low: IVec3,
    high: IVec3,
}

/// The gold start of the advanced route (`common::ADVANCED_START`) and its half width.
const ADVANCED_START: IVec3 = IVec3::new(10, 64, -24);
const START_HALF: i32 = 2;
/// How far under its module a runner's feet go before it fell (`common::FALL_MARGIN`).
const FALL_MARGIN: i32 = 4;

fn advanced() -> Advanced {
    #[derive(serde::Deserialize)]
    struct Runs {
        kit: Vec<String>,
    }
    let pack = skyway_pack();
    let mut names: Vec<String> = std::fs::read_dir(pack.join("maps"))
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|file| Some(file.strip_suffix(".ron")?.to_string()))
        .filter(|name| name.starts_with("adv-"))
        .collect();
    names.sort();
    assert!(names.len() >= 12, "{names:?}");
    let feet = |at: IVec3| Vec3::new(at.x as f32 + 0.5, at.y as f32, at.z as f32 + 0.5);
    let (mut centre, mut half) = (ADVANCED_START, START_HALF);
    let mut route = Advanced {
        points: vec![feet(ADVANCED_START + IVec3::Y)],
        falls: Vec::new(),
        kits: Vec::new(),
        low: ADVANCED_START - IVec3::splat(START_HALF),
        high: ADVANCED_START + IVec3::splat(START_HALF),
    };
    for name in &names {
        let text = std::fs::read_to_string(pack.join("maps").join(format!("{name}.ron"))).unwrap();
        let map = SavedMap::parse(&text).unwrap_or_else(|err| panic!("{name}: {err}"));
        let start = map.marks["start"];
        let corner = IVec3::new(
            centre.x + half + 1 - start.x,
            centre.y + 1 - start.y,
            centre.z - start.z,
        );
        route
            .falls
            .push((corner.y.min(centre.y) - FALL_MARGIN) as f32);
        let checkpoint = corner + map.marks["checkpoint"];
        route.points.push(feet(checkpoint));
        (centre, half) = (checkpoint - IVec3::Y, 1);
        route.low = route.low.min(corner);
        route.high = route.high.max(corner + map.size);
        let runs = std::fs::read_to_string(pack.join("runs").join(format!("{name}.ron"))).unwrap();
        let runs: Runs = ron::from_str(&format!("#![enable(implicit_some)]\n{runs}"))
            .unwrap_or_else(|err| panic!("{name}: {err}"));
        let mut kit: Vec<ItemId> = runs
            .kit
            .iter()
            .map(|piece| {
                shared::content::content()
                    .item_named(piece)
                    .unwrap_or_else(|| panic!("no item {piece}"))
            })
            .collect();
        kit.sort();
        route.kits.push(kit);
    }
    route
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

    // A rest half way to the second checkpoint: a fall takes her back there, with the same kit
    // and no checkpoint more; going back over the checkpoint changes nothing
    let rest = rest_after(points[1], "cheminee-0");
    game.put(1, rest);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&rest));
    game.put(1, points[1]);
    game.put(1, fallen(course, 1));
    assert_eq!(game.feet(1), rest, "back on the rest");
    assert_eq!(game.kit(1), (vec![axe], None, None));
    // Bob, who has not reached the first checkpoint, gets nothing from that rest
    game.put(2, rest);
    assert_eq!(game.world_map.mod_spawns.get(&2), Some(&points[0]));
    game.put(2, points[0]);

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
    game.put(1, fallen(course, 2));
    assert_eq!(game.feet(1), points[2], "the rest before it is forgotten");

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

    // The time is up: the round ends, its results sent once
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

#[test]
fn the_advanced_route_chosen_in_the_waiting_room_lends_each_stage_its_own_gear() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann")], &COURSE_00);
    let route = advanced();
    let id = |name: &str| BlockId::from_name(name).unwrap();
    let finish = route.points.len() - 1;
    // Ann chooses the advanced route while she waits
    let answer = game
        .mods
        .run_command("option route advanced", 1, &mut game.world_map);
    assert_eq!(answer.as_deref(), Some(""), "everyone was told");
    let refused = game
        .mods
        .run_command("option route expert", 1, &mut game.world_map);
    assert_eq!(
        refused.as_deref(),
        Some(lang_line("minigame.command.one_of", &["route", "classic, advanced"]).as_str())
    );

    // The round: on the route's own gold start, with the gear of its first stage
    game.begin();
    let points = &route.points;
    assert_eq!(game.block(under(points[0])), Some(id("gold_block")));
    let at = game.feet(1);
    assert_eq!(game.block(under(at)), Some(id("gold_block")), "{at}");
    assert!(at.distance(points[0]) < 3.0, "on the advanced start: {at}");
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[0]));
    assert_eq!(game.lent(1), route.kits[0]);

    // Each checkpoint lends the gear of the stage after it, given again by a fall into it
    for index in 1..finish {
        game.tick(20, 1);
        game.put(1, points[index]);
        assert_eq!(
            game.block(under(points[index])),
            Some(id("light_blue_wool")),
            "{index}"
        );
        assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[index]));
        assert_eq!(
            game.lent(1),
            route.kits[index],
            "the gear of stage {}",
            index + 1
        );
        let below = Vec3::new(
            points[index].x + 4.0,
            route.falls[index] - 5.0,
            points[index].z,
        );
        game.put(1, below);
        assert_eq!(game.feet(1), points[index], "back on checkpoint {index}");
        assert_eq!(game.lent(1), route.kits[index], "{index}");
    }

    // The gold finish: her run goes to the hub as a ghost of the advanced route
    game.tick(20, 1);
    game.put(1, points[finish]);
    assert_eq!(game.block(under(points[finish])), Some(id("gold_block")));
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&points[finish]));
    let mut transfers = PendingTransfers::with_tokens();
    let saved = format!("PUT /v1/network/ghosts/skyway-advanced/{}", account(1));
    let start = Instant::now();
    while hub.requests(&saved).is_empty() {
        game.mods
            .network_answers(&mut game.world_map, &mut transfers);
        assert!(start.elapsed() < WAIT_TIMEOUT, "never sent the ghost");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        hub.requests(&format!("PUT /v1/network/ghosts/skyway-00/{}", account(1)))
            .is_empty(),
        "never a ghost of the classic course"
    );
}
