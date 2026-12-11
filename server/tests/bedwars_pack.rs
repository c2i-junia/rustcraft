//! Bed Wars (`games/bedwars/`), the network pack as a server of the official network runs
//! it (`--network-pack bedwars --ephemeral --world-type void`): its gameplay lays one of its saved
//! maps, `maps/<name>.ron` (The Forge, The Orchard, The Glacier: the option `map`), in a void
//! world, and plays a duel (buying, bridging, a bed broken, a final kill), a game of two teams of
//! two (upgrades, traps, throws), eight teams of one, four of four, with a hub of the tests, the
//! map changing between two rounds; and Hypixel's wares (a Dream Defender, a bed bug, a magic
//! milk, a compact tower) and the dragons of the sudden death. The mobs do not move here (no
//! physics runs): the tests read what the mod tells them (`MobIntent`). Nothing picks up what the generators drop here: the tests
//! give the players their resources. Its mod is built by `just build-mods bedwars`.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::SavedMap;
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{content as installed, install, Content};
use shared::messages::LangText;
use shared::players::blocks::UsedItem;
use shared::players::game_mode::{DamageSource, GameMode};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, Container, ItemId, ItemStack, MobId,
    MobIntent, MobKind, WorldGenSettings, WorldPreset,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 11;

/// The lowest corner of the map in the world (`common::MAP_AT`).
const AT: IVec3 = IVec3::new(-57, 48, -57);
/// Where the players wait, come back from a death, and watch once out (`common::WAITING_SPAWN`).
const GALLERY: Vec3 = Vec3::new(0.5, 101.0, 0.5);

/// The folder of the pack, its mod built.
fn bedwars_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("bedwars");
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

