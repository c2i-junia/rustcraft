//! The Skyway (`data/network/skyway/`), the network pack as a server of the official network runs
//! it (`--network-pack skyway --ephemeral --world-type void`): its worldgen lays the waiting box
//! and the start in a void world, its gameplay places the four modules of the course (saved maps)
//! and plays a round with two players and a hub of the tests. One runs the course checkpoint by
//! checkpoint (teleported from zone to zone, no move replayed), gets the kit of each checkpoint,
//! falls and comes back to its last checkpoint with that kit, its flaps and stamina whole, and
//! finishes; the other stops at the start, and the round ends at its time limit; the finisher's
//! run goes to the hub as a ghost of the Skyway's own course. Its mods are built by
//! `just build-mods skyway`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::armour::ArmourPiece;
use shared::players::game_mode::GameMode;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::zipline::Zipline;
use shared::world::{Biomes, BlockId, ChunkMap, ItemId, WorldGenSettings, WorldPreset, WorldRules};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const SEED: u32 = 11;

/// The course of `common` as the test reads it: the feet on the start, the three checkpoints and
/// the finish, each module laid against the checkpoint before it.
const POINTS: [Vec3; 5] = [
    Vec3::new(10.5, 65.0, 0.5),
    Vec3::new(48.5, 67.0, 0.5),
    Vec3::new(65.5, 103.0, 0.5),
    Vec3::new(136.5, 103.0, 0.5),
    Vec3::new(182.5, 109.0, 0.5),
];
/// A cell of each module's key feature: a bar of La Piste, the chimney's wall and the ice of La
/// Cheminée, the anchor and the bounce mushroom of the islets, the brazier of Le Grand Vol.
const FEATURES: [(i32, i32, i32, &str); 6] = [
    (18, 67, 0, "lime_concrete"),
    (55, 71, 0, "basalt"),
    (63, 79, 0, "ice"),
    (80, 109, 0, "iron_block"),
    (93, 94, 0, "bounce_mushroom_cap"),
    (163, 105, 0, "campfire"),
];
/// The posts of the islets' zipline, top first.
const ZIPLINE: [IVec3; 2] = [IVec3::new(101, 111, 0), IVec3::new(133, 105, 0)];
/// The feet of a player in the box at the spawn, where the players wait and those out watch.
const BOX: Vec3 = Vec3::new(0.5, 65.0, 0.5);
/// The longest a round lasts (`common::TIME_LIMIT_SECS`).
const TIME_LIMIT_SECS: u64 = 8 * 60;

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
    /// A server of The Skyway reporting to `hub`, the chunks of the box and of the course loaded
    /// (the modules laid in them by the first call of the mod), with `players` come into the box
    /// at the spawn and its round started after the countdown of 20 s and the intro of 5.
    fn start(content: &Path, hub: &testing::FakeHub, players: &[(u64, &str)]) -> Self {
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
        for x in -1..=12 {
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
        // the countdown of 20 s and the intro of 5: the round starts
        game.tick(25 * 20, 1);
        game.elapsed = 0;
        game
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

    /// What `player` carries: its inventory's items, its off hand and its chestplate.
    fn kit(&self, player: u64) -> (Vec<ItemId>, Option<ItemId>, Option<ItemId>) {
        let found = &self.world_map.players[&player];
        let carried = (0..36)
            .filter_map(|slot| found.inventory.inner.get(&slot))
            .map(|stack| stack.item_id)
            .collect();
        let off_hand = found.inventory.off_hand().map(|held| held.item);
        let worn = self.slot(player, ArmourPiece::Chestplate.slot());
        (carried, off_hand, worn)
    }
}

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

#[test]
fn a_round_of_the_skyway_with_its_kit_from_the_start_to_the_finish() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    let id = |name: &str| BlockId::from_name(name).unwrap();

    // The map: the glass box, the gold start, the light blue checkpoints and the gold finish,
    // and the key feature of each module
    assert_eq!(game.block(IVec3::new(0, 64, 0)), Some(id("glass")));
    assert_eq!(game.block(under(POINTS[0])), Some(id("gold_block")));
    for feet in &POINTS[1..4] {
        assert_eq!(
            game.block(under(*feet)),
            Some(id("light_blue_wool")),
            "{feet}"
        );
    }
    assert_eq!(game.block(under(POINTS[4])), Some(id("gold_block")));
    for (x, y, z, name) in FEATURES {
        assert_eq!(game.block(IVec3::new(x, y, z)), Some(id(name)), "{name}");
    }
    for post in ZIPLINE {
        assert_eq!(game.block(post), Some(id("zipline_post")));
    }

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
        assert_eq!(game.world_map.mod_spawns.get(&player), Some(&POINTS[0]));
        assert_eq!(game.kit(player), (vec![], None, None));
    }

    // the islets' zipline is strung once its posts are loaded
    game.tick(20, 1);
    let zipline = Zipline::new(ZIPLINE[0], ZIPLINE[1]);
    assert!(game.world_map.chunks.ziplines().contains(&zipline));

    // Ann falls off before the first checkpoint: back on the start, still with nothing
    game.put(1, Vec3::new(30.5, 50.0, 0.5));
    assert_eq!(game.feet(1), POINTS[0], "back on the start");
    assert_eq!(game.kit(1), (vec![], None, None));

    // The first checkpoint: two ice axes, the main hand's in hand
    game.put(1, POINTS[1]);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&POINTS[1]));
    assert_eq!(game.kit(1), (vec![axe], Some(axe), None));
    assert_eq!(game.slot(1, 0), Some(axe));
    assert_eq!(game.world_map.players[&1].hotbar_slot, 0);

    // She loses an axe, spends her stamina and her flaps, and falls: back on the first
    // checkpoint, with both axes, her stamina full and her flaps whole
    {
        let ann = game.world_map.players.get_mut(&1).unwrap();
        ann.inventory.inner.remove(&0);
        ann.footwork.climb_spent_ms = 9000;
        ann.footwork.flaps = 2;
    }
    game.put(1, Vec3::new(56.5, 40.0, 0.5));
    assert_eq!(game.feet(1), POINTS[1], "back on the first checkpoint");
    assert_eq!(game.kit(1), (vec![axe], Some(axe), None));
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

    // The second checkpoint: the grapple, in hand, beside the axes
    game.tick(20, 1);
    game.put(1, POINTS[2]);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&POINTS[2]));
    assert_eq!(game.kit(1), (vec![axe, grapple], Some(axe), None));
    assert_eq!(game.slot(1, 1), Some(grapple));
    assert_eq!(game.world_map.players[&1].hotbar_slot, 1);

    // The third: the Ember Wings, worn, the axe in hand for the spire
    game.tick(20, 1);
    game.put(1, POINTS[3]);
    assert_eq!(game.kit(1), (vec![axe, grapple], Some(axe), Some(wings)));
    assert_eq!(game.world_map.players[&1].hotbar_slot, 0);
    // a fall from Le Grand Vol takes her back there, with the wings
    game.put(1, Vec3::new(160.5, 90.0, 0.5));
    assert_eq!(game.feet(1), POINTS[3], "back on the third checkpoint");
    assert_eq!(game.kit(1), (vec![axe, grapple], Some(axe), Some(wings)));

    // The finish: she keeps her kit
    game.tick(20, 1);
    game.put(1, POINTS[4]);
    assert_eq!(game.world_map.mod_spawns.get(&1), Some(&POINTS[4]));
    assert_eq!(game.kit(1), (vec![axe, grapple], Some(axe), Some(wings)));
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

    // The time is up after 8 minutes: the round ends, its results sent once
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
