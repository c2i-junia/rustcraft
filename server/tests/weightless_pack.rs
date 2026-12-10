//! The Room Without Up (`games/weightless/`), the network pack as a server of the official
//! network runs it (`--network-pack weightless --ephemeral --world-type void`): its worldgen lays
//! the cube room over the void and declares the weightless zone that holds it, and its gameplay
//! plays a match of two with a hub of the tests. The players move as the simulation moves them
//! from the place the game put them, and take their hits as the simulation would have dealt
//! them. Its mods are built by `just build-mods weightless`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::gravity::Gravity;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::accessories::accessory_slots;
use shared::players::constants::DRIFT_WEIGHT;
use shared::players::game_mode::DamageSource;
use shared::players::movement::simulate_player_movement;
use shared::players::Player;
use shared::world::crystals::select_pull;
use shared::world::sky_wells::zones_of;
use shared::world::{Biomes, ChunkMap, ItemId, WorldGenSettings, WorldPreset};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/how-to/run-the-tests.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;
/// The room's inner cells, `-HALF..HALF` on x and z (`common::HALF`), and its height.
const HALF: f32 = 20.0;
const INNER: std::ops::RangeInclusive<f32> = 81.0..=121.0;

/// The folder of the pack, its mods built.
fn room_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("weightless");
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
    uuid::Uuid::from_u128(0x3e00 + u128::from(player))
}

fn item(name: &str) -> ItemId {
    ItemId::from_name(name).unwrap_or_else(|| panic!("the content defines {name}"))
}

/// An input of `actions`, the camera as the player's.
fn input(player: &Player, actions: &[NetworkAction]) -> PlayerFrameInput {
    PlayerFrameInput {
        delta_ms: 16,
        inputs: actions.iter().cloned().collect(),
        camera: player.camera_transform,
        ..Default::default()
    }
}

/// Whether `at` is inside the room, out of its walls.
fn in_room(at: Vec3) -> bool {
    at.x.abs() < HALF && at.z.abs() < HALF && INNER.contains(&at.y)
}

/// A server of The Room Without Up reporting to `hub`, with the chunks of its room and its zone,
/// and `players` come.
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
            NetworkInstance::Game("weightless".into()),
            Duration::from_millis(20),
        );
        let mut mods = Mods::start_on_network(
            Some(content),
            &[("weightless".to_string(), room_pack())],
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
        // the room and the gallery, and a chunk round them: a body held to a wall needs the
        // chunk beyond it loaded
        for x in -3..=2 {
            for y in 3..=8 {
                for z in -3..=2 {
                    let at = IVec3::new(x, y, z);
                    world_map
                        .chunks
                        .insert_chunk(at, generator.generate_chunk(at));
                }
            }
        }
        // the zones the pack declared, as the server sets them at load
        world_map.chunks.set_zones(zones_of(&mods.sky_wells()));
        mods.events(&mut world_map);
        for &(id, name) in players {
            let player = Player::new(id, name.into(), Vec3::new(0.5, 66.0, 0.5), default());
            world_map.players.insert(id, player);
            world_map.accounts.insert(id, account(id));
            world_map.mod_events.push(ModEvent::Joined(id));
        }
        mods.events(&mut world_map);
        // players only: the option Bots fills a round by default
        if let Some(&(first, _)) = players.first() {
            mods.run_command("seats off", first, &mut world_map);
        }
        let notices = mods.take_notices();
        assert!(notices.is_empty(), "the pack still runs: {notices:?}");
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
        }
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

    /// Everyone says it is ready: the match starts 3 s later, after the intro of 5.
    fn ready(&mut self, players: &[u64]) {
        for &id in players {
            let answer = self.mods.run_command("start", id, &mut self.world_map);
            assert_eq!(answer.as_deref(), Some(""), "everyone was told");
        }
        self.until("the match", 10 * 20, |game| {
            players.iter().all(|id| game.count(*id, item("bow")) > 0)
        });
        assert!(self.mods.take_notices().is_empty(), "the game runs");
    }

    fn player(&self, id: u64) -> &Player {
        &self.world_map.players[&id]
    }

    /// How many of `item` `player` has, out of its accessory slots.
    fn count(&self, player: u64, item: ItemId) -> u32 {
        self.player(player)
            .inventory
            .inner
            .iter()
            .filter(|(slot, stack)| !accessory_slots().contains(*slot) && stack.item_id == item)
            .map(|(_, stack)| stack.nb)
            .sum()
    }

    /// The accessories `player` wears.
    fn worn(&self, player: u64) -> Vec<ItemId> {
        let inventory = &self.player(player).inventory;
        accessory_slots()
            .filter_map(|slot| inventory.inner.get(&slot).map(|stack| stack.item_id))
            .collect()
    }

    /// What the world weighs on `player` where it is (`select_pull`): 0 in the zone, 1 in the
    /// world.
    fn weight(&self, player: u64) -> f32 {
        let player = self.player(player);
        select_pull(&self.world_map.chunks, player.position, player.gravity).weight
    }

    /// `striker` hits `player` for `amount`, as a blow or an arrow of the simulation would have:
    /// the next tick sees it.
    fn hit(&mut self, striker: u64, player: u64, amount: u32) {
        let target = self.world_map.players.get_mut(&player).unwrap();
        target.invulnerable_ticks = 0;
        assert!(target.hurt(amount, DamageSource::Player(striker)));
        self.tick(1);
    }

    /// The results the hub got, once: each player's account, placement, win and score.
    fn results(&mut self, hub: &testing::FakeHub) -> Vec<(String, u64, bool, i64)> {
        let mut transfers = PendingTransfers::with_tokens();
        let start = Instant::now();
        while hub.requests("POST /v1/network/results").is_empty() {
            self.tick(1);
            self.mods
                .network_answers(&mut self.world_map, &mut transfers);
            assert!(start.elapsed() < WAIT_TIMEOUT, "the match ends");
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
}

fn default() -> Transform {
    Transform::default()
}

#[test]
fn a_player_starts_weightless_in_the_room_held_to_its_wall_with_the_kit() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);

    // Waiting in the gallery under the room, out of the zone: the world's weight
    for id in 1..=2 {
        assert!(!in_room(game.player(id).position), "{id} waits outside");
        assert_eq!(game.weight(id), 1.0, "{id} waits");
    }

    game.ready(&[1, 2]);
    let (ann, bob) = (game.player(1).position, game.player(2).position);
    assert!(in_room(ann) && in_room(bob), "{ann} {bob}");
    // on opposite walls, each against its own
    let near_wall = |x: f32| HALF - x.abs() < 1.0;
    assert!(near_wall(ann.x) && near_wall(bob.x), "{ann} {bob}");
    assert!(ann.x.signum() != bob.x.signum(), "{ann} {bob}");

    for id in 1..=2 {
        // nothing weighs in the room
        assert_eq!(game.weight(id), 0.0, "{id} weighs nothing");
        // the kit: a bow, arrows and a dagger in hand, the jetpack and the boots lent, locked
        for name in ["bow", "arrow", "dagger"] {
            assert!(game.count(id, item(name)) > 0, "{id} holds {name}");
        }
        let worn = game.worn(id);
        assert!(worn.contains(&item("jetpack")), "{id}: {worn:?}");
        assert!(worn.contains(&item("magnetic_boots")), "{id}: {worn:?}");
        assert!(game.player(id).inventory.accessories_locked());

        // From where it stands, its boots catch its wall: it turns to stand on it, and stays in
        // the room
        let mut player = game.player(id).clone();
        let wall = if player.position.x < 0.0 {
            Gravity::West
        } else {
            Gravity::East
        };
        for _ in 0..30 {
            let still = input(&player, &[]);
            simulate_player_movement(&mut player, &game.world_map.chunks, &still);
        }
        assert!(player.footwork.magnetised, "{id} held");
        assert_eq!(player.gravity, wall, "{id} stands on its wall");
        assert!(in_room(player.position), "{id}: {}", player.position);
        // a jump lets go: it drifts off its wall into the room, weighing nothing
        let jump = input(&player, &[NetworkAction::Glide, NetworkAction::JumpOrFlyUp]);
        simulate_player_movement(&mut player, &game.world_map.chunks, &jump);
        let from = player.position;
        for _ in 0..20 {
            let still = input(&player, &[]);
            simulate_player_movement(&mut player, &game.world_map.chunks, &still);
        }
        assert!(
            !player.footwork.magnetised && !player.on_ground,
            "{id} let go"
        );
        assert!(
            player.drifts() && player.weight < DRIFT_WEIGHT,
            "{id} drifts"
        );
        assert!(
            player.position.x.abs() < from.x.abs(),
            "{id} drifts off its wall: {from} to {}",
            player.position
        );
    }
}