fn hub() -> testing::FakeHub {
    testing::FakeHub::start(|route| match route {
        "PUT /v1/network/phase" => (204, String::new()),
        "POST /v1/network/results" => (200, r#"{"credited":[]}"#.into()),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    })
}

fn account(player: u64) -> uuid::Uuid {
    uuid::Uuid::from_u128(0xbed5 + u128::from(player))
}

/// The map `name` as its file holds it, read apart from the mod.
fn saved_map(name: &str) -> SavedMap {
    let path = bedwars_pack().join(format!("maps/{name}.ron"));
    let text = std::fs::read_to_string(path).unwrap();
    SavedMap::parse(&text).unwrap()
}

fn block(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap()
}

fn item(name: &str) -> ItemId {
    ItemId::from_name(name).unwrap()
}

/// The kind of mob `name`, of the game or of a pack.
fn kind(name: &str) -> MobKind {
    let content = installed();
    let index = content
        .mob_names
        .iter()
        .position(|n| n == name)
        .unwrap_or_else(|| panic!("a mob {name}"));
    content.mob_kind(index).unwrap()
}

/// A player's result, as the hub got it.
#[derive(Debug)]
struct Result {
    account: String,
    placement: u64,
    won: bool,
    score: i64,
    stats: serde_json::Value,
}

struct Game {
    mods: Mods,
    world_map: ServerWorldMap,
    map: SavedMap,
    now: u64,
}

impl Game {
    /// A round of `players` on The Forge.
    fn start(content: &Path, hub: &testing::FakeHub, players: &[u64]) -> Self {
        Self::start_on(content, hub, players, "forge")
    }

    /// A round of `players` on the map `map`, chosen with the option `map`.
    fn start_on(content: &Path, hub: &testing::FakeHub, players: &[u64], map: &str) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("bedwars".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("bedwars".to_string(), bedwars_pack())],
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
        let notices = mods.take_notices();
        assert!(
            notices.is_empty(),
            "the pack loads without a word: {notices:?}"
        );
        let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::default(),
            ..Default::default()
        };
        for x in -4..=3 {
            for y in 3..=6 {
                for z in -4..=3 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        // the first call of the mod lays the map it placed when it started
        mods.events(&mut world_map);
        for &id in players {
            let player = Player::new(
                id,
                format!("p{id}"),
                GALLERY + Vec3::Y * PLAYER_HEIGHT / 2.0,
                Default::default(),
            );
            world_map.players.insert(id, player);
            world_map.accounts.insert(id, account(id));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
        // players only: the option Bots fills a round by default
        if let Some(&first) = players.first() {
            mods.run_command("seats off", first, &mut world_map);
        }
        let mut game = Game {
            mods,
            world_map,
            map: saved_map(map),
            now: 0,
        };
        if let Some(&first) = players.first() {
            game.option(first, &format!("map {map}"));
        }
        let notices = game.mods.take_notices();
        assert!(notices.is_empty(), "the pack still runs: {notices:?}");
        game
    }

    /// `players` come into the waiting room.
    fn join(&mut self, players: &[u64]) {
        for &id in players {
            let player = Player::new(
                id,
                format!("p{id}"),
                GALLERY + Vec3::Y * PLAYER_HEIGHT / 2.0,
                Default::default(),
            );
            self.world_map.players.insert(id, player);
            self.world_map.accounts.insert(id, account(id));
            self.world_map.mod_events.push(ModEvent::Joined(id));
        }
        self.tick(1);
    }

    /// `player` sets an option of the waiting room: `/option <id> <choice>`.
    fn option(&mut self, player: u64, option: &str) {
        let answer =
            self.mods
                .run_command(&format!("option {option}"), player, &mut self.world_map);
        assert!(answer.is_some(), "/option is the kit's");
        self.tick(1);
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
            self.mods.events(&mut self.world_map);
            self.mods.think(self.now, &mut self.world_map);
            // the end of the server's tick: the quotas of the next one start again
            self.mods.end_tick();
        }
        let notices = self.mods.take_notices();
        assert!(notices.is_empty(), "the pack still runs: {notices:?}");
    }

    /// `/bedwars skip <secs>`, as an operator: the clock of the round jumps `secs` ahead, what its
    /// timeline holds in between played at once. A test reaches the late round so without
    /// ticking the minutes before it one by one.
    fn skip(&mut self, secs: u64) {
        let answer = self
            .mods
            .run_command(&format!("bedwars skip {secs}"), 1, &mut self.world_map);
        let answer = answer.expect("/bedwars is the pack's");
        assert!(answer.contains("bedwars.command.skipped"), "{answer}");
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
            // one a tick, as players are: each one ready is told to every player
            self.tick(1);
        }
        self.tick(8 * 20 + 1);
    }

    /// The world cell of the mark `name` of the map.
    fn mark(&self, name: &str) -> IVec3 {
        AT + self.map.marks[name]
    }

    /// The feet standing on the mark `name`.
    fn on_mark(&self, name: &str) -> Vec3 {
        self.mark(name).as_vec3() + Vec3::new(0.5, 0.0, 0.5)
    }

    fn block(&self, at: IVec3) -> Option<BlockId> {
        self.world_map.chunks.get_block(at).map(|block| block.id)
    }

    fn feet(&self, player: u64) -> Vec3 {
        self.world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
    }

    fn stand(&mut self, player: u64, feet: Vec3) {
        self.world_map.players.get_mut(&player).unwrap().position =
            feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
    }

    fn count(&self, player: u64, item: ItemId) -> u32 {
        self.world_map.players[&player]
            .inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == item)
            .map(|stack| stack.nb)
            .sum()
    }

    fn give(&mut self, player: u64, item: ItemId, nb: u32) {
        let stack = ItemStack {
            item_id: item,
            item_type: item.get_default_type(),
            nb,
        };
        let left = self
            .world_map
            .players
            .get_mut(&player)
            .unwrap()
            .inventory
            .add_item_to_inventory(stack);
        assert_eq!(left, 0, "room in the inventory");
    }

    fn mobs(&self, kind: MobKind) -> Vec<(MobId, Vec3)> {
        self.world_map
            .mobs
            .iter()
            .filter(|(_, mob)| mob.kind == kind)
            .map(|(&id, mob)| (id, mob.position))
            .collect()
    }

    /// What the mod told the mob `id` to do.
    fn intent(&self, id: MobId) -> MobIntent {
        self.world_map.mobs[&id].intent
    }

    /// `player` looks along `look`.
    fn look(&mut self, player: u64, look: Vec3) {
        self.world_map
            .players
            .get_mut(&player)
            .unwrap()
            .camera_transform = Transform::default().looking_to(look, Vec3::Y);
    }

    /// `player` breaks the block at `at`, as the server tells the mods.
    fn break_block(&mut self, player: u64, at: IVec3) {
        let block = self.world_map.chunks.remove_block(at).expect("a block").id;
        self.world_map.mod_events.push(ModEvent::BlockBroken {
            player,
            pos: at,
            block,
        });
        self.tick(1);
    }

    /// `player` places `name` at `at`.
    fn place_block(&mut self, player: u64, at: IVec3, name: &str) {
        let block = block(name);
        self.world_map
            .chunks
            .set_block(at, BlockData::new(block, BlockDirection::Front));
        self.world_map.mod_events.push(ModEvent::BlockPlaced {
            player,
            pos: at,
            block,
        });
        self.tick(1);
    }

    /// `player` right clicks holding `item`, aiming at the block `target`.
    fn use_item(&mut self, player: u64, item: ItemId, target: Option<IVec3>) {
        let used = UsedItem {
            item,
            target,
            against: None,
        };
        self.mods.use_item(player, used, &mut self.world_map);
    }

    /// `player` dies of `source`, and the round hears of it.
    fn kill(&mut self, player: u64, source: DamageSource) {
        let dying = self.world_map.players.get_mut(&player).unwrap();
        assert!(dying.hurt(1000, source), "{player} dies");
        self.tick(2);
    }

    /// The results the hub got, once.
    fn results(&mut self, hub: &testing::FakeHub) -> Vec<Result> {
        self.tick(2);
        let mut transfers = PendingTransfers::with_tokens();
        let start = Instant::now();
        while hub.requests("POST /v1/network/results").is_empty() {
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            assert!(start.elapsed() < WAIT_TIMEOUT, "the game ends");
            thread::sleep(Duration::from_millis(10));
        }
        let requests = hub.requests("POST /v1/network/results");
        let [request] = &requests[..] else {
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
            .map(|result| Result {
                account: result["account"].as_str().unwrap().to_string(),
                placement: result["placement"].as_u64().unwrap(),
                won: result["won"].as_bool().unwrap(),
                score: result["score"].as_i64().unwrap(),
                stats: result["stats"].clone(),
            })
            .collect()
    }
}

/// The result of `player`.
fn of(results: &[Result], player: u64) -> &Result {
    results
        .iter()
        .find(|result| result.account == account(player).to_string())
        .unwrap_or_else(|| panic!("a result for {player}: {results:?}"))
}

impl Game {
    /// `player` buys the offer `id` of the shop (`common::Ware`).
    fn buy(&mut self, player: u64, id: u32) {
        let answer = self
            .mods
            .run_command(&format!("buy {id}"), player, &mut self.world_map);
        assert!(answer.is_some(), "/buy is the pack's");
        self.tick(1);
    }

    /// `ticks` ticks of the mods and of the TNT, as a server runs them: the mods first.
    fn burn(&mut self, ticks: u64) {
        let rules = shared::world::WorldRules::default();
        let mut rng = rand::thread_rng();
        for _ in 0..ticks {
            self.tick(1);
            server::explosion::tick(&mut self.world_map, &rules, &mut rng);
        }
    }

    /// `ticks` ticks of the world, the fireballs flying at each real-time tick of them, after
    /// the mods' tick, as on a server.
    fn fly(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.tick(1);
            for k in 0..3 {
                server::fireball::tick_fireballs(&mut self.world_map, self.now * 3 + k);
            }
        }
    }

    /// The items lying within `radius` of `at`.
    fn lying(&self, at: Vec3, radius: f32) -> usize {
        self.world_map
            .dropped_items
            .positions()
            .filter(|p| p.distance(at) <= radius)
            .count()
    }
}

/// The ids of the shop's offers (`common::Ware`).
const WOOL: u32 = 1;
const STONE_SWORD: u32 = 8;
const BRONZE_ARMOUR: u32 = 11;
const PICKAXE: u32 = 14;
const SHARPNESS: u32 = 24;
const ALARM: u32 = 29;
const TNT: u32 = 32;
const KNOCKBACK_SWORD: u32 = 33;
const GOLDEN_APPLE: u32 = 34;
const LEAP: u32 = 35;
const TOWER: u32 = 36;
const DREAM_DEFENDER: u32 = 37;
const BED_BUG: u32 = 38;
const MAGIC_MILK: u32 = 39;
const COMPACT_TOWER: u32 = 40;
const DRAGON_BUFF: u32 = 41;

/// The ticks a player waits in the gallery after a death while its bed stands
/// (`common::RESPAWN_SECS`), and one more.
fn common_respawn_ticks() -> u64 {
    5 * 20 + 1
}

#[test]
fn a_duel_buys_bridges_breaks_a_bed_and_ends_with_a_final_kill() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);

    // the map stands as saved, the players waiting in its gallery
    assert_eq!(game.on_mark("gallery"), GALLERY);
    for name in ["bed0", "bed1", "middle"] {
        let local = game.map.marks[name] - IVec3::Y;
        let saved = game.map.cell(local).map(|block| block.id);
        assert!(saved.is_some(), "a block under {name}");
        assert_eq!(game.block(AT + local), saved, "under {name}");
    }
    for id in [1, 2] {
        assert_eq!(game.feet(id), GALLERY, "{id} waits in the gallery");
    }

    // a duel: west against east, each at its base with its kit, its bed laid
    game.ready(&[1, 2]);
    let (west, east) = (game.on_mark("spawn0"), game.on_mark("spawn1"));
    assert_eq!(game.feet(1), west);
    assert_eq!(game.feet(2), east);
    for id in [1, 2] {
        assert_eq!(game.world_map.players[&id].game_mode, GameMode::Survival);
        for kit in [
            "wooden_sword",
            "leather_helmet",
            "leather_chestplate",
            "leather_boots",
        ] {
            assert_eq!(game.count(id, item(kit)), 1, "{id}'s {kit}");
        }
    }
    let (bed0, bed1) = (game.mark("bed0"), game.mark("bed1"));
    assert_eq!(game.block(bed0), Some(block("orange_bedroll")));
    assert_eq!(game.block(bed1), Some(block("light_blue_bedroll")));
    // the bases of the north and the south are taken away for a duel
    assert_eq!(game.block(game.mark("spawn2") - IVec3::Y), None);
    assert_eq!(game.block(game.mark("bed3")), None);
    assert_eq!(
        game.mobs(MobKind::Smith).len(),
        2,
        "a shopkeeper at each base"
    );
    for (id, _) in game.mobs(MobKind::Smith) {
        assert!(
            game.world_map.mobs[&id].pinned,
            "each shopkeeper held at his counter"
        );
    }

    // the forges drop iron within a second, on their pads
    game.tick(30);
    let forge = west + Vec3::new(-8.0, 0.0, 0.0);
    assert!(game.lying(forge, 1.5) >= 1, "iron on the west forge");

    // buying: wool of its colour, a stone sword in place of the wooden one, bronze armour worn
    let iron = item("iron_ingot");
    game.give(1, iron, 40);
    game.buy(1, WOOL);
    assert_eq!(game.count(1, item("orange_wool")), 16);
    assert_eq!(game.count(1, iron), 36);
    game.buy(1, STONE_SWORD);
    assert_eq!(game.count(1, item("stone_sword")), 1);
    assert_eq!(game.count(1, item("wooden_sword")), 0);
    game.buy(1, BRONZE_ARMOUR);
    assert_eq!(game.count(1, item("bronze_boots")), 1);
    assert_eq!(game.count(1, item("leather_boots")), 0);
    assert_eq!(game.count(1, iron), 2);
    // too poor: nothing changes
    game.buy(1, PICKAXE);
    assert_eq!(game.count(1, item("wooden_pickaxe")), 0);
    assert_eq!(game.count(1, iron), 2);
    // too far from a shopkeeper: likewise
    game.give(1, iron, 10);
    game.stand(1, Vec3::new(0.5, 65.0, 0.5));
    game.buy(1, PICKAXE);
    assert_eq!(game.count(1, item("wooden_pickaxe")), 0);
    game.stand(1, west);
    game.buy(1, PICKAXE);
    assert_eq!(game.count(1, item("wooden_pickaxe")), 1);

    // The zones the player builds in leave the cells kept free out, which its client is told
    // (`set-build-zones`) and refuses to place a block in as the server does: no block shows
    // there for a round trip before the mod takes it back
    let shop = game.mark("shop0");
    let spawn_cell = west.floor().as_ivec3();
    let out = spawn_cell + IVec3::new(8, -1, 0);
    let fighter = &game.world_map.players[&1];
    for at in [
        spawn_cell,
        spawn_cell + IVec3::Y,
        shop + IVec3::Y,
        shop - 2 * IVec3::Z,
    ] {
        assert!(!fighter.may_build_at(at), "{at} refused by the zones");
    }
    for at in [out, spawn_cell + IVec3::Z, spawn_cell - IVec3::Y] {
        assert!(fighter.may_build_at(at), "{at} in the zones");
    }

    // a bridge out of the base stays; nothing goes on the spawn
    assert_eq!(game.block(out), None, "the void past the base's edge");
    game.place_block(1, out, "orange_wool");
    assert_eq!(game.block(out), Some(block("orange_wool")));
    game.place_block(1, spawn_cell, "orange_wool");
    assert_eq!(game.block(spawn_cell), None, "the spawn stays free");
    // beside the spawn and the forge, and around the bed, the players build
    for at in [
        spawn_cell + IVec3::Z,
        forge.floor().as_ivec3() + IVec3::Z,
        game.mark("bed0") + IVec3::new(1, 0, 0) + IVec3::Z,
    ] {
        game.place_block(1, at, "orange_wool");
        assert_eq!(game.block(at), Some(block("orange_wool")), "{at} kept");
    }
    // nothing goes in the shopkeeper's stall, nor in front of its counter
    for at in [shop + IVec3::Y, shop - 2 * IVec3::Z] {
        game.place_block(1, at, "orange_wool");
        assert_eq!(game.block(at), None, "{at} in the stall");
    }
    // the map is put back, what was placed breaks for good
    let floor = west.as_ivec3() - IVec3::Y;
    let floor_block = game.block(floor).expect("the base's floor");
    game.break_block(2, floor);
    assert_eq!(game.block(floor), Some(floor_block), "the base stays");
    game.break_block(2, out);
    assert_eq!(game.block(out), None);

    // one's own bed holds
    game.break_block(1, bed0);
    assert_eq!(game.block(bed0), Some(block("orange_bedroll")));

    // while his bed stands, Bob killed comes back, his iron to Ann
    game.give(2, iron, 5);
    let before = game.count(1, iron);
    game.kill(2, DamageSource::Player(1));
    assert_eq!(game.feet(2), GALLERY);
    assert_eq!(game.count(1, iron), before + 5, "the killer takes the iron");
    game.tick(common_respawn_ticks());
    assert_eq!(game.feet(2), east, "back at his base");
    assert_eq!(game.count(2, item("wooden_sword")), 1, "with his kit");
    assert_eq!(game.count(2, iron), 0);

    // Ann breaks his bed: both its cells go
    game.break_block(1, bed1);
    assert_eq!(game.block(bed1), None);
    assert_eq!(game.block(bed1 + IVec3::new(1, 0, 0)), None, "its foot");

    // now his death is final, and Ann wins
    game.kill(2, DamageSource::Player(1));
    assert_eq!(game.feet(2), GALLERY);
    let results = game.results(&hub);
    assert_eq!(results.len(), 2);
    let ann = of(&results, 1);
    assert_eq!(
        (ann.placement, ann.won, ann.score),
        (1, true, 2),
        "kills and final kills"
    );
    assert_eq!(ann.stats["kills"], 1);
    assert_eq!(ann.stats["final_kills"], 1);
    assert_eq!(ann.stats["beds"], 1);
    let bob = of(&results, 2);
    assert_eq!((bob.placement, bob.won), (2, false));

    // both play again: the map as saved, the beds back, the shopkeepers gone
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(2);
    assert_eq!(game.block(bed1), Some(block("light_blue_bedroll")));
    assert_eq!(game.block(game.mark("bed3")), Some(block("purple_bedroll")));
    assert!(game.mobs(MobKind::Smith).is_empty());
}

