//! The Hearths (`data/network/hearths/`), the network pack as a server of the official network
//! runs it (`--network-pack hearths --ephemeral --world-type void`): its gameplay lays its saved
//! map, `maps/hearths.ron`, in a void world, and plays a siege (two players against waves of
//! Cinderlings and the Ember Mother) or a game of teams with a hub of the tests. The mobs do not
//! move here: the tests kill them, and move the players, as the server would. Its mod is built by
//! `just build-mods hearths`.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::SavedMap;
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::players::blocks::UsedItem;
use shared::players::game_mode::{DamageSource, GameMode};
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockData, BlockDirection, BlockId, ChunkMap, ItemId, ItemStack, MobId, MobKind,
    WorldGenSettings, WorldPreset,
};

const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const SEED: u32 = 11;

/// The lowest corner of the map in the world (`common::MAP_AT`).
const AT: IVec3 = IVec3::new(-33, 48, -33);
/// Where the players wait, come back from a death, and watch once out (`common::WAITING_SPAWN`).
const GALLERY: Vec3 = Vec3::new(0.5, 89.0, 0.5);

/// The folder of the pack, its mod built.
fn hearths_pack() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/network/hearths");
    assert!(
        dir.join("gameplay.wasm").is_file(),
        "{} is not built: run just build-mods hearths",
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
    uuid::Uuid::from_u128(0x4ea7 + u128::from(player))
}

/// The map as its file holds it, read apart from the mod.
fn saved_map() -> SavedMap {
    let text = std::fs::read_to_string(hearths_pack().join("maps/hearths.ron")).unwrap();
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
    map: SavedMap,
    now: u64,
}

