//! The pack of the tests `bossroom` (`fixtures/packs/bossroom/`): a round of the kit in a saved
//! room, `maps/room.ron`, which its mod lays when it starts, its boss followed by the kit's
//! `BossFight`. The room stands in the chunks loaded, the players wait in it and go to its door,
//! the boss appears at its mark, and playing again puts the room back as it was saved. Its mod
//! is built by `just build-mods bossroom`.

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
    Biomes, BlockData, BlockId, ChunkMap, ItemId, MobKind, ServerMob, WorldGenSettings, WorldPreset,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow
/// (`docs/how-to/run-the-tests.md`, "A loaded machine").
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 3;

/// The lowest corner of the room in the world, as the pack lays it.
const AT: IVec3 = IVec3::new(-6, 63, -6);

fn bossroom_pack() -> PathBuf {
    let gameplay = testing::fixture("bossroom", "gameplay.wasm");
    gameplay.parent().unwrap().to_path_buf()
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

/// The room as its file holds it, read apart from the mod.
fn saved_room() -> SavedMap {
    let text = std::fs::read_to_string(bossroom_pack().join("maps/room.ron")).unwrap();
    SavedMap::parse(&text).unwrap()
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
            NetworkInstance::Game("bossroom".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("bossroom".to_string(), bossroom_pack())],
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
        let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
        let mut world_map = ServerWorldMap {
            chunks: ChunkMap::default(),
            ..Default::default()
        };
        for x in -1..=0 {
            for y in 3..=4 {
                for z in -1..=0 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        // the first call of the mod lays the room it placed when it started
        mods.events(&mut world_map);
        for &(id, name) in players {
            let player = Player::new(
                id,
                name.into(),
                Vec3::new(0.5, 80.0, 0.5),
                Default::default(),
            );
            world_map.players.insert(id, player);
            world_map
                .accounts
                .insert(id, uuid::Uuid::from_u128(0xb055 + u128::from(id)));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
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
            self.mods.tick(self.now, &mut self.world_map);
        }
    }

    /// Everyone says it is ready: the round starts 3 s later, with no intro.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.tick(3 * 20 + 2);
        assert!(self.mods.take_notices().is_empty(), "the round runs");
    }

    fn block(&self, at: IVec3) -> Option<BlockData> {
        self.world_map.chunks.get_block(at).copied()
    }

    fn feet(&self, player: u64) -> Vec3 {
        self.world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
    }

    /// The boss: the only Stumpling of the world, and its damage.
    fn boss(&mut self) -> Option<(&mut ServerMob, Vec3)> {
        self.world_map
            .mobs
            .values_mut()
            .find(|mob| mob.kind == MobKind::Stumpling)
            .map(|mob| {
                let at = mob.position;
                (mob, at)
            })
    }

    /// The results the hub got, once: (placement, won) of each player.
    fn results(&mut self, hub: &testing::FakeHub) -> Vec<(u64, bool)> {
        self.tick(2);
        let mut transfers = PendingTransfers::with_tokens();
        let start = Instant::now();
        while hub.requests("POST /v1/network/results").is_empty() {
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            assert!(start.elapsed() < WAIT_TIMEOUT, "the game ends");
            thread::sleep(Duration::from_millis(10));
        }
        let request = &hub.requests("POST /v1/network/results")[0];
        let body = request
            .split_once("\r\n\r\n")
            .map_or("", |(_, body)| body)
            .to_string();
        let results: serde_json::Value = serde_json::from_str(&body).unwrap();
        results["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|result| {
                (
                    result["placement"].as_u64().unwrap(),
                    result["won"].as_bool().unwrap(),
                )
            })
            .collect()
    }
}

#[test]
fn the_room_stands_its_boss_falls_and_playing_again_puts_it_back() {
    let content = content();
    let hub = hub();
    let room = saved_room();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // the room stands as saved, every cell of it, the players waiting on its floor
    let mut air = 0;
    for x in 0..room.size.x {
        for y in 0..room.size.y {
            for z in 0..room.size.z {
                let local = IVec3::new(x, y, z);
                let saved = room.cell(local).map(|block| block.id);
                air += usize::from(saved.is_none());
                let here = game.block(AT + local).map(|block| block.id);
                assert_eq!(here, saved, "the cell {local}");
            }
        }
    }
    assert!(air > 0 && room.blocks() > 0, "the room is hollow");
    for id in [1, 2] {
        assert_eq!(
            game.feet(id),
            Vec3::new(0.5, 64.0, -3.5),
            "{id} waits in the room"
        );
    }

    // the round: at its door, each with a sword, the boss at its mark
    game.ready(&[1, 2]);
    let door = AT.as_vec3() + room.marks["enter"].as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    for id in [1, 2] {
        assert_eq!(game.feet(id), door, "{id} is at the door");
        let swords = game.world_map.players[&id]
            .inventory
            .inner
            .values()
            .filter(|stack| stack.item_id == ItemId::IronSword)
            .count();
        assert_eq!(swords, 1, "{id} has its sword");
    }
    let lair = AT.as_vec3() + room.marks["boss"].as_vec3() + Vec3::new(0.5, 0.0, 0.5);
    let (_, at) = game.boss().expect("the boss came");
    assert!(at.distance(lair) < 1.0, "the boss stands at its mark: {at}");

    // a fight: a block of the room broken, the boss hurt, then slain
    let pillar = AT + IVec3::new(0, 1, 0);
    let pillar_block = game.block(pillar).expect("a corner of the wall");
    game.world_map.chunks.remove_block(pillar);
    let (boss, _) = game.boss().unwrap();
    boss.damage = boss.max_health() / 2;
    game.tick(1);
    assert!(game.boss().is_some(), "half hurt, it stands");
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
    let (boss, _) = game.boss().unwrap();
    boss.damage = boss.max_health();
    let results = game.results(&hub);
    assert_eq!(results, vec![(1, true), (1, true)], "both beat it");
    assert_eq!(game.block(pillar), None, "the broken pillar stays broken");

    // both play again: the room as saved, the pillar back, the old boss gone
    game.tick(20);
    for id in [1, 2] {
        let chosen = game.mods.run_command("again", id, &mut game.world_map);
        assert_eq!(chosen.as_deref(), Some(""), "everyone was told");
    }
    game.tick(1);
    assert_eq!(
        game.block(pillar).map(|b| b.id),
        Some(pillar_block.id),
        "the pillar is back"
    );
    assert!(game.boss().is_none(), "the boss of the last round is gone");
    assert_eq!(
        game.block(AT + IVec3::new(6, 0, 6)).map(|b| b.id),
        BlockId::from_name("orange_concrete"),
        "the plate under the boss"
    );
    // and a new round has its new boss
    game.ready(&[]);
    assert!(game.boss().is_some(), "a new boss came");
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}