/// A chest holding a diamond.
fn holding_a_diamond() -> Container {
    let mut chest = Container::default();
    let diamond = item("diamond");
    chest.slots[0] = Some(ItemStack {
        item_id: diamond,
        item_type: diamond.get_default_type(),
        nb: 1,
    });
    chest
}

#[test]
fn a_team_keeps_its_chest_until_it_is_out_and_each_round_starts_with_empty_chests() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    // something Ann kept in her ender chest before the round
    game.world_map.ender_chests.insert(1, holding_a_diamond());
    game.ready(&[1, 2]);

    // her ender chest is a new one for the round
    let empty = |game: &Game, id| {
        game.world_map
            .ender_chests
            .get(&id)
            .is_none_or(Container::is_empty)
    };
    assert!(empty(&game, 1), "a new ender chest");

    // each base has its chest and its ender chest; a team's chest is kept for its team
    let (chest0, chest1) = (game.mark("chest0"), game.mark("chest1"));
    for t in 0..2 {
        assert!(
            game.block(game.mark(&format!("chest{t}"))).is_some(),
            "chest {t}"
        );
        assert!(
            game.block(game.mark(&format!("ender{t}"))).is_some(),
            "ender chest {t}"
        );
    }
    let kept_for = |game: &Game, chest: IVec3| game.world_map.chest_teams.get(&chest).cloned();
    let ann_team = game.world_map.duels.team(1).map(str::to_owned);
    let bob_team = game.world_map.duels.team(2).map(str::to_owned);
    assert!(ann_team.is_some() && ann_team != bob_team);
    assert_eq!(
        kept_for(&game, chest0),
        ann_team,
        "Ann's base's chest is her team's"
    );
    assert_eq!(
        kept_for(&game, chest1),
        bob_team,
        "Bob's base's chest is his team's"
    );

    // Ann fills her team's chest and her ender chest
    game.world_map
        .chunks
        .insert_container(chest0, holding_a_diamond());
    game.world_map.ender_chests.insert(1, holding_a_diamond());

    // Bob's bed broken, his death is final: his team is out, its chest anyone's
    game.break_block(1, game.mark("bed1"));
    game.kill(2, DamageSource::Player(1));
    game.tick(2);
    assert_eq!(kept_for(&game, chest1), None, "once out, anyone's");

    // both play again: the chests are empty in the next round
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    // the results over, the next round starts by itself (both chose to play again)
    game.tick(60 * 20);
    assert_ne!(game.feet(1), GALLERY, "the next round started");
    assert!(game.block(chest0).is_some(), "the chest back");
    assert!(
        game.world_map
            .chunks
            .container(chest0)
            .is_none_or(Container::is_empty),
        "the team's chest emptied"
    );
    assert!(empty(&game, 1), "the ender chest emptied");
}

