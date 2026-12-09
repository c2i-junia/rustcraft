//! Skyblock (`data/network/skyblock/`), the network pack as a server of the official network runs
//! it (`--network-pack skyblock --ephemeral --world-type void`): its gameplay lays its saved map,
//! `maps/skyblock.ron`, in a void world, and plays a round with a hub of the tests. The liquids
//! flow here as on a server (`server::LiquidFlow`), so that the stone generator of each island
//! really forms its cobblestone; nothing picks up what is broken, so the tests give the players
//! what they sell. Its mod is built by `just build-mods skyblock`.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::SavedMap;
use server::{LiquidFlow, PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::game_mode::{DamageSource, GameMode};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, ItemId, ItemStack, MobKind,
    WorldGenSettings, WorldPreset,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/TESTING.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 13;

/// The lowest corner of the map in the world (`common::MAP_AT`).
const AT: IVec3 = IVec3::new(-60, 56, -60);
/// Where the players wait, on Le Comptoir (`common::WAITING_SPAWN`).
const COMPTOIR: Vec3 = Vec3::new(0.5, 65.0, 0.5);
/// The ores the forge makes (`common::ORES`, but the cobblestone).
const ORES: [&str; 6] = [
    "coal_ore",
    "copper_ore",
    "iron_ore",
    "tin_ore",
    "gold_ore",
    "diamond_ore",
];

/// The ids of the shop's offers (`common::shop::Ware`).
const SELL_COBBLESTONE: u32 = 1;
const DIRT: u32 = 32;
const COW: u32 = 37;
const FORGE: u32 = 51;
const EXPANSION: u32 = 52;
const WINDS: u32 = 53;
const DIAMOND_BLOCK: u32 = 63;

fn skyblock_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/skyblock");
    assert!(
        dir.join("gameplay.wasm").is_file(),
        "{} is not built: run just build-mods skyblock",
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

fn hub() -> testing::FakeHub {
    testing::FakeHub::start(|route| match route {
        "PUT /v1/network/phase" => (204, String::new()),
        "POST /v1/network/results" => (200, r#"{"credited":[]}"#.into()),
        _ => (404, r#"{"error":"not_found","message":"No."}"#.into()),
    })
}

fn account(player: u64) -> uuid::Uuid {
    uuid::Uuid::from_u128(0x5c7b + u128::from(player))
}

fn saved_map() -> SavedMap {
    let text = std::fs::read_to_string(skyblock_pack().join("maps/skyblock.ron")).unwrap();
    SavedMap::parse(&text).unwrap()
}

fn block(name: &str) -> BlockId {
    BlockId::from_name(name).unwrap()
}

fn item(name: &str) -> ItemId {
    ItemId::from_name(name).unwrap()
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
    flow: LiquidFlow,
    map: SavedMap,
    now: u64,
}

impl Game {
    fn start(content: &Path, hub: &testing::FakeHub, players: &[u64]) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("skyblock".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("skyblock".to_string(), skyblock_pack())],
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
        for x in -5..=4 {
            for y in 2..=5 {
                for z in -5..=4 {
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
                COMPTOIR + Vec3::Y * PLAYER_HEIGHT / 2.0,
                Default::default(),
            );
            world_map.players.insert(id, player);
            world_map.accounts.insert(id, account(id));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
        let notices = mods.take_notices();
        assert!(notices.is_empty(), "the pack still runs: {notices:?}");
        Game {
            mods,
            world_map,
            flow: LiquidFlow::default(),
            map: saved_map(),
            now: 0,
        }
    }

    /// `ticks` ticks of the server: the mods, then the flow of the liquids, whose changes are
    /// then sent (taken) as a server does.
    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
            self.mods.events(&mut self.world_map);
            self.flow.tick(&mut self.world_map.chunks);
            self.world_map.chunks.take_changed_blocks();
        }
        let notices = self.mods.take_notices();
        assert!(notices.is_empty(), "the pack still runs: {notices:?}");
    }

    fn command(&mut self, player: u64, command: &str) -> Option<String> {
        let answer = self.mods.run_command(command, player, &mut self.world_map);
        self.tick(1);
        answer
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(8 * 20 + 1);
    }

    fn mark(&self, name: &str) -> IVec3 {
        AT + self.map.marks[name]
    }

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

    fn mobs(&self, kind: MobKind) -> Vec<shared::world::MobId> {
        self.world_map
            .mobs
            .iter()
            .filter(|(_, mob)| mob.kind == kind)
            .map(|(&id, _)| id)
            .collect()
    }

    fn break_block(&mut self, player: u64, at: IVec3) -> BlockId {
        let block = self.world_map.chunks.remove_block(at).expect("a block").id;
        self.world_map.mod_events.push(ModEvent::BlockBroken {
            player,
            pos: at,
            block,
        });
        self.tick(1);
        block
    }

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

    fn buy(&mut self, player: u64, id: u32) {
        let answer = self.command(player, &format!("buy {id}"));
        assert!(answer.is_some(), "/buy is the pack's");
    }

    /// The generator's cell `gen` mined, then the ticks until the flow fills it again: what it
    /// holds then.
    fn mine_generator(&mut self, player: u64, gen: IVec3) -> BlockId {
        self.break_block(player, gen);
        self.formed(gen)
    }

    /// The ticks until the generator's cell `gen`, empty or flowing, holds a block: that block.
    fn formed(&mut self, gen: IVec3) -> BlockId {
        let lava = block("lava");
        if let Some(id) = self.block(gen).filter(|&id| id != lava) {
            return id;
        }
        for _ in 0..200 {
            self.tick(1);
            match self.block(gen) {
                None => {}
                Some(id) if id == lava => {}
                // the forge sees it at the next tick of the mod
                Some(_) => {
                    self.tick(1);
                    return self.block(gen).expect("formed");
                }
            }
        }
        panic!("the generator at {gen} formed nothing in 10 s");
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

fn of(results: &[Result], player: u64) -> &Result {
    results
        .iter()
        .find(|result| result.account == account(player).to_string())
        .unwrap_or_else(|| panic!("a result for {player}: {results:?}"))
}

/// The cell beside `at`, on its four sides, that holds `id`.
fn beside(game: &Game, at: IVec3, id: BlockId) -> IVec3 {
    [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
        .into_iter()
        .map(|d| at + d)
        .find(|&c| game.block(c) == Some(id))
        .unwrap_or_else(|| panic!("nothing of {id:?} beside {at}"))
}

#[test]
fn two_islands_mine_their_generator_trade_upgrade_build_and_the_richest_wins() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);

    // the map stands as saved, the players waiting on Le Comptoir
    assert_eq!(game.on_mark("comptoir"), COMPTOIR);
    for name in ["comptoir", "spawn0", "spawn5", "gen3"] {
        let local = game.map.marks[name] - IVec3::Y;
        let saved = game.map.cell(local).map(|block| block.id);
        assert!(saved.is_some(), "a block under {name}");
        assert_eq!(game.block(AT + local), saved, "under {name}");
    }
    for id in [1, 2] {
        assert_eq!(game.feet(id), COMPTOIR, "{id} waits on Le Comptoir");
    }

    // a short round, an island each
    assert!(game.command(1, "option length short").is_some());
    game.ready(&[1, 2]);
    let start = game.now;
    let (home, other) = (game.on_mark("spawn0"), game.on_mark("spawn1"));
    assert_eq!(game.feet(1), home);
    assert_eq!(game.feet(2), other);
    for id in [1, 2] {
        assert_eq!(game.world_map.players[&id].game_mode, GameMode::Survival);
        for (kit, n) in [
            ("wooden_pickaxe", 1),
            ("rye", 3),
            ("oak_sapling", 1),
            ("compost", 2),
        ] {
            assert_eq!(game.count(id, item(kit)), n, "{id}'s {kit}");
        }
    }
    // the islands nobody holds are taken away for the round
    for t in 2..8 {
        let under = game.mark(&format!("spawn{t}")) - IVec3::Y;
        assert_eq!(game.block(under), None, "island {t} gone");
    }
    let farmers = game.mobs(MobKind::Farmer);
    assert_eq!(farmers.len(), 2, "a merchant on each island");
    for id in &farmers {
        assert!(game.world_map.mobs[id].pinned, "held at his counter");
    }

    // the generator: lava flows into the mined cell and hardens into cobblestone, never into
    // obsidian, its lava source kept
    let (cobblestone, lava, water) = (block("cobblestone"), block("lava"), block("water"));
    let gen = game.mark("gen0");
    assert_eq!(game.block(gen), Some(cobblestone));
    let source = beside(&game, gen, lava);
    let pool = gen - IVec3::Y;
    assert_eq!(game.block(pool), Some(water));
    for _ in 0..3 {
        assert_eq!(game.mine_generator(1, gen), cobblestone, "no forge: stone");
        assert_eq!(game.block(source), Some(lava));
    }
    // what it yields goes to the miner's hand (what pops out of the cell sinks into its water)
    assert_eq!(
        game.count(1, item("cobblestone")),
        3,
        "mined with the wooden pickaxe"
    );

    // the basin is kept: out of the build zone, and put back when a bucket empties it
    let player = &game.world_map.players[&1];
    assert!(player.may_build_at(gen), "the cell is mined");
    assert!(!player.may_build_at(pool) && !player.may_build_at(source));
    assert!(!player.may_build_at(game.mark("shop0")), "nor the stall");
    for cell in [pool, source] {
        game.world_map.chunks.remove_block(cell);
        game.tick(1);
    }
    assert_eq!(game.block(pool), Some(water));
    assert_eq!(game.block(source), Some(lava));
    // a cobblestone placed in the cell is no ore: given back
    game.break_block(1, gen);
    game.place_block(1, gen, "cobblestone");
    assert_ne!(game.block(gen), Some(cobblestone), "taken back");
    // (the harness places without taking from the hand: three mined, one more, one given back)
    assert_eq!(game.count(1, item("cobblestone")), 5, "given back");

    // the merchant's shop opens on a right click, with every ware of the content
    game.mods.use_mob(1, farmers[0], &mut game.world_map);
    game.mods.use_mob(1, farmers[1], &mut game.world_map);
    game.tick(1);

    // a sale, a purchase, a refusal, and too far from the merchant
    let coin = item("sky_coin");
    game.stand(1, game.mark("shop0").as_vec3() + Vec3::new(2.5, 0.0, 0.5));
    game.give(1, item("cobblestone"), 16);
    game.buy(1, SELL_COBBLESTONE);
    assert_eq!(game.count(1, coin), 2, "16 cobblestone sold");
    assert_eq!(game.count(1, item("cobblestone")), 5, "the ones mined");
    game.buy(1, DIRT);
    assert_eq!(game.count(1, item("dirt")), 8, "dirt bought");
    assert_eq!(game.count(1, coin), 0);
    game.buy(1, FORGE);
    assert_eq!(game.count(1, item("furnace")), 0, "too poor: nothing");
    game.give(1, coin, 8);
    game.stand(1, COMPTOIR);
    game.buy(1, FORGE);
    assert_eq!(game.count(1, coin), 8, "too far from the merchant");
    game.stand(1, home);

    // an animal comes to the island
    game.give(1, coin, 12);
    game.buy(1, COW);
    assert_eq!(game.mobs(MobKind::Cow).len(), 1, "a cow called");

    // the forge to its top: the generator's stone turns to ore, mined and counted
    game.give(1, coin, 8 + 20 + 40 + 70 - 8);
    for _ in 0..4 {
        game.buy(1, FORGE);
    }
    assert_eq!(game.count(1, coin), 0, "Forge I to IV bought");
    let ores: Vec<BlockId> = ORES.iter().map(|name| block(name)).collect();
    let formed = game.formed(gen);
    assert!(
        formed == cobblestone || ores.contains(&formed),
        "formed again after the one taken back: {formed:?}"
    );
    let mut forged = 0;
    for _ in 0..16 {
        let formed = game.mine_generator(1, gen);
        assert!(
            formed == cobblestone || ores.contains(&formed),
            "{formed:?}"
        );
        forged += usize::from(ores.contains(&formed));
        assert_eq!(game.block(source), Some(lava));
    }
    assert!(forged >= 3, "half of it ore at the forge IV: {forged}");

    // Expansion widens the zone
    let far = IVec3::new(65, 70, 0);
    assert!(!game.world_map.players[&1].may_build_at(far));
    game.give(1, coin, 15);
    game.buy(1, EXPANSION);
    assert!(game.world_map.players[&1].may_build_at(far), "radius 14");
    assert!(
        !game.world_map.players[&2].may_build_at(far),
        "not the other's"
    );

    // the level: what is placed counts, the map's blocks broken take nothing
    let spot = home.floor().as_ivec3() + IVec3::new(1, 0, 0);
    game.give(1, coin, 160);
    game.buy(1, DIAMOND_BLOCK);
    game.buy(1, DIAMOND_BLOCK);
    assert_eq!(game.count(1, item("diamond_block")), 2, "from the showcase");
    game.place_block(1, spot, "diamond_block");
    game.place_block(1, spot + IVec3::Y, "diamond_block");
    game.place_block(1, spot + 2 * IVec3::Y, "cobblestone");
    game.break_block(1, spot + 2 * IVec3::Y);
    game.break_block(1, home.floor().as_ivec3() - IVec3::Y);
    game.place_block(2, other.floor().as_ivec3() + IVec3::Y, "cobblestone");

    // a fall under the islands: back home with what it carries, no death
    let dirt = game.count(1, item("dirt"));
    game.stand(1, Vec3::new(52.5, 30.0, 0.5));
    game.tick(2);
    assert_eq!(game.feet(1), home, "the winds brought it back");
    assert_eq!(game.count(1, item("dirt")), dirt);
    assert_eq!(game.world_map.players[&1].game_mode, GameMode::Survival);

    // a death comes back on its island
    let dying = game.world_map.players.get_mut(&2).unwrap();
    assert!(dying.hurt(1000, DamageSource::Void));
    game.tick(3);
    assert_eq!(game.feet(2), other, "respawned on its island");

    // the short round ends at 10 minutes: Ann's island first, level 9 with the milestones First
    // forge and Homestead (50 each) reached by themselves
    game.tick(start + 10 * 60 * 20 - 40 - game.now);
    assert!(
        hub.requests("POST /v1/network/results").is_empty(),
        "still playing 2 s before the end"
    );
    game.tick(40);
    let results = game.results(&hub);
    let ann = of(&results, 1);
    assert_eq!((ann.placement, ann.won, ann.score), (1, true, 900));
    assert_eq!(ann.stats["level"], 9);
    assert_eq!(ann.stats["challenges"], 2);
    assert_eq!(ann.stats["orders"], 0);
    assert!(ann.stats["ores"].as_i64().unwrap() >= 1, "{:?}", ann.stats);
    assert_eq!(ann.stats["coins"], 2);
    let bob = of(&results, 2);
    assert_eq!((bob.placement, bob.won, bob.score), (2, false, 1));
    assert_eq!(bob.stats["level"], 0);

    // both play again: the map as saved, every island back, the merchants gone
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(2);
    assert_eq!(game.block(spot), None, "the diamond gone");
    assert_eq!(game.block(gen), Some(cobblestone));
    let under = game.mark("spawn5") - IVec3::Y;
    assert!(game.block(under).is_some(), "island 5 back");
    assert!(game.mobs(MobKind::Farmer).is_empty());
}

#[test]
fn a_pair_shares_an_island_and_its_upgrades() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2, 3]);
    assert!(game.command(1, "option team_size duo").is_some());
    game.ready(&[1, 2, 3]);
    // dealt in blocks: Ann and Bob on the first island, Cid alone across the middle
    let (home, other) = (game.on_mark("spawn0"), game.on_mark("spawn1"));
    assert_eq!(game.feet(1), home);
    assert_eq!(game.feet(2), home);
    assert_eq!(game.feet(3), other);
    assert_eq!(game.mobs(MobKind::Farmer).len(), 2);

    // Bob's Expansion is Ann's too, and the points of both count for their island
    let far = IVec3::new(65, 70, 0);
    game.stand(2, game.mark("shop0").as_vec3() + Vec3::new(2.5, 0.0, 0.5));
    game.give(2, item("sky_coin"), 15);
    game.buy(2, EXPANSION);
    assert!(game.world_map.players[&1].may_build_at(far));
    let spot = home.floor().as_ivec3() + IVec3::new(1, 0, 0);
    game.place_block(1, spot, "iron_block");
    game.place_block(2, spot + IVec3::Y, "iron_block");

    // the Fertile winds grow the island's rye and its saplings, worth nothing to the level
    game.give(2, item("sky_coin"), 12 + 30);
    game.buy(2, WINDS);
    game.buy(2, WINDS);
    assert_eq!(game.count(2, item("sky_coin")), 0, "Fertile winds I and II");
    let rye = spot + IVec3::Z;
    let sapling = spot - 3 * IVec3::Z;
    game.place_block(1, rye, "rye_sprout");
    game.place_block(1, sapling, "oak_sapling");
    game.tick(10 * 20);
    assert_eq!(game.block(rye), Some(block("young_rye")), "a gust, a stage");

    // the round ends at 15 minutes, the length by default: the pair's island first, its two
    // iron blocks and Homestead
    game.tick(15 * 60 * 20);
    let results = game.results(&hub);
    assert_eq!(game.block(rye), Some(block("ripe_rye")));
    assert_eq!(game.block(sapling), Some(block("oak_log")), "a tree grew");
    assert_eq!(
        game.block(sapling + 5 * IVec3::Y),
        Some(block("oak_leaves"))
    );
    for id in [1, 2] {
        let r = of(&results, id);
        assert_eq!((r.placement, r.won, r.score), (1, true, 120 + 50), "{id}");
        assert_eq!(r.stats["level"], 1);
    }
    assert_eq!(of(&results, 3).placement, 2);
}

/// The ids of the challenges (`common::challenges`), the order's offer (`common::timeline`) and
/// the travelling merchant's wares.
const STONECUTTER: u32 = 101;
const FARMER: u32 = 104;
const SMITH: u32 = 107;
const ORDER_OFFER: u32 = 200;
const IRON_PICKAXE: u32 = 72;
const HALF_FORGE: u32 = 75;
/// The orders of the first slot (`common::timeline::ORDERS`, stage 0): their id, what they
/// ask, and the reward of the first.
const FIRST_ORDERS: [(u32, &str, u32, (&str, u32)); 3] = [
    (1, "cobblestone", 32, ("sky_coin", 12)),
    (2, "oak_log", 4, ("apple_sapling", 2)),
    (3, "oak_planks", 16, ("sky_coin", 12)),
];

impl Game {
    /// The ticks until the second `secs` of the round begun at the tick `start`.
    fn tick_to(&mut self, start: u64, secs: u64) {
        let at = start + secs * 20;
        assert!(at >= self.now, "the second {secs} is past");
        self.tick(at - self.now);
    }

    /// The items lying within `radius` blocks across of `at`.
    fn lying(&self, at: Vec3, radius: f32) -> usize {
        self.world_map
            .dropped_items
            .positions()
            .filter(|p| Vec3::new(p.x - at.x, 0.0, p.z - at.z).length() <= radius)
            .count()
    }

    /// `player` at its merchant's counter.
    fn at_counter(&mut self, player: u64, team: usize) {
        let shop = self.mark(&format!("shop{team}"));
        let island = self.on_mark(&format!("spawn{team}"));
        // two blocks from the merchant, toward the spawn of its island
        let toward = (island - shop.as_vec3()).normalize() * 2.0;
        self.stand(
            player,
            shop.as_vec3() + Vec3::new(0.5, 0.0, 0.5) + toward.with_y(0.0),
        );
    }
}

/// The order of the first slot that `player`, holding what each asks, delivered: the one whose
/// items went.
fn delivered(game: &mut Game, player: u64) -> (u32, &'static str, u32, (&'static str, u32)) {
    for &(_, name, count, _) in &FIRST_ORDERS {
        game.give(player, item(name), count);
    }
    for &(id, ..) in &FIRST_ORDERS {
        game.buy(player, ORDER_OFFER + id);
    }
    let taken: Vec<_> = FIRST_ORDERS
        .iter()
        .filter(|&&(_, name, count, _)| game.count(player, item(name)) < count)
        .collect();
    let [&order] = &taken[..] else {
        panic!("one order delivered by {player}: {taken:?}");
    };
    order
}