impl Game {
    fn start(content: &Path, hub: &testing::FakeHub, players: &[u64]) -> Self {
        let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
        let handle = NetworkHandle::new(
            link,
            NetworkInstance::Game("hearths".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("hearths".to_string(), hearths_pack())],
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
        for x in -3..=2 {
            for y in 3..=5 {
                for z in -3..=2 {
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
        let notices = mods.take_notices();
        assert!(notices.is_empty(), "the pack still runs: {notices:?}");
        Game {
            mods,
            world_map,
            map: saved_map(),
            now: 0,
        }
    }

    fn tick(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += 1;
            self.mods.set_now(self.now);
            self.mods.tick(self.now, &mut self.world_map);
            self.mods.events(&mut self.world_map);
        }
        let notices = self.mods.take_notices();
        assert!(notices.is_empty(), "the pack still runs: {notices:?}");
    }

    /// Ticks until `done`, at most `within` ticks.
    fn until(&mut self, what: &str, within: u64, done: impl Fn(&Game) -> bool) {
        for _ in 0..within {
            if done(self) {
                return;
            }
            self.tick(1);
        }
        assert!(done(self), "never {what}");
    }

    /// Everyone says it is ready: the round starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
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

    /// The players kill every mob of `kind`.
    fn kill_all(&mut self, kind: MobKind) {
        for (id, _) in self.mobs(kind) {
            self.world_map.mobs.remove(&id);
        }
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

/// The cells of `block` within `radius` columns of `around`, at its height and the one above.
fn cells_of(game: &Game, block: BlockId, around: IVec3, radius: i32) -> Vec<IVec3> {
    let mut cells = Vec::new();
    for x in -radius..=radius {
        for z in -radius..=radius {
            for y in 0..=1 {
                let at = around + IVec3::new(x, y, z);
                if game.block(at) == Some(block) {
                    cells.push(at);
                }
            }
        }
    }
    cells
}

#[test]
fn two_hold_their_hearth_through_the_waves_and_the_ember_mother() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2]);

    // the map stands as saved, the players waiting in its gallery
    for local in [
        IVec3::new(33, 16, 57),
        IVec3::new(33, 16, 33),
        IVec3::new(33, 40, 33),
    ] {
        let saved = game.map.cell(local).map(|block| block.id);
        assert!(saved.is_some(), "a block at {local}");
        assert_eq!(game.block(AT + local), saved, "the cell {local}");
    }
    assert_eq!(game.on_mark("gallery"), GALLERY);
    for id in [1, 2] {
        assert_eq!(game.feet(id), GALLERY, "{id} waits in the gallery");
    }

    // the siege: both on the island of Braise, in survival, with the kit, its Hearth lit and the
    // others cold, the Smith in his stall
    game.ready(&[1, 2]);
    let spawn = game.on_mark("spawn0");
    for id in [1, 2] {
        assert_eq!(game.feet(id), spawn, "{id} is on its island");
        assert_eq!(game.world_map.players[&id].game_mode, GameMode::Survival);
        for (name, count) in [
            ("stone_pickaxe", 1),
            ("bow", 1),
            ("arrow", 12),
            ("orange_wool", 16),
        ] {
            assert_eq!(game.count(id, item(name)), count, "{id} has its {name}");
        }
    }
    let hearth = game.mark("hearth0");
    assert_eq!(
        game.block(hearth),
        Some(block("ember_heart")),
        "the Hearth burns"
    );
    for t in 1..4 {
        let cold = game.mark(&format!("hearth{t}"));
        assert_eq!(
            game.block(cold),
            Some(block("obsidian")),
            "nobody holds {t}"
        );
    }
    let smiths = game.mobs(MobKind::Smith);
    assert_eq!(smiths.len(), 1, "one Smith for one Hearth");
    let (smith, at) = smiths[0];
    assert!(
        at.distance(game.on_mark("smith0")) < 1.0,
        "in his stall: {at}"
    );

    // his right click opens his offers
    game.mods.use_mob(1, smith, &mut game.world_map);
    assert_eq!(game.world_map.trades.open.get(&1), Some(&smith));

    // the bellows give iron, a vein two more, spent until it grows back
    game.tick(4 * 20);
    let iron = item("iron_ingot");
    assert!(game.count(2, iron) >= 1, "the bellows");
    let before = game.count(1, iron);
    let veins = cells_of(&game, block("iron_ore"), spawn.as_ivec3(), 8);
    assert_eq!(veins.len(), 4, "two veins of two blocks");
    game.break_block(1, veins[0]);
    assert_eq!(game.count(1, iron), before + 2);
    assert_eq!(game.block(veins[0]), Some(block("cobblestone")), "spent");

    // a block placed comes back to the hand when broken; one of the map is put back
    let wool = item("orange_wool");
    let above = spawn.as_ivec3() + IVec3::new(2, 0, 0);
    assert_eq!(game.block(above), None);
    game.place_block(1, above, "orange_wool");
    game.world_map
        .players
        .get_mut(&1)
        .unwrap()
        .inventory
        .inner
        .retain(|_, s| s.item_id != wool);
    game.break_block(1, above);
    assert_eq!(game.count(1, wool), 1, "given back");
    assert_eq!(game.block(above), None);
    let floor = spawn.as_ivec3() - IVec3::Y;
    let floor_block = game.block(floor).expect("the island's floor");
    game.break_block(2, floor);
    assert_eq!(game.block(floor), Some(floor_block), "the island stays");

    // the first wave, round its Hearth: three Cinderlings, which burn it
    game.until("the first wave", 30 * 20, |game| {
        !game.mobs(MobKind::Cinderling).is_empty()
    });
    let wave = game.mobs(MobKind::Cinderling);
    assert_eq!(wave.len(), 3, "three at two players");
    let centre = hearth.as_vec3() + Vec3::splat(0.5);
    for (_, at) in &wave {
        assert!(
            at.distance(centre) <= 10.0,
            "within reach of the Hearth: {at}"
        );
    }
    game.tick(3 * 20 + 1);
    // burnt, it takes coal: given at the Hearth, not elsewhere
    let coal = item("coal");
    game.give(1, coal, 2);
    game.use_item(1, coal, Some(floor));
    assert_eq!(game.count(1, coal), 2, "not aimed at the Hearth");
    game.use_item(1, coal, Some(hearth));
    assert_eq!(game.count(1, coal), 1, "the Hearth took one");

    // a player fallen into the void comes back through the gallery a few seconds later
    game.stand(2, Vec3::new(0.5, 40.0, 30.5));
    game.tick(3);
    assert!(!game.world_map.players[&2].is_dead(), "brought back");
    assert_eq!(game.feet(2), GALLERY, "in the gallery");
    assert_eq!(game.world_map.players[&2].game_mode, GameMode::Adventure);
    game.tick(4 * 20 + 1);
    assert_eq!(game.feet(2), spawn, "back on the island");
    assert_eq!(game.world_map.players[&2].game_mode, GameMode::Survival);

    // the waves beaten one after the other; the Ember Mother wakes at the forge with the fifth
    let mut sizes = vec![3];
    game.kill_all(MobKind::Cinderling);
    for wave in 2..=8 {
        game.until(&format!("wave {wave}"), 13 * 20, |game| {
            !game.mobs(MobKind::Cinderling).is_empty()
        });
        sizes.push(game.mobs(MobKind::Cinderling).len());
        if wave == 5 {
            game.tick(21);
            let mothers = game.mobs(MobKind::EmberMother);
            assert_eq!(mothers.len(), 1, "the Ember Mother wakes");
            let forge = game.on_mark("mother");
            let off = (mothers[0].1 - forge) * Vec3::new(1.0, 0.0, 1.0);
            assert!(off.length() < 1.5, "at the forge: {:?}", mothers[0].1);
        }
        game.kill_all(MobKind::Cinderling);
        if wave == 6 {
            // she falls: her embers to those who fought her
            let mother = game.mobs(MobKind::EmberMother)[0].0;
            let her = game.world_map.mobs.get_mut(&mother).unwrap();
            her.damage = her.max_health();
            game.tick(2);
            for id in [1, 2] {
                assert_eq!(game.count(id, item("mother_ember")), 3, "{id}'s embers");
            }
        }
    }
    assert_eq!(sizes, vec![3, 4, 5, 6, 7, 8, 9, 10], "one more each wave");

    // the last wave beaten with the Mother: the siege is won
    let results = game.results(&hub);
    assert_eq!(results.len(), 2);
    for id in [1, 2] {
        let result = of(&results, id);
        assert_eq!((result.placement, result.won, result.score), (1, true, 8));
        assert_eq!(result.stats["waves"], 8);
        assert_eq!(result.stats["mother"], 1);
    }

    // both play again: the map as saved, what fought gone
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(2);
    assert_eq!(
        game.block(veins[0]),
        Some(block("iron_ore")),
        "the vein is back"
    );
    for kind in [MobKind::Cinderling, MobKind::EmberMother, MobKind::Smith] {
        assert!(game.mobs(kind).is_empty(), "no {kind:?} left");
    }
}

#[test]
fn four_play_in_two_teams_until_a_hearth_is_out_and_its_team_falls() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[1, 2, 3, 4]);
    game.ready(&[1, 2, 3, 4]);