#[test]
fn the_members_of_a_group_play_in_one_team_of_duo_and_a_group_of_three_on_two() {
    let content = content();
    let hub = hub();
    let team = |game: &Game, id| game.world_map.duels.team(id).map(str::to_owned);
    // Ann and Cid are friends: the order they came in would have parted them
    let mut game = Game::start(content.path(), &hub, &[1, 2, 3, 4]);
    let friends = account(1);
    for id in [1, 3] {
        game.world_map.parties.insert(account(id), friends);
    }
    game.ready(&[1, 2, 3, 4]);
    assert!(team(&game, 1).is_some());
    assert_eq!(team(&game, 1), team(&game, 3), "the group in one team");
    assert_eq!(team(&game, 2), team(&game, 4), "the others in the other");
    assert_ne!(team(&game, 1), team(&game, 2));

    // three friends in duo are on two teams, not three
    let mut game = Game::start(content.path(), &hub, &[1, 2, 3, 4, 5, 6]);
    for id in [1, 3, 5] {
        game.world_map.parties.insert(account(id), friends);
    }
    game.ready(&[1, 2, 3, 4, 5, 6]);
    let mut theirs: Vec<_> = [1, 3, 5].map(|id| team(&game, id)).to_vec();
    assert!(theirs.iter().all(Option::is_some));
    theirs.sort();
    theirs.dedup();
    assert_eq!(theirs.len(), 2, "{theirs:?}");
}

#[test]
fn four_play_two_against_two_with_upgrades_traps_and_throws() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2, 3, 4]);
    game.ready(&[1, 2, 3, 4]);

    // dealt in blocks: Ann and Bob hold the west, Cid and Dan the east
    let (west, east) = (game.on_mark("spawn0"), game.on_mark("spawn1"));
    for (id, spawn) in [(1, west), (2, west), (3, east), (4, east)] {
        assert_eq!(game.feet(id), spawn, "{id} at its base");
    }

    // a team upgrade, bought by one, for both
    let diamond = item("diamond");
    game.give(1, diamond, 4);
    game.buy(1, SHARPNESS);
    assert_eq!(game.count(1, diamond), 0, "Sharpness bought");

    // a trap: the next comes cheaper once the first sprang
    game.give(3, diamond, 3);
    game.buy(3, ALARM);
    assert_eq!(game.count(3, diamond), 2);
    game.stand(1, east + Vec3::new(-5.0, 0.0, 0.0));
    game.tick(25);
    game.stand(1, west);
    game.buy(3, ALARM);
    assert_eq!(game.count(3, diamond), 1, "the queue was empty again");

    // a fireball breaks the wool in its way, not the map
    let wall = west.floor().as_ivec3() + IVec3::new(3, 1, 0);
    game.place_block(1, wall, "orange_wool");
    let fireball = item("fireball");
    game.give(1, fireball, 1);
    game.use_item(1, fireball, None);
    game.fly(10);
    assert_eq!(game.block(wall), None, "blown up");
    assert_eq!(game.count(1, fireball), 0, "thrown");
    assert!(
        game.block(west.as_ivec3() - IVec3::Y).is_some(),
        "the base stands"
    );

    // a bridge egg lays a path of wool toward the middle
    game.stand(1, west);
    let egg = item("bridge_egg");
    game.give(1, egg, 1);
    game.use_item(1, egg, None);
    game.tick(20);
    let path = west.floor().as_ivec3() + IVec3::new(13, -1, 0);
    assert_eq!(game.block(path), Some(block("orange_wool")), "{path}");

    // the void kills: Cid falls, and comes back while his bed stands
    game.stand(3, Vec3::new(30.5, 30.0, 30.5));
    game.tick(3);
    assert_eq!(game.feet(3), GALLERY, "fallen");
    game.tick(common_respawn_ticks());
    assert_eq!(game.feet(3), east);

    // the east's bed broken, Cid and Dan fall for good: the west wins
    game.break_block(2, game.mark("bed1"));
    game.kill(3, DamageSource::Player(1));
    game.kill(4, DamageSource::Void);
    let results = game.results(&hub);
    assert_eq!(results.len(), 4);
    for id in [1, 2] {
        let result = of(&results, id);
        assert_eq!((result.placement, result.won), (1, true), "{id}");
    }
    for id in [3, 4] {
        assert_eq!(of(&results, id).placement, 2, "{id}");
    }
    assert_eq!(of(&results, 2).stats["beds"], 1);
    assert_eq!(of(&results, 1).stats["final_kills"], 1);
}

/// The start of a round told to each of `players` within its first ticks, none of it lost to the
/// quota of a tick (the harness asserts no notice either): its team as a title, the rules in the
/// chat.
fn told_the_start(game: &mut Game, players: &[u64]) {
    game.tick(3);
    let told = game.mods.take_told();
    for &id in players {
        assert!(was_told(&told, id, "bedwars.you", None), "{id}'s team");
        assert!(was_told(&told, id, "bedwars.protect", None), "{id}'s goal");
        assert!(
            was_told(&told, id, "bedwars.chat.teams", None),
            "{id}: the rules"
        );
    }
}

/// Whether `player` was told (in its chat, or as a title or the line under it) the text of
/// `key`, with `args` when given.
fn was_told(told: &[(u64, LangText)], player: u64, key: &str, args: Option<&[&str]>) -> bool {
    told.iter().any(|(to, text)| {
        *to == player
            && text.key == key
            && args.is_none_or(|args| {
                text.args
                    .iter()
                    .map(String::as_str)
                    .eq(args.iter().copied())
            })
    })
}

#[test]
fn two_keepers_a_base_the_forge_shared_and_the_round_told_as_hypixel_tells_it() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2, 3, 4]);
    game.ready(&[1, 2, 3, 4]);
    let (west, east) = (game.on_mark("spawn0"), game.on_mark("spawn1"));

    // two keepers a base: the shopkeeper and, across the spawn, the keeper of the upgrades,
    // each pinned in his stall
    assert_eq!(game.mobs(MobKind::Smith).len(), 2);
    let keepers = game.mobs(MobKind::Librarian);
    assert_eq!(keepers.len(), 2, "a keeper of the upgrades at each base");
    let upgrades = game.on_mark("upgrades0");
    assert!(
        keepers
            .iter()
            .any(|&(_, at)| (at.x - upgrades.x).hypot(at.z - upgrades.z) < 0.6),
        "in his stall: {keepers:?}"
    );
    for (id, _) in keepers {
        assert!(game.world_map.mobs[&id].pinned);
    }

    // the item shop no longer sells the upgrades: before its counter, nothing is bought
    let diamond = item("diamond");
    let iron = item("iron_ingot");
    game.give(1, diamond, 4);
    let at_shop = game.on_mark("shop0") - 2.0 * Vec3::Z;
    game.stand(1, at_shop);
    game.buy(1, SHARPNESS);
    assert_eq!(game.count(1, diamond), 4, "not at the item shop");
    // the keeper of the upgrades does, and sells no item
    let at_upgrades = upgrades + 2.0 * Vec3::Z;
    game.stand(1, at_upgrades);
    game.give(1, iron, 4);
    game.buy(1, WOOL);
    assert_eq!(game.count(1, item("orange_wool")), 0, "no wool here");
    game.buy(1, SHARPNESS);
    assert_eq!(game.count(1, diamond), 0, "Sharpness bought at his counter");
    assert!(was_told(
        &game.mods.take_told(),
        2,
        "bedwars.chat.upgrade",
        Some(&["p1", "bedwars.ware.sharpness"]),
    ));
    // at the item shop, the wool again
    game.stand(1, at_shop);
    game.buy(1, WOOL);
    assert_eq!(game.count(1, item("orange_wool")), 16);

    // the forge's iron and gold, picked up by Ann on its pad, Bob on it too gets a copy of
    let forge = game.on_mark("forge0");
    game.stand(1, forge);
    game.stand(2, forge + Vec3::new(0.0, 0.0, 1.0));
    game.tick(4);
    let (bob_iron, bob_gold) = (game.count(2, iron), game.count(2, item("gold_ingot")));
    game.give(1, iron, 5);
    game.give(1, item("gold_ingot"), 2);
    game.tick(4);
    assert_eq!(game.count(2, iron), bob_iron + 5, "Bob's copy of the iron");
    assert_eq!(
        game.count(2, item("gold_ingot")),
        bob_gold + 2,
        "and of the gold"
    );
    assert_eq!(game.count(1, iron), 5, "Ann keeps hers, no copy back");
    // off the pad, nothing
    game.stand(2, west);
    game.tick(2);
    game.give(1, iron, 3);
    game.tick(4);
    assert_eq!(game.count(2, iron), bob_iron + 5, "Bob off the pad");
    game.stand(1, west);
    game.tick(3 * 20);
    game.mods.take_told();

    // Ann breaks the east's bed: its team sees BED DESTROYED, by her, everyone reads it
    game.break_block(1, game.mark("bed1"));
    let told = game.mods.take_told();
    for id in [3, 4] {
        assert!(was_told(&told, id, "bedwars.bed.yours", None), "{id}");
        assert!(was_told(&told, id, "bedwars.bed.yours.by", Some(&["p1"])));
    }
    for id in 1..=4 {
        let args: &[&str] = &["bedwars.team.givre", "p1"];
        assert!(was_told(&told, id, "bedwars.chat.bed", Some(args)), "{id}");
    }

    // Cid's death is final: everyone reads it in one of the wordings of a blow, FINAL KILL
    game.stand(3, east);
    game.kill(3, DamageSource::Player(1));
    let told = game.mods.take_told();
    let line = told
        .iter()
        .find(|(to, text)| *to == 4 && text.key.starts_with("bedwars.death.melee."))
        .map(|(_, text)| text.clone())
        .unwrap_or_else(|| panic!("a death's line: {told:?}"));
    assert_eq!(line.args, ["p3", "p1", "bedwars.death.final"]);

    // Dan falls into the void: his team is out, the west wins: VICTORY for Ann and Bob, GAME
    // OVER for the others, and the round's summary
    game.stand(4, Vec3::new(30.5, 30.0, 30.5));
    game.tick(20);
    let told = game.mods.take_told();
    assert!(
        told.iter()
            .any(|(to, text)| *to == 1 && text.key.starts_with("bedwars.death.void.")),
        "{told:?}"
    );
    assert!(was_told(
        &told,
        1,
        "bedwars.chat.team_out",
        Some(&["bedwars.team.givre"])
    ));
    for id in [1, 2] {
        assert!(was_told(&told, id, "bedwars.end.victory", None), "{id}");
    }
    for id in [3, 4] {
        assert!(was_told(&told, id, "bedwars.end.over", None), "{id}");
    }
    let winners: &[&str] = &["bedwars.team.braise", "p1, p2"];
    assert!(was_told(&told, 3, "bedwars.end.winner", Some(winners)));
    assert!(was_told(
        &told,
        2,
        "bedwars.end.killer1",
        Some(&["p1", "1"])
    ));
}