#[test]
fn challenges_orders_and_the_events_of_a_round() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);
    assert!(game.command(1, "option length short").is_some());
    game.ready(&[1, 2]);
    let start = game.now;
    let home = game.on_mark("spawn0");

    // the shop opens on its tab of the challenges
    let farmers = game.mobs(MobKind::Farmer);
    game.mods.use_mob(1, farmers[0], &mut game.world_map);
    game.tick(1);

    // a delivery: 64 cobblestone for the Stonecutter, its reward given, once only
    game.at_counter(1, 0);
    let (coin, cobblestone) = (item("sky_coin"), item("cobblestone"));
    game.give(1, cobblestone, 64);
    game.buy(1, STONECUTTER);
    assert_eq!(game.count(1, cobblestone), 0, "delivered");
    assert_eq!(game.count(1, coin), 8, "its reward");
    game.give(1, cobblestone, 64);
    game.buy(1, STONECUTTER);
    assert_eq!(game.count(1, cobblestone), 64, "done once per island");
    // the Artisan stays locked while four Novice are not done
    game.give(1, item("iron_ingot"), 8);
    game.buy(1, SMITH);
    assert_eq!(game.count(1, item("iron_ingot")), 8, "locked");

    // milestones reach themselves: a furnace placed, Forge I bought, and the level 1 they make
    let spot = home.floor().as_ivec3() + IVec3::new(1, 0, 0);
    game.place_block(1, spot, "furnace");
    game.give(1, item("rye"), 16);
    game.buy(1, FARMER);
    assert_eq!(game.count(1, item("carrot")), 4, "the Farmer's carrots");
    game.buy(1, FORGE);
    assert_eq!(
        game.count(1, coin),
        0,
        "Forge I for the coins of the Stonecutter"
    );
    game.tick(25);
    assert_eq!(
        game.count(1, item("torch")),
        8,
        "First fire: a furnace placed"
    );
    assert_eq!(game.count(1, item("compost")), 2 + 4, "First forge");
    assert_eq!(
        game.count(1, item("dirt")),
        16,
        "Homestead: the island at level 1"
    );
    // four of the Novice open the Artisan: the Smith takes his iron now
    game.buy(1, SMITH);
    assert_eq!(game.count(1, item("iron_ingot")), 0);
    assert_eq!(game.count(1, item("water_bucket")), 1);
    game.tick(25);
    assert_eq!(game.count(1, item("dirt")), 16, "Homestead once");

    // the first order, posted at 1:20 of a short round: Bob's island first, Ann's second
    game.tick_to(start, 79);
    game.at_counter(2, 1);
    game.give(2, item("oak_log"), 4);
    game.buy(2, ORDER_OFFER + 2);
    assert_eq!(game.count(2, item("oak_log")), 4, "no order yet");
    game.tick_to(start, 82);
    let (_, name, count, (reward, n)) = delivered(&mut game, 2);
    assert_eq!(game.count(2, item(name)), 0, "Bob's {name}");
    assert!(
        game.count(2, item(reward)) >= n,
        "the rare reward of the first"
    );
    let (_, second, ..) = delivered(&mut game, 1);
    assert_eq!(second, name, "the same order");
    assert_eq!(
        game.count(1, item("apple_sapling")),
        0,
        "no reward for the second"
    );
    // taken twice, it is closed: Bob cannot deliver again
    game.give(2, item(name), count);
    for &(id, ..) in &FIRST_ORDERS {
        game.buy(2, ORDER_OFFER + id);
    }
    assert_eq!(game.count(2, item(name)), count, "closed");

    // the Starfall at 2:40, for 30 s: stars on every island
    let tops = [game.on_mark("spawn0"), game.on_mark("spawn1")];
    game.tick_to(start, 150);
    assert_eq!(game.lying(tops[0], 9.0), 0, "no star yet");
    game.tick_to(start, 175);
    for top in tops {
        assert!(
            game.lying(top, 9.0) >= 5,
            "stars fell: {}",
            game.lying(top, 9.0)
        );
    }

    // the travelling merchant at 5:00, for 90 s: an iron pickaxe, Forge II at half price
    game.tick_to(start, 290);
    game.give(1, coin, 20);
    game.at_counter(1, 0);
    game.buy(1, IRON_PICKAXE);
    assert_eq!(game.count(1, coin), 20, "not there yet");
    game.tick_to(start, 305);
    game.buy(1, IRON_PICKAXE);
    game.buy(1, HALF_FORGE);
    assert_eq!(game.count(1, item("iron_pickaxe")), 1);
    assert_eq!(
        game.count(1, coin),
        0,
        "10 for the pickaxe, 10 for Forge II"
    );
    game.tick(25);
    assert_eq!(game.count(1, coin), 10, "the Bellows: Forge II");
    game.tick_to(start, 395);
    game.buy(1, IRON_PICKAXE);
    assert_eq!(game.count(1, coin), 10, "the merchant went on");

    // the Fertile winds for everyone at 6:40: Ann's rye grows, though she has no winds
    let rye = spot + IVec3::Z;
    game.place_block(1, rye, "rye_sprout");
    game.tick_to(start, 412);
    assert_ne!(game.block(rye), Some(block("rye_sprout")), "a gust grew it");

    // the round ends at 10 minutes: the challenges and the orders count, and their stats
    game.tick_to(start, 600);
    let results = game.results(&hub);
    let ann = of(&results, 1);
    // Stonecutter, First fire, Farmer, First forge, Homestead (50 each), Smith and Bellows (100
    // each), the furnace (5), the order second (50)
    assert_eq!(ann.score, 5 * 50 + 2 * 100 + 5 + 50, "{:?}", ann.stats);
    assert_eq!(ann.stats["challenges"], 7);
    assert_eq!(ann.stats["orders"], 1);
    let bob = of(&results, 2);
    // the order first (100) and Homestead
    assert_eq!(bob.score, 100 + 50);
    assert_eq!(
        (
            bob.stats["challenges"].as_i64(),
            bob.stats["orders"].as_i64()
        ),
        (Some(1), Some(1))
    );
}
