//! The Chambers (`games/chambers/`), the network pack as a server of the official network
//! runs it (`--network-pack chambers --ephemeral --world-type void`): its worldgen lays five test
//! chambers a lane, and its gameplay races them with the portal gun.
//!
//! - Every move of every chamber, played in the chunks the worldgen made with the server's own
//!   physics (`simulate_player_actions`): the portals shot with the gun from where a player
//!   stands, then walked or fallen into, to the floor past them.
//! - A round alone: in survival with an empty build zone and the gun, its portals counted,
//!   cleared at each airlock, at a fall and at the bottom of a chute where it is stuck, its run
//!   kept as a ghost and its portals in the results.
//! - A race of three, each in its lane: no ghost, a fall back to its own airlock, the gate of the
//!   kit shutting the last one out, whose portals go.
//!
//! Its mods are built by `just build-mods chambers`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::Transform;
use server::hub::RealmLink;
use server::mods::{testing, ModEvent, ModLimits, Mods, NetworkHandle, NetworkInstance};
use server::{PendingTransfers, ServerWorldMap, WorldGenerator};
use shared::content::{install, Content};
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::blocks::CallerType;
use shared::players::game_mode::GameMode;
use shared::players::simulation::simulate_player_actions;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{
    Biomes, BlockId, ChunkMap, FaceDirection, FaceDirectionExt, ItemId, ItemStack, Portal,
    PortalColor, WorldGenSettings, WorldPreset, WorldRules,
};

/// What a wait gives up after: a hang, never a loaded machine, is that slow (`docs/how-to/run-the-tests.md`).
const WAIT_TIMEOUT: Duration = Duration::from_secs(60);
const SEED: u32 = 7;

/// The cell (0, 0, 0) of each chamber in the first lane: the first past its entry wall, at the
/// height of its entry floor (`common::Course`: each one five blocks past the end wall of the
/// last, as high as its exit door).
const ORIGINS: [IVec3; 5] = [
    IVec3::new(16, 64, 12),
    IVec3::new(16, 64, 47),
    IVec3::new(16, 61, 82),
    IVec3::new(16, 67, 120),
    IVec3::new(16, 78, 156),
];
/// How far apart along x the lanes are (`common::LANE_STRIDE`).
const LANE_STRIDE: f32 = 16.0;
/// The feet of a player in the box at the spawn (`common::WAITING_SPAWN`).
const BOX: Vec3 = Vec3::new(0.5, 65.0, 0.5);
/// The length of an input, in ms.
const FRAME_MS: u64 = 16;

/// `local` in the frame of the chamber `chamber` of the first lane, in the world.
fn at(chamber: usize, local: Vec3) -> Vec3 {
    ORIGINS[chamber].as_vec3() + local
}

/// The feet of a player in the middle of the airlock before `chamber` in `lane`
/// (`common::Course::lane_respawn`); the finish past the last.
fn airlock(lane: usize, chamber: usize) -> Vec3 {
    let local = if chamber < ORIGINS.len() {
        at(chamber, Vec3::new(5.5, 0.0, -2.5))
    } else {
        at(4, Vec3::new(5.5, 8.0, 34.5))
    };
    local + Vec3::X * LANE_STRIDE * lane as f32
}