#[test]
fn a_fireball_flies_as_a_projectile_and_bursts_on_the_wool_or_the_enemy_it_meets() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    game.ready(&[1, 2]);
    let west = game.on_mark("spawn0");
    // the shields of the spawns gone
    game.tick(3 * 20);

    let wall = west.floor().as_ivec3() + IVec3::new(6, 1, 0);
    game.place_block(1, wall, "orange_wool");
    let fireball = item("fireball");
    game.give(1, fireball, 2);
    game.use_item(1, fireball, None);
    let flying = game.mobs(MobKind::Fireball);
    assert_eq!(flying.len(), 1, "a projectile of the base game");
    let (id, start) = flying[0];
    // it flies at every real-time tick, and lays no block on its way
    game.fly(2);
    let at = game.world_map.mobs[&id].position;
    assert!(
        at.x > start.x + 1.5 && (at.y - start.y).abs() < 1e-4,
        "{start} -> {at}"
    );
    let magma = block("magma");
    for x in 0..6 {
        for y in 0..3 {
            let cell = west.floor().as_ivec3() + IVec3::new(x, y, 0);
            assert_ne!(game.block(cell), Some(magma), "{cell}");
        }
    }
    game.fly(10);
    assert!(game.mobs(MobKind::Fireball).is_empty(), "burst");
    assert_eq!(game.block(wall), None, "the wool blown up");
    // the clients are told where it burst: they draw it on to the wool
    let end = game.world_map.mob_ends[&id].at;
    let face = wall.as_vec3() + Vec3::new(0.0, 0.5, 0.5);
    assert!(end.distance(face) < 1.0, "{end}");

    // Bob in the way: it bursts on him, short of the wall of wool, and he is hurt
    game.stand(1, west);
    game.place_block(1, wall, "orange_wool");
    game.stand(2, west + Vec3::new(4.0, 0.0, 0.0));
    game.use_item(1, fireball, None);
    let (id, _) = game.mobs(MobKind::Fireball)[0];
    game.fly(10);
    assert!(game.mobs(MobKind::Fireball).is_empty(), "burst");
    assert!(game.world_map.mob_ends[&id].at.x < west.x + 4.0, "on Bob");
    assert!(game.world_map.players[&2].health < 20, "Bob is hurt");
    assert_eq!(game.count(1, fireball), 0, "both thrown");
}

#[test]
fn a_tnt_bought_lights_itself_breaks_what_was_placed_spares_the_enemy_bed_and_hurts() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    game.ready(&[1, 2]);
    let east = game.on_mark("spawn1");
    // the shields of the spawns gone
    game.tick(3 * 20);

    // bought for gold in the utility tab
    let (gold, tnt) = (item("gold_ingot"), item("tnt"));
    game.give(1, gold, 4);
    game.buy(1, TNT);
    assert_eq!(game.count(1, tnt), 1, "bought");
    assert_eq!(game.count(1, gold), 0);

    // Bob walls his bed with wool; Ann puts a TNT against the wool
    let bed1 = game.mark("bed1");
    let wool = bed1 + IVec3::new(0, 0, 1);
    game.place_block(2, wool, "light_blue_wool");
    let lit = bed1 + IVec3::new(0, 0, 2);
    let floor = lit - IVec3::Y;
    let floor_block = game.block(floor).expect("the base's floor");
    let bed_block = game.block(bed1);
    assert!(bed_block.is_some(), "Bob's bed laid");
    game.place_block(1, lit, "tnt");
    assert_eq!(game.block(lit), None, "it lit itself");
    assert_eq!(game.world_map.tnt.primed.len(), 1, "primed");

    // it blows up 2.5 s later: the wool goes, the bed and the map stay
    game.stand(1, lit.as_vec3() + Vec3::new(2.5, 0.0, 0.5));
    game.stand(2, east);
    game.burn(20);
    assert_eq!(game.block(wool), Some(block("light_blue_wool")), "not yet");
    game.burn(40);
    assert!(game.world_map.tnt.primed.is_empty(), "gone");
    assert_eq!(game.block(wool), None, "the wool blown up");
    assert_eq!(game.block(bed1), bed_block, "no blast breaks a bed");
    assert_eq!(game.block(floor), Some(floor_block), "the map stands");

    // Bob, near, is hurt; Ann, its placer, a little, and thrown
    let health = |game: &Game, id| game.world_map.players[&id].health;
    assert!(health(&game, 2) < 20, "Bob hurt: {}", health(&game, 2));
    assert!(health(&game, 1) < 20, "Ann hurt a little");
    assert!(health(&game, 1) > health(&game, 2), "less than Bob");
    assert!(
        game.world_map.players[&1].velocity.length() > 0.0,
        "Ann thrown"
    );

    // a player breaks it by hand, as ever
    game.break_block(1, bed1);
    assert_eq!(game.block(bed1), None, "broken by Ann's hand");

    // a TNT placed where nothing may go is taken back, unlit
    // (the harness places without taking from the hand)
    let before = game.count(1, tnt);
    let spawn_cell = game.mark("spawn0");
    game.place_block(1, spawn_cell, "tnt");
    assert_eq!(game.count(1, tnt), before + 1, "given back");
    assert_eq!(game.block(spawn_cell), None);
    assert!(game.world_map.tnt.primed.is_empty());
}