#[test]
fn a_hit_freezes_its_target_adrift_and_scores_until_a_side_wins() {
    let content = content();
    let hub = hub();
    let mut game = Game::start(content.path(), &hub, &[(1, "ann"), (2, "bob")]);
    game.ready(&[1, 2]);

    // Ann hits Bob: frozen, without his jetpack, his boots or his weapons, and his health whole
    game.hit(1, 2, 3);
    assert!(game.worn(2).is_empty(), "{:?}", game.worn(2));
    assert!(game.player(2).inventory.accessories_locked());
    assert_eq!(game.count(2, item("bow")), 0);
    assert_eq!(game.player(2).health, 20);
    // frozen, nothing more hurts him: another arrow counts for nothing
    game.hit(1, 2, 3);
    game.tick(1);
    assert_eq!(game.player(2).health, 20);
    // Ann is not frozen
    assert!(game.count(1, item("bow")) > 0);

    // a few seconds later he thaws where he floats: all given back
    game.until("Bob thaws", 10 * 20, |game| game.count(2, item("bow")) > 0);
    assert!(game.worn(2).contains(&item("jetpack")));
    assert!(game.worn(2).contains(&item("magnetic_boots")));
    // Bob hits Ann back once, then Ann hits Bob again and again, each time he thawed
    game.hit(2, 1, 2);
    game.until("Ann thaws", 10 * 20, |game| game.count(1, item("bow")) > 0);
    let start = Instant::now();
    loop {
        if hub.requests("POST /v1/network/results").is_empty() && game.count(2, item("bow")) > 0 {
            game.hit(1, 2, 2);
        }
        game.tick(1);
        if game.count(1, item("bow")) == 0 && game.count(2, item("bow")) == 0 {
            break;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "the match ends");
    }

    // Ann's side reached the hits first: she wins with its score, more than Bob's side's
    let results = game.results(&hub);
    let ann = results
        .iter()
        .find(|r| r.0 == account(1).hyphenated().to_string())
        .unwrap();
    let bob = results
        .iter()
        .find(|r| r.0 == account(2).hyphenated().to_string())
        .unwrap();
    assert!(ann.2 && !bob.2, "{results:?}");
    assert!(ann.1 < bob.1, "{results:?}");
    assert!(ann.3 > bob.3 && bob.3 >= 1, "{results:?}");
    assert!(game.mods.take_notices().is_empty(), "the pack still runs");
}