/// The folder of the pack, its mods built.
fn chambers_pack() -> PathBuf {
    let dir = shared::paths::source_games().join("chambers");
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

/// The feet of `player`.
fn feet(world_map: &ServerWorldMap, player: u64) -> Vec3 {
    world_map.players[&player].position - Vec3::Y * PLAYER_HEIGHT / 2.0
}

/// Puts the feet of `player` at `feet`, as if it walked there.
fn put(world_map: &mut ServerWorldMap, player: u64, feet: Vec3) {
    world_map.players.get_mut(&player).unwrap().position = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
}

fn block_at(chunks: &ChunkMap, pos: Vec3) -> Option<BlockId> {
    chunks
        .get_block(pos.floor().as_ivec3())
        .map(|block| block.id)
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

/// Hands the answers of the hub to the mods until `done`.
fn wait_hub(
    mods: &mut Mods,
    world_map: &mut ServerWorldMap,
    transfers: &mut PendingTransfers,
    what: &str,
    done: impl Fn(&PendingTransfers) -> bool,
) {
    let start = Instant::now();
    loop {
        mods.network_answers(world_map, transfers);
        if done(transfers) {
            return;
        }
        assert!(start.elapsed() < WAIT_TIMEOUT, "never {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// The mods of the pack started on a network server reporting to `hub`.
fn mods(content: &Path, hub: &testing::FakeHub) -> Mods {
    let link = RealmLink::new(&hub.url, uuid::Uuid::nil(), "s3cret".into());
    let handle = NetworkHandle::new(
        link,
        NetworkInstance::Game("chambers".into()),
        Duration::from_millis(20),
    );
    let mut mods = Mods::start_on_network(
        Some(content),
        &[("chambers".to_string(), chambers_pack())],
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
    mods
}

/// The chunks of the box and of the first `lanes` lanes, as the worldgen of the pack makes them.
fn lay(mods: &mut Mods, chunks: &mut ChunkMap, lanes: usize) {
    let generator = WorldGenerator::with(SEED, &void(), Biomes::vanilla());
    let bottom = generator.underground().bottom();
    let worldgen = mods
        .worldgen(generator.terrain().clone(), SEED, bottom, Vec::new())
        .expect("the worldgen of the pack");
    let generator = Arc::new(generator.with_mods(worldgen));
    let mut at: Vec<IVec3> = (-1..=0)
        .flat_map(|x| (-1..=0).map(move |z| IVec3::new(x, 4, z)))
        .collect();
    let last_x = (16 + LANE_STRIDE as i32 * lanes as i32).div_euclid(16);
    for x in 0..=last_x {
        for y in 2..=6 {
            for z in 0..=13 {
                at.push(IVec3::new(x, y, z));
            }
        }
    }
    for chunk in at {
        if !chunks.is_chunk_loaded(chunk) {
            chunks.insert_chunk(chunk, generator.generate_chunk(chunk));
        }
    }
}

/// A runner of the moves, in the chunks of the pack: a player with the portal gun in hand, in
/// survival, none of the moves a portal makes needless.
struct Runner<'a> {
    player: Player,
    chunks: &'a mut ChunkMap,
    frame: u64,
}

impl Runner<'_> {
    fn eye(&self) -> Vec3 {
        self.player.position + Vec3::Y * 0.8
    }

    fn feet(&self) -> Vec3 {
        self.player.position - Vec3::Y * PLAYER_HEIGHT / 2.0
    }

    /// One input: `keys` held, looking from the eyes toward `toward`.
    fn input(&mut self, keys: &[NetworkAction], toward: Vec3) {
        self.frame += 1;
        let eye = self.eye();
        let input = PlayerFrameInput {
            time_ms: self.frame * FRAME_MS,
            delta_ms: FRAME_MS,
            inputs: keys.iter().cloned().collect(),
            camera: Transform::from_translation(eye).looking_at(eye + toward, Vec3::Y),
            hotbar_slot: 0,
            ..Default::default()
        };
        simulate_player_actions(&mut self.player, self.chunks, &input, CallerType::Server);
    }

    /// Stands with its feet at `feet`, `local` in the frame of `chamber`.
    fn stand(&mut self, chamber: usize, local: Vec3) {
        let feet = at(chamber, local);
        self.player.position = feet + Vec3::Y * (PLAYER_HEIGHT / 2.0 + 1e-3);
        self.player.velocity = Vec3::ZERO;
        for _ in 0..5 {
            self.input(&[], Vec3::Z);
        }
        assert!(
            self.player.on_ground && self.feet().distance(feet) < 0.05,
            "standing at {local} in chamber {chamber}: {}",
            self.feet()
        );
    }

    /// Shoots the portal of `color` at `local`, a point of a panel of `chamber`, and checks that it
    /// opened there, on the face `face`.
    fn shoot(&mut self, color: PortalColor, chamber: usize, local: Vec3, face: FaceDirection) {
        let button = match color {
            PortalColor::Blue => NetworkAction::LeftClick,
            PortalColor::Orange => NetworkAction::RightClick,
        };
        let toward = at(chamber, local) - self.eye();
        self.input(&[button], toward);
        self.input(&[], toward);
        let aimed = (at(chamber, local) - face.to_ivec3().as_vec3() * 0.5)
            .floor()
            .as_ivec3();
        let portal = self.chunks.portals().get(self.player.id, color).copied();
        assert!(
            portal.is_some_and(|p| p.face == face && p.cells().any(|cell| cell == aimed)),
            "{color:?} at {local} in chamber {chamber}: {portal:?}"
        );
    }

    /// Walks along `toward` for `frames` inputs, then lets go of the keys until it stands still.
    fn go(&mut self, toward: Vec3, frames: u32) {
        for _ in 0..frames {
            self.input(&[NetworkAction::MoveForward], toward);
        }
        self.settle(toward);
    }

    /// Lets go of the keys until it stands still on a floor.
    fn settle(&mut self, toward: Vec3) {
        for _ in 0..400 {
            self.input(&[], toward);
            if self.player.on_ground && self.player.velocity.length() < 0.01 {
                return;
            }
        }
        panic!("never landed: {}", self.feet());
    }

    /// Whether its feet stand on the floor at `level` of `chamber`, between `min` and `max`
    /// across and along it.
    fn on(&self, chamber: usize, level: f32, min: (f32, f32), max: (f32, f32)) -> bool {
        let local = self.feet() - ORIGINS[chamber].as_vec3();
        (local.y - level).abs() < 0.05
            && (min.0..max.0).contains(&local.x)
            && (min.1..max.1).contains(&local.z)
    }
}

const BLUE: PortalColor = PortalColor::Blue;
const ORANGE: PortalColor = PortalColor::Orange;

#[test]
fn every_chamber_is_crossed_with_portals_shot_and_flown_through() {
    let content = content();
    let hub = hub();
    let mut mods = mods(content.path(), &hub);
    let mut chunks = ChunkMap::default();
    lay(&mut mods, &mut chunks, 1);

    // The walls take no portal, the panels a portal each
    let plating = BlockId::from_name("portal_proof_plating").unwrap();
    let panel = BlockId::from_name("white_concrete").unwrap();
    assert_eq!(
        block_at(&chunks, at(0, Vec3::new(-0.5, 0.5, 2.5))),
        Some(plating)
    );
    assert_eq!(
        block_at(&chunks, at(0, Vec3::new(-0.5, 0.5, 6.5))),
        Some(panel)
    );
    assert!(plating.is_portal_proof());

    let mut player = Player::new(1, "runner".into(), Vec3::ZERO, Transform::default());
    player.game_mode = GameMode::Survival;
    player.inventory.inner.insert(
        0,
        ItemStack {
            item_id: ItemId::PortalGun,
            item_type: ItemId::PortalGun.get_default_type(),
            nb: 1,
        },
    );
    for forbidden in [
        &mut player.forbidden_moves.sliding,
        &mut player.forbidden_moves.mantling,
        &mut player.forbidden_moves.wall_kicking,
        &mut player.forbidden_moves.climbing,
        &mut player.forbidden_moves.blinking,
    ] {
        *forbidden = true;
    }
    let mut run = Runner {
        player,
        chunks: &mut chunks,
        frame: 0,
    };
    let (up, plus_x, minus_x, plus_z, down) = (
        FaceDirection::PlusY,
        FaceDirection::PlusX,
        FaceDirection::MinusX,
        FaceDirection::PlusZ,
        FaceDirection::MinusY,
    );

    // 1. The crossing: a portal on the wall at hand, the other through the window across the
    // chasm, walked through
    run.stand(0, Vec3::new(5.0, 0.0, 5.0));
    run.shoot(BLUE, 0, Vec3::new(0.0, 1.5, 7.0), plus_x);
    run.stand(0, Vec3::new(3.0, 0.0, 8.0));
    run.shoot(ORANGE, 0, Vec3::new(11.0, 1.5, 26.0), minus_x);
    run.stand(0, Vec3::new(1.5, 0.0, 7.0));
    run.go(Vec3::NEG_X, 30);
    assert!(
        run.on(0, 0.0, (0.0, 20.0), (11.0, 30.0)),
        "across the chasm: {}",
        run.feet()
    );

    // 2. The first fling: down the chute, out of the wall over the door, across the gap; the
    // floor of a chute is shot from its rim, leaning over it
    run.stand(1, Vec3::new(5.0, 0.0, 10.3));
    run.shoot(BLUE, 1, Vec3::new(5.0, -16.0, 11.5), up);
    run.shoot(ORANGE, 1, Vec3::new(2.0, 4.5, 0.0), plus_z);
    run.go(Vec3::Z, 15);
    assert!(
        run.on(1, -3.0, (0.0, 19.0), (11.0, 30.0)),
        "across the gap: {}",
        run.feet()
    );

    // 3. The cascade: a first fling onto the ledge, a second from it down the same well
    run.stand(2, Vec3::new(8.0, 0.0, 3.0));
    run.shoot(ORANGE, 2, Vec3::new(10.0, 13.5, 0.0), plus_z);
    run.stand(2, Vec3::new(7.0, 0.0, 8.3));
    run.shoot(BLUE, 2, Vec3::new(7.0, -10.0, 9.5), up);
    run.go(Vec3::Z, 15);
    assert!(
        run.on(2, 10.0, (5.0, 7.0), (11.0, 15.0)),
        "on the ledge: {}",
        run.feet()
    );
    run.shoot(ORANGE, 2, Vec3::new(2.0, 14.5, 0.0), plus_z);
    run.stand(2, Vec3::new(7.0, 10.0, 11.5));
    run.go(Vec3::NEG_Z, 12);
    assert!(
        run.on(2, 6.0, (0.0, 23.0), (7.0, 33.0)),
        "on the far floor: {}",
        run.feet()
    );

    // 4. The vertical corridor: out of the ceiling past the partition, seen through its slot;
    // then up the column, its floor seen through the slot at its foot
    run.stand(3, Vec3::new(3.0, 0.0, 2.5));
    run.shoot(BLUE, 3, Vec3::new(0.0, 1.5, 2.0), plus_x);
    run.stand(3, Vec3::new(8.5, 0.0, 3.0));
    run.shoot(ORANGE, 3, Vec3::new(8.5, 8.0, 9.5), down);
    run.stand(3, Vec3::new(1.5, 0.0, 2.0));
    run.go(Vec3::NEG_X, 30);
    assert!(
        run.on(3, 0.0, (0.0, 7.0), (11.0, 13.0)),
        "past the partition: {}",
        run.feet()
    );
    run.stand(3, Vec3::new(7.5, 0.0, 11.5));
    run.shoot(BLUE, 3, Vec3::new(7.5, -3.0, 19.0), up);
    run.stand(3, Vec3::new(5.0, 0.0, 13.3));
    run.shoot(ORANGE, 3, Vec3::new(5.0, -16.0, 14.5), up);
    run.go(Vec3::Z, 150);
    assert!(
        run.on(3, 11.0, (0.0, 21.0), (11.0, 31.0)),
        "up the column: {}",
        run.feet()
    );

    // 5. The finale, by the normal line: a fling onto the island, a rise to the finish
    run.stand(4, Vec3::new(5.0, 0.0, 8.3));
    run.shoot(BLUE, 4, Vec3::new(5.0, -14.0, 10.5), up);
    run.shoot(ORANGE, 4, Vec3::new(1.0, 5.5, 0.0), plus_z);
    run.go(Vec3::Z, 15);
    assert!(
        run.on(4, 0.0, (0.0, 14.0), (6.0, 23.0)),
        "on the island: {}",
        run.feet()
    );
    run.stand(4, Vec3::new(1.0, 0.0, 16.0));
    run.shoot(BLUE, 4, Vec3::new(1.0, 0.0, 20.0), up);
    run.stand(4, Vec3::new(4.0, 0.0, 17.3));
    run.shoot(ORANGE, 4, Vec3::new(4.0, -12.0, 19.0), up);
    run.go(Vec3::Z, 150);
    let finish = |run: &Runner| run.on(4, 8.0, (0.0, 23.0), (11.0, 45.0));
    assert!(finish(&run), "on the finish: {}", run.feet());

    // and by the expert line: one long fling from the deepest chute
    run.stand(4, Vec3::new(9.0, 0.0, 8.3));
    run.shoot(BLUE, 4, Vec3::new(9.0, -28.0, 10.5), up);
    run.shoot(ORANGE, 4, Vec3::new(9.0, 21.5, 0.0), plus_z);
    run.go(Vec3::Z, 15);
    assert!(finish(&run), "on the finish in one fling: {}", run.feet());
}

/// A server of The Chambers reporting to `hub`, with `players` come into the box at the spawn,
/// its round started after the countdown of 20 s and the intro of 5, the chunks of their lanes
/// made: its tick.
fn start(mods: &mut Mods, world_map: &mut ServerWorldMap, players: &[(u64, &str)]) -> u64 {
    mods.events(world_map);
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
    mods.events(world_map);
    // players only: the option Bots fills a round by default
    if let Some(&(first, _)) = players.first() {
        mods.run_command("seats off", first, world_map);
    }
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    for &(id, _) in players {
        assert_eq!(feet(world_map, id), BOX, "in the box");
    }
    let mut now = 0;
    for _ in 0..25 * 20 {
        now += 1;
        mods.tick(now, world_map);
        world_map.ghosts.tick(&world_map.players);
    }
    assert!(mods.take_notices().is_empty(), "the round started");
    lay(mods, &mut world_map.chunks, players.len());
    now
}

/// A portal of `owner` on the panel by the start of the first chamber, or across it.
fn portal(owner: u64, color: PortalColor) -> Portal {
    let (anchor, face) = match color {
        PortalColor::Blue => (IVec3::new(-1, 0, 7), FaceDirection::PlusX),
        PortalColor::Orange => (IVec3::new(11, 0, 25), FaceDirection::MinusX),
    };
    Portal {
        owner,
        color,
        anchor: ORIGINS[0] + anchor,
        face,
        up: FaceDirection::PlusY,
    }
}

#[test]
fn a_round_alone_counts_and_clears_the_portals_and_keeps_the_run_as_a_ghost() {
    let content = content();
    let hub = hub();
    let mut mods = mods(content.path(), &hub);
    let mut world_map = ServerWorldMap {
        chunks: ChunkMap::default(),
        ..Default::default()
    };
    let mut now = start(&mut mods, &mut world_map, &[(1, "ann")]);
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
            world_map.ghosts.tick(&world_map.players);
        }
    };

    // In her lane's start airlock, in survival to shoot portals but building nowhere, the gun
    // in hand; recorded for her ghost
    assert_eq!(feet(&world_map, 1), airlock(0, 0));
    assert_eq!(world_map.mod_spawns.get(&1), Some(&airlock(0, 0)));
    let ann = &world_map.players[&1];
    assert_eq!(ann.game_mode, GameMode::Survival);
    assert_eq!(ann.build_zones, Some(Vec::new()));
    assert_eq!(
        ann.inventory.inner.get(&0).map(|stack| stack.item_id),
        Some(ItemId::PortalGun)
    );
    assert!(world_map.ghosts.is_recording(1));
    let gold = BlockId::from_name("gold_block").unwrap();
    assert_eq!(
        block_at(&world_map.chunks, airlock(0, 0) - Vec3::Y * 0.5),
        Some(gold)
    );
    let mut rules = WorldRules::default();
    mods.sync_rules(&mut rules);
    for rule in ["pvp", "hunger", "fall_damage", "mob_spawning", "mantling"] {
        assert_eq!(rules.get(rule), Some(false), "{rule}");
    }

    // Two portals in the first chamber, then the blue one shot again: three placed
    tick(20, &mut mods, &mut world_map);
    let portals = world_map.chunks.portals_mut();
    portals.insert(portal(1, BLUE));
    portals.insert(portal(1, ORANGE));
    tick(1, &mut mods, &mut world_map);
    let mut moved = portal(1, BLUE);
    moved.anchor.z -= 1;
    world_map.chunks.portals_mut().insert(moved);
    tick(1, &mut mods, &mut world_map);

    // The airlock of the second chamber: its checkpoint, which clears her portals
    put(&mut world_map, 1, airlock(0, 1));
    tick(1, &mut mods, &mut world_map);
    assert_eq!(world_map.mod_spawns.get(&1), Some(&airlock(0, 1)));
    assert!(world_map.chunks.portals().get(1, BLUE).is_none());
    assert!(world_map.chunks.portals().get(1, ORANGE).is_none());

    // A portal more, then a fall into the void: back to the airlock, the portal gone
    world_map.chunks.portals_mut().insert(portal(1, ORANGE));
    tick(1, &mut mods, &mut world_map);
    put(&mut world_map, 1, at(1, Vec3::new(5.5, -21.0, 15.5)));
    tick(1, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), airlock(0, 1), "back from the fall");
    assert!(world_map.chunks.portals().get(1, ORANGE).is_none());

    // At the bottom of the chute with no portal: taken back after a while, not at once
    let bottom = at(1, Vec3::new(5.0, -16.0, 11.5));
    put(&mut world_map, 1, bottom);
    tick(10, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), bottom, "a fall through takes a tick");
    tick(40, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), airlock(0, 1), "stuck, taken back");
    assert!(mods.take_notices().is_empty(), "the pack still runs");

    // Through the airlocks to the finish: the run, from the start, goes to the hub as a ghost
    for chamber in 2..=5 {
        tick(20, &mut mods, &mut world_map);
        put(&mut world_map, 1, airlock(0, chamber));
        tick(1, &mut mods, &mut world_map);
        assert_eq!(world_map.mod_spawns.get(&1), Some(&airlock(0, chamber)));
    }
    let mut transfers = PendingTransfers::with_tokens();
    let saved = format!("PUT /v1/network/ghosts/chambers-1/{}", account(1));
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent the ghost",
        |_| !hub.requests(&saved).is_empty(),
    );
    // alone, the finish ends the round: her time first, and the portals she placed
    tick(20, &mut mods, &mut world_map);
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent the results",
        |_| !hub.requests("POST /v1/network/results").is_empty(),
    );
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    let [ann] = &results["results"].as_array().unwrap()[..] else {
        panic!("one result");
    };
    assert_eq!(ann["placement"], 1);
    assert_eq!(ann["won"], true);
    assert!(ann["time_ms"].as_u64().is_some());
    assert_eq!(ann["stats"], serde_json::json!({"portals": 4}));
    assert!(world_map.chunks.portals().get(1, BLUE).is_none());
}