#[test]
fn the_spawn_shields_a_tower_rises_an_apple_heals_and_the_void_rises_to_the_end() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    game.ready(&[1, 2]);
    let west = game.on_mark("spawn0");
    let health = |game: &Game, id| game.world_map.players[&id].health;

    // back at its base, a player cannot be hurt for a few seconds: no blow even pushes it
    let immune = |game: &Game, id| game.world_map.players[&id].damage_immune;
    assert!(
        immune(&game, 1) && immune(&game, 2),
        "shielded at its spawn"
    );
    let hurt = |game: &mut Game, id: u64| {
        // a blow, as the mod sees it: health lost
        game.world_map.players.get_mut(&id).unwrap().health = 14;
    };
    hurt(&mut game, 2);
    game.tick(1);
    assert_eq!(health(&game, 2), 20, "shielded at its spawn");
    game.tick(3 * 20);
    assert!(!immune(&game, 1) && !immune(&game, 2), "worn off");
    hurt(&mut game, 2);
    game.tick(1);
    assert!(health(&game, 2) < 20, "the shield is gone");

    // the new wares: a knockback sword, a golden apple, a feather, an instant tower
    let (iron, gold, crystal) = (
        item("iron_ingot"),
        item("gold_ingot"),
        item("crystal_shard"),
    );
    game.give(1, iron, 24);
    game.give(1, gold, 8);
    game.give(1, crystal, 1);
    for ware in [KNOCKBACK_SWORD, GOLDEN_APPLE, LEAP, TOWER] {
        game.buy(1, ware);
    }
    for (goods, n) in [
        ("golden_sword", 1),
        ("golden_apple", 1),
        ("leap_feather", 1),
        ("pop_up_tower", 1),
    ] {
        assert_eq!(game.count(1, item(goods)), n, "{goods} bought");
    }
    assert_eq!(
        game.count(1, item("wooden_sword")),
        1,
        "the knockback sword is a second one"
    );
    for spent in [iron, gold, crystal] {
        assert_eq!(game.count(1, spent), 0);
    }

    // the apple heals at once, and is eaten
    game.world_map.players.get_mut(&1).unwrap().health = 10;
    game.tick(1);
    game.use_item(1, item("golden_apple"), None);
    game.tick(1);
    assert!(health(&game, 1) >= 14, "healed: {}", health(&game, 1));
    assert_eq!(game.count(1, item("golden_apple")), 0);
    game.use_item(1, item("leap_feather"), None);
    game.tick(1);
    assert_eq!(game.count(1, item("leap_feather")), 0, "the leap used");

    // the tower rises around Ann, on her island, and lifts her to its top
    let feet = west + Vec3::new(2.0, 0.0, -2.0);
    game.stand(1, feet);
    game.use_item(1, item("pop_up_tower"), None);
    game.tick(25);
    assert_eq!(game.count(1, item("pop_up_tower")), 0);
    let at = feet.floor().as_ivec3();
    assert_eq!(game.feet(1).y, feet.y + 4.0, "on top of the pillar");
    let wool = Some(block("orange_wool"));
    for level in 0..5 {
        assert_eq!(
            game.block(at + IVec3::new(1, level, 0)),
            wool,
            "its ring at {level}"
        );
    }
    assert_eq!(game.block(at + IVec3::new(1, 5, 1)), wool, "a merlon");
    assert_eq!(
        game.block(at + IVec3::new(0, 5, 0)),
        None,
        "nothing over her head"
    );

    // the sudden death: the void rises past Bob, hanging low, and he falls for good, Ann on her
    // tower wins before the end of the round
    game.stand(2, Vec3::new(0.5, 51.0, 20.5));
    game.skip(660);
    game.tick(10 * 20);
    assert_ne!(
        game.feet(2),
        GALLERY,
        "over the void until 45 s into the sudden death"
    );
    game.tick(20 * 20);
    let results = game.results(&hub);
    assert_eq!(game.feet(2), GALLERY, "the void rose over him");
    assert_eq!((of(&results, 1).placement, of(&results, 1).won), (1, true));
    assert_eq!(of(&results, 2).placement, 2);
}

/// The players `first..first + n`.
fn ids(first: u64, n: u64) -> Vec<u64> {
    (first..first + n).collect()
}

#[test]
fn eight_play_one_a_team_on_the_glacier_each_at_its_base_of_its_colour() {
    let content = content();
    let hub = hub();
    let players = ids(1, 8);
    let mut game = Game::start_on(content.path(), &hub, &players, "glacier");
    game.option(1, "team_size solo");
    game.ready(&players);
    told_the_start(&mut game, &players);

    // the eight bases of the map, each its player, its bed of its colour and its shopkeeper
    let beds = [
        "orange_bedroll",
        "light_blue_bedroll",
        "lime_bedroll",
        "purple_bedroll",
        "bedroll",
        "yellow_bedroll",
        "white_bedroll",
        "pink_bedroll",
    ];
    for (t, &id) in players.iter().enumerate() {
        assert_eq!(
            game.feet(id),
            game.on_mark(&format!("spawn{t}")),
            "{id} at base {t}"
        );
        let bed = game.mark(&format!("bed{t}"));
        assert_eq!(game.block(bed), Some(block(beds[t])), "the bed of base {t}");
        assert_eq!(game.world_map.players[&id].game_mode, GameMode::Survival);
    }
    assert_eq!(
        game.mobs(MobKind::Smith).len(),
        8,
        "a shopkeeper at each base"
    );
    // the map is the Glacier's, the bases of the eight laid as saved
    for t in 0..8 {
        let local = game.map.marks[&format!("spawn{t}")] - IVec3::Y + IVec3::X;
        let saved = game.map.cell(local).map(|b| b.id);
        assert!(saved.is_some());
        assert_eq!(game.block(AT + local), saved, "the floor of base {t}");
    }

    // Garnet, the fifth, buys red wool, Pearl white
    let iron = item("iron_ingot");
    for (id, wool) in [(5, "red_wool"), (7, "wool")] {
        game.give(id, iron, 4);
        game.buy(id, WOOL);
        assert_eq!(game.count(id, item(wool)), 16, "{id}'s {wool}");
    }

    // the beds of four broken, they fall for good; the others play on
    for (t, &id) in players.iter().enumerate().skip(4) {
        game.break_block(1, game.mark(&format!("bed{t}")));
        game.kill(id, DamageSource::Void);
        assert_eq!(game.feet(id), GALLERY, "base {t} out");
    }
    for (t, &id) in players.iter().enumerate().take(4) {
        assert_eq!(game.feet(id), game.on_mark(&format!("spawn{t}")));
    }
    let notices = game.mods.take_notices();
    assert!(notices.is_empty(), "{notices:?}");
}

#[test]
fn sixteen_play_four_a_team_on_the_four_bases_of_a_square() {
    let content = content();
    let hub = hub();
    let players = ids(1, 16);
    let mut game = Game::start(content.path(), &hub, &players);
    game.option(1, "team_size squad");
    game.ready(&players);
    told_the_start(&mut game, &players);

    // dealt in blocks of four, each block at its base
    for (i, &id) in players.iter().enumerate() {
        let t = i / 4;
        assert_eq!(
            game.feet(id),
            game.on_mark(&format!("spawn{t}")),
            "{id} at base {t}"
        );
    }
    assert_eq!(game.mobs(MobKind::Smith).len(), 4);
    // the other four bases taken away
    for t in 4..8 {
        assert_eq!(game.block(game.mark(&format!("bed{t}"))), None, "base {t}");
        let floor = game.mark(&format!("spawn{t}")) - IVec3::Y;
        assert_eq!(game.block(floor), None, "the floor of base {t}");
    }
    for t in 0..4 {
        assert!(
            game.block(game.mark(&format!("bed{t}"))).is_some(),
            "bed {t}"
        );
    }

    // a team's upgrade is for its four
    let diamond = item("diamond");
    game.give(5, diamond, 4);
    game.buy(5, SHARPNESS);
    assert_eq!(
        game.count(5, diamond),
        0,
        "Sharpness bought by the second team"
    );
}