    // dealt in turn: Ann and Cid hold the south, Bob and Dan the north; east and west are cold
    let (south, north) = (game.on_mark("spawn0"), game.on_mark("spawn1"));
    for (id, spawn) in [(1, south), (2, north), (3, south), (4, north)] {
        assert_eq!(game.feet(id), spawn, "{id} on its island");
    }
    assert_eq!(game.count(2, item("light_blue_wool")), 16, "Givre's wool");
    let (braise, givre) = (game.mark("hearth0"), game.mark("hearth1"));
    for hearth in [braise, givre] {
        assert_eq!(game.block(hearth), Some(block("ember_heart")));
    }
    for t in 2..4 {
        let cold = game.mark(&format!("hearth{t}"));
        assert_eq!(game.block(cold), Some(block("obsidian")));
    }
    assert_eq!(game.mobs(MobKind::Smith).len(), 2, "a Smith on each island");

    // Cid cannot break his own Hearth
    game.break_block(3, braise);
    assert_eq!(game.block(braise), Some(block("ember_heart")), "his own");

    // while its Hearth burns, Dan killed comes back
    game.kill(4, DamageSource::Player(1));
    assert_eq!(game.feet(4), GALLERY);
    game.tick(4 * 20 + 1);
    assert_eq!(game.feet(4), north, "back on his island");

    // Bob breaks Braise's Hearth ten times: out
    for blow in 1..=10 {
        game.break_block(2, braise);
        let left = if blow < 10 { "ember_heart" } else { "obsidian" };
        assert_eq!(game.block(braise), Some(block(left)), "after {blow} blows");
    }

    // now Ann killed is out: in the gallery, for good
    game.kill(1, DamageSource::Player(2));
    assert_eq!(game.feet(1), GALLERY);
    game.tick(5 * 20);
    assert_eq!(game.feet(1), GALLERY, "she does not come back");
    assert_ne!(game.world_map.players[&1].game_mode, GameMode::Survival);

    // and Cid, the last of Braise: Givre wins
    game.kill(3, DamageSource::Void);
    let results = game.results(&hub);
    assert_eq!(results.len(), 4);
    for id in [2, 4] {
        let result = of(&results, id);
        assert_eq!((result.placement, result.won, result.score), (1, true, 100));
    }
    for id in [1, 3] {
        let result = of(&results, id);
        assert_eq!((result.placement, result.won, result.score), (2, false, 0));
    }
    assert_eq!(of(&results, 2).stats["breaks"], 10);
    assert_eq!(of(&results, 4).stats["breaks"], 0);
}