#[test]
fn a_race_of_three_runs_in_three_lanes_and_shuts_the_last_one_out() {
    let content = content();
    let hub = hub();
    let mut mods = mods(content.path(), &hub);
    let mut world_map = ServerWorldMap {
        chunks: ChunkMap::default(),
        ..Default::default()
    };
    let players = [(1, "ann"), (2, "bob"), (3, "cid")];
    let mut now = start(&mut mods, &mut world_map, &players);
    let mut tick = |ticks: u64, mods: &mut Mods, world_map: &mut ServerWorldMap| {
        for _ in 0..ticks {
            now += 1;
            mods.tick(now, world_map);
            world_map.ghosts.tick(&world_map.players);
        }
    };

    // Each in the start airlock of a lane of its own; no ghost in a race of several
    let mut lanes: Vec<usize> = players
        .iter()
        .map(|&(id, _)| {
            let start = feet(&world_map, id);
            let lane = (0..3)
                .find(|&lane| airlock(lane, 0) == start)
                .unwrap_or_else(|| panic!("{id} in no start airlock: {start}"));
            assert!(!world_map.ghosts.is_recording(id));
            assert_eq!(world_map.players[&id].game_mode, GameMode::Survival);
            lane
        })
        .collect();
    let lane_of: Vec<usize> = lanes.clone();
    lanes.sort();
    lanes.dedup();
    assert_eq!(lanes.len(), 3, "a lane each");

    // Ann passes the first airlock of her lane, and falls: back to it, in her lane
    tick(20, &mut mods, &mut world_map);
    put(&mut world_map, 1, airlock(lane_of[0], 1));
    tick(1, &mut mods, &mut world_map);
    let fall = airlock(lane_of[0], 1) + Vec3::new(0.0, -25.0, 15.0);
    put(&mut world_map, 1, fall);
    tick(1, &mut mods, &mut world_map);
    assert_eq!(feet(&world_map, 1), airlock(lane_of[0], 1));

    // Cid opens a portal; Bob takes the last place of the gate: Cid is out, his portal gone
    world_map.chunks.portals_mut().insert(portal(3, BLUE));
    tick(1, &mut mods, &mut world_map);
    put(&mut world_map, 2, airlock(lane_of[1], 1));
    tick(2, &mut mods, &mut world_map);
    assert!(mods.take_notices().is_empty(), "the pack still runs");
    assert_eq!(feet(&world_map, 3), BOX, "out, watching from the box");
    assert!(world_map.chunks.portals().get(3, BLUE).is_none());

    // The two left go on to the finish of their lanes: the round ends, Cid last
    for chamber in 2..=5 {
        tick(20, &mut mods, &mut world_map);
        put(&mut world_map, 1, airlock(lane_of[0], chamber));
        put(&mut world_map, 2, airlock(lane_of[1], chamber));
        tick(1, &mut mods, &mut world_map);
    }
    let mut transfers = PendingTransfers::with_tokens();
    tick(20, &mut mods, &mut world_map);
    wait_hub(
        &mut mods,
        &mut world_map,
        &mut transfers,
        "sent the results",
        |_| !hub.requests("POST /v1/network/results").is_empty(),
    );
    let [results] = &bodies(&hub, "POST /v1/network/results")[..] else {
        panic!("the results once");
    };
    let results: serde_json::Value = serde_json::from_str(results).unwrap();
    let mut standings: Vec<(String, u64, bool)> = results["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|result| {
            (
                result["account"].as_str().unwrap().to_string(),
                result["placement"].as_u64().unwrap(),
                result["time_ms"].as_u64().is_some(),
            )
        })
        .collect();
    standings.sort();
    assert_eq!(
        standings,
        [
            (account(1).to_string(), 1, true),
            (account(2).to_string(), 1, true),
            (account(3).to_string(), 3, false),
        ]
    );
    assert!(
        hub.requests("PUT /v1/network/ghosts/").is_empty(),
        "no ghost of a race of several"
    );
}