#[test]
fn eighteen_play_three_a_team_on_six_islands() {
    let content = content();
    let hub = hub();
    // the trio at its most: six teams of three
    let players = ids(1, 18); // hygiene: the trio's most, six islands of three, asked for
                              // the first chooses the trio before the others come: no one waits as a spectator
    let mut game = Game::start(content.path(), &hub, &players[..1]);
    game.option(1, "team_size trio");
    game.join(&players[1..]);
    game.ready(&players);
    told_the_start(&mut game, &players);

    // dealt in blocks of three, each block at its base, a whole team on each island
    let islands = players.len() / 3;
    for (i, &id) in players.iter().enumerate() {
        let t = i / 3;
        assert_eq!(
            game.feet(id),
            game.on_mark(&format!("spawn{t}")),
            "{id} at base {t}"
        );
    }
    // an island and a bed for each team, the others taken away
    for t in 0..8 {
        let bed = game.block(game.mark(&format!("bed{t}")));
        assert_eq!(bed.is_some(), t < islands, "base {t}");
    }
    assert_eq!(game.mobs(MobKind::Smith).len(), islands);
}

#[test]
fn the_map_chosen_between_two_rounds_is_laid_over_the_last() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    game.ready(&[1, 2]);
    let forge = game.map.clone();
    let trim = |map: &SavedMap| map.cell(map.marks["spawn0"] - IVec3::Y).map(|b| b.id);
    assert_eq!(game.block(game.mark("spawn0") - IVec3::Y), trim(&forge));

    // the round ends: Ann breaks Bob's bed, and Bob falls
    game.break_block(1, game.mark("bed1"));
    game.kill(2, DamageSource::Void);
    game.results(&hub);
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(2);

    // waiting again: the Orchard chosen, its round starts on it
    game.option(1, "map orchard");
    game.ready(&[1, 2]);
    let orchard = saved_map("orchard");
    assert_ne!(trim(&orchard), trim(&forge), "the maps differ there");
    game.map = orchard;
    assert_eq!(game.block(game.mark("spawn0") - IVec3::Y), trim(&game.map));
    assert_eq!(game.feet(1), game.on_mark("spawn0"));
    // the middle as the Orchard has it, nothing of the Forge left there
    let map = game.map.clone();
    for x in -20..=20 {
        for z in -20..=20 {
            for y in 48..106 {
                let world = IVec3::new(x, y, z);
                let saved = map.cell(world - AT).map(|b| b.id);
                assert_eq!(game.block(world), saved, "{world}");
            }
        }
    }
}

#[test]
fn a_defender_guards_its_base_a_bug_bites_milk_spares_a_trap_and_a_compact_tower_rises() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2, 3, 4]);
    game.ready(&[1, 2, 3, 4]);
    // Ann and Bob hold the west, Cid and Dan the east
    let (west, east) = (game.on_mark("spawn0"), game.on_mark("spawn1"));
    let (iron, gold, diamond) = (item("iron_ingot"), item("gold_ingot"), item("diamond"));
    game.give(1, iron, 120 + 24 + 24);
    for ware in [DREAM_DEFENDER, BED_BUG, COMPACT_TOWER] {
        game.buy(1, ware);
    }
    for goods in ["dream_defender", "bed_bug", "compact_tower"] {
        assert_eq!(game.count(1, item(goods)), 1, "{goods} bought");
    }
    assert_eq!(game.count(1, iron), 0);

    // a Dream Defender is called at one's own base only
    let defender = item("dream_defender");
    game.stand(1, east + Vec3::new(-5.0, 0.0, 0.0));
    game.use_item(1, defender, None);
    game.tick(1);
    assert_eq!(game.count(1, defender), 1, "not at her base: kept");
    let defenders = kind("bedwars_defender");
    assert!(game.mobs(defenders).is_empty());
    game.stand(1, west);
    game.use_item(1, defender, None);
    game.tick(1);
    assert_eq!(game.count(1, defender), 0, "called");
    let [(guard, _)] = game.mobs(defenders)[..] else {
        panic!("one defender: {:?}", game.mobs(defenders));
    };
    // Bob, her teammate, by it, Cid of the east in the base: it goes at Cid, never at Bob
    game.stand(2, west + Vec3::new(1.0, 0.0, 0.0));
    game.stand(3, west + Vec3::new(5.0, 0.0, 2.0));
    game.tick(8);
    assert_eq!(game.intent(guard), MobIntent::Attack(3), "the enemy");
    // Cid gone home, it guards its base, by Bob
    game.stand(3, east);
    game.tick(8);
    assert_eq!(game.intent(guard), MobIntent::Stand, "nobody to go at");
    // drawn away from its base, it walks back
    let away = game.world_map.mobs[&guard].position + Vec3::new(8.0, 0.0, 0.0);
    game.world_map.mobs.get_mut(&guard).unwrap().position = away;
    game.tick(8);
    assert!(
        matches!(game.intent(guard), MobIntent::WalkTo(home) if home.distance(west) < 2.0),
        "{:?}",
        game.intent(guard)
    );

    // a bed bug thrown at a wall of wool: a bug comes out there and goes at the nearest enemy
    let wall = west.floor().as_ivec3() + IVec3::new(3, 0, 0);
    for up in 0..3 {
        game.place_block(1, wall + IVec3::Y * up, "orange_wool");
    }
    game.stand(1, west);
    game.look(1, Vec3::X);
    game.stand(3, west + Vec3::new(1.0, 0.0, 4.0));
    game.use_item(1, item("bed_bug"), None);
    game.tick(12);
    assert_eq!(game.count(1, item("bed_bug")), 0, "thrown");
    let bugs = kind("bedwars_bed_bug");
    let [(bug, at)] = game.mobs(bugs)[..] else {
        panic!("one bug: {:?}", game.mobs(bugs));
    };
    assert!(at.distance(west) < 4.0, "by the wall: {at}");
    assert_eq!(game.intent(bug), MobIntent::Attack(3));
    // its time over, it is gone; the defender stays
    game.tick(16 * 20);
    assert!(game.mobs(bugs).is_empty(), "the bug lives 15 s");
    assert_eq!(game.mobs(defenders).len(), 1);

    // the east sets a trap; Ann drinks a magic milk and comes in: it does not spring
    game.stand(3, east);
    game.give(3, diamond, 3);
    game.buy(3, ALARM);
    assert_eq!(game.count(3, diamond), 2);
    game.give(1, gold, 4);
    game.buy(1, MAGIC_MILK);
    game.use_item(1, item("magic_milk"), None);
    game.tick(1);
    assert_eq!(game.count(1, item("magic_milk")), 0, "drunk");
    game.stand(1, east + Vec3::new(-5.0, 0.0, 0.0));
    game.tick(25);
    game.stand(1, west);
    game.buy(3, ALARM);
    assert_eq!(
        game.count(3, diamond),
        0,
        "the first trap still waits: the second costs 2"
    );
    // the milk worn off, the first springs on her
    game.tick(30 * 20);
    game.stand(1, east + Vec3::new(-5.0, 0.0, 0.0));
    game.tick(25);
    game.stand(1, west);
    game.give(3, diamond, 2);
    game.buy(3, ALARM);
    assert_eq!(
        game.count(3, diamond),
        0,
        "one trap sprang: the third costs 2, not 3"
    );

    // the compact tower: narrow and tall, a ladder behind its user
    let feet = west + Vec3::new(2.0, 0.0, -2.0);
    game.stand(1, feet);
    game.look(1, Vec3::X);
    game.use_item(1, item("compact_tower"), None);
    game.tick(30);
    assert_eq!(game.count(1, item("compact_tower")), 0);
    let at = feet.floor().as_ivec3();
    assert_eq!(game.feet(1).y, feet.y + 6.0, "on top of its pillar");
    let wool = Some(block("orange_wool"));
    for level in 0..7 {
        for side in [IVec3::X, IVec3::Z, -IVec3::Z, -2 * IVec3::X] {
            assert_eq!(
                game.block(at + side + IVec3::Y * level),
                wool,
                "{side} at {level}"
            );
        }
        assert_eq!(
            game.block(at - IVec3::X + IVec3::Y * level),
            Some(block("ladder")),
            "the ladder at {level}"
        );
    }
    assert_eq!(
        game.block(at + IVec3::new(1, 7, 0)),
        wool,
        "a merlon in front"
    );
    assert_eq!(
        game.block(at + IVec3::new(1, 0, 1)),
        None,
        "no corner: narrow"
    );
    // what it laid is the players': it breaks for good
    game.break_block(2, at + IVec3::X);
    assert_eq!(game.block(at + IVec3::X), None);

    // the defender goes after its four minutes
    game.tick(240 * 20);
    assert!(game.mobs(defenders).is_empty(), "gone after its time");
}

#[test]
fn the_dragons_come_at_the_sudden_death_go_at_the_enemies_and_break_what_was_placed() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    game.ready(&[1, 2]);
    let west = game.on_mark("spawn0");
    // Ann's team buys the Dragon Buff: one more dragon
    game.give(1, item("diamond"), 5);
    game.buy(1, DRAGON_BUFF);
    assert_eq!(game.count(1, item("diamond")), 0, "bought");
    let dragons = kind("bedwars_dragon");
    game.skip(610);
    game.tick(10 * 20);
    assert!(
        game.mobs(dragons).is_empty(),
        "none before the sudden death"
    );
    game.tick(12 * 20);
    let all = game.mobs(dragons);
    assert_eq!(all.len(), 3, "one each, one more for the buff: {all:?}");
    // two over the west, one over the east
    let over_west = all
        .iter()
        .filter(|(_, at)| at.distance(west) < 20.0)
        .count();
    assert_eq!(over_west, 2, "{all:?}");

    // Bob comes to the west: Ann's dragons go at him, never at her
    game.stand(2, west + Vec3::new(4.0, 0.0, 0.0));
    game.tick(8);
    for (id, at) in game.mobs(dragons) {
        if at.distance(west) < 20.0 {
            assert_eq!(game.intent(id), MobIntent::Attack(2), "{at}");
        } else {
            assert_ne!(
                game.intent(id),
                MobIntent::Attack(2),
                "Bob's own dragon: {at}"
            );
        }
    }

    // a dragon over a block placed breaks it, never the map
    let placed = west.floor().as_ivec3() + IVec3::new(3, 0, 2);
    game.place_block(1, placed, "orange_wool");
    let floor = placed - IVec3::Y;
    let map_block = game.block(floor);
    assert!(map_block.is_some(), "the island under it");
    let (id, _) = game.mobs(dragons)[0];
    game.world_map.mobs.get_mut(&id).unwrap().position =
        placed.as_vec3() + Vec3::new(0.5, 1.2, 0.5);
    game.tick(8);
    assert_eq!(game.block(placed), None, "broken by the dragon");
    assert_eq!(game.block(floor), map_block, "the map stands");

    // the round ends: the dragons go
    game.kill(2, DamageSource::Player(1));
    let results = game.results(&hub);
    assert_eq!(of(&results, 1).placement, 1);
    assert!(game.mobs(dragons).is_empty(), "gone with the round");
}

#[test]
fn an_operator_breaks_a_bed_and_skips_the_clock_to_the_dragons_and_the_end() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    let skip = |game: &mut Game, args: &str| {
        let answer = game
            .mods
            .run_command(&format!("bedwars {args}"), 1, &mut game.world_map);
        answer.expect("/bedwars is the pack's")
    };
    assert!(skip(&mut game, "skip 60").contains("bedwars.command.no_round"));
    game.ready(&[1, 2]);
    for wrong in ["", "skip", "skip -3", "skip 0", "jump 30", "break"] {
        assert!(
            skip(&mut game, wrong).contains("bedwars.command.usage"),
            "{wrong}"
        );
    }
    // Bob's bed broken by Ann, the other one standing
    let beds = |game: &Game| {
        ["bed0", "bed1"]
            .map(|bed| game.block(game.mark(bed)).is_some())
            .iter()
            .filter(|&&standing| standing)
            .count()
    };
    assert_eq!(beds(&game), 2);
    assert!(skip(&mut game, "break p2").contains("bedwars.command.broken"));
    game.tick(1);
    assert_eq!(beds(&game), 1);
    assert!(skip(&mut game, "break p2").contains("bedwars.command.no_bed"));
    assert!(skip(&mut game, "break nobody").contains("bedwars.command.no_player"));
    // past 9:00: the other goes at once, as the timeline has it
    assert!(skip(&mut game, "skip 545").contains("9:0"));
    game.tick(1);
    assert_eq!(beds(&game), 0, "the beds went");
    // past 10:30: the dragons at the next tick
    let dragons = kind("bedwars_dragon");
    assert!(game.mobs(dragons).is_empty());
    skip(&mut game, "skip 90");
    game.tick(1);
    assert_eq!(game.mobs(dragons).len(), 2, "one a team");
    // past 13:00: the round ends, both teams standing
    skip(&mut game, "skip 200");
    let results = game.results(&hub);
    assert_eq!(results.len(), 2);
    assert!(game.mobs(dragons).is_empty(), "gone with the round");
}

#[test]
fn a_player_edits_its_quick_buy_in_the_shop_and_with_qb() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    game.ready(&[1, 2]);
    let qb = |game: &mut Game, args: &str| {
        let answer = game
            .mods
            .run_command(&format!("qb {args}"), 1, &mut game.world_map);
        answer.expect("/qb is the pack's")
    };
    let listed = qb(&mut game, "");
    assert!(listed.contains("1 wool, 2 stone_sword"), "{listed}");
    // a slot set by name, a team upgrade refused
    assert!(qb(&mut game, "6 dream_defender").contains("bedwars.quick.set"));
    assert!(qb(&mut game, "7 dragon_buff").contains("bedwars.quick.no_ware"));
    assert!(qb(&mut game, "16 wool").contains("bedwars.quick.usage"));
    assert!(qb(&mut game, "").contains("6 dream_defender, 7 clay"));

    // in the shop: the card of the editing, a ware picked (not bought), a slot clicked
    let iron = item("iron_ingot");
    game.give(1, iron, 40);
    game.buy(1, 1000);
    game.buy(1, 21);
    assert_eq!(game.count(1, iron), 40, "picked, not bought");
    assert_eq!(game.count(1, item("fireball")), 0);
    game.buy(1, 1003);
    game.buy(1, 1000);
    assert!(qb(&mut game, "").contains("3 fireball"));
    // done editing: a click buys again
    game.buy(1, 21);
    assert_eq!(game.count(1, item("fireball")), 1, "bought");
    // and back as it was
    qb(&mut game, "reset");
    assert!(qb(&mut game, "").contains("3 bronze_armour, 4 pickaxe"));
}

#[test]
fn a_spawn_shield_goes_when_its_player_leaves_its_base_or_strikes() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    game.ready(&[1, 2]);
    let immune = |game: &Game, id| game.world_map.players[&id].damage_immune;
    let west = game.on_mark("spawn0");

    // off its base, at once; back on it, it does not come back
    game.stand(1, GALLERY);
    game.tick(1);
    assert!(!immune(&game, 1), "left its base");
    game.stand(1, west);
    game.tick(1);
    assert!(!immune(&game, 1));

    // Bob strikes Ann, who came to his base: his shield goes with the blow
    assert!(immune(&game, 2));
    let east = game.on_mark("spawn1");
    game.stand(1, east + Vec3::new(0.0, 0.0, 1.5));
    game.world_map.players.get_mut(&1).unwrap().health = 14;
    game.tick(1);
    assert!(!immune(&game, 2), "it struck");
}
