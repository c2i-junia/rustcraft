//! Netcode v2 end to end (`docs/rfcs/netcode-v2.md`): the real client, joined over UDP to a
//! real server on this machine, and, for the tests of the others, a second player (`RawClient`)
//! that plays as a game does.
//!
//! The server's clock is held (`ServerClock`) and the client's runs a set time a frame
//! (`TimeUpdateStrategy::ManualDuration`): at the end of each frame, once the client sent its
//! inputs, the server runs the ticks that time holds (`Lockstep`), and the client reads what they
//! sent at the start of the next. However loaded the machine, the client draws the same frames
//! of the same ticks: what the tests count is counted in frames and ticks, never in the time of
//! the machine. A frame may last from 0 to 33 ms of that time, as the frames of a game do.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use web_time::{Duration, Instant};

use bevy::input::{mouse::MouseButtonInput, ButtonState};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{PrimaryWindow, WindowEvent};
use shared::messages::{NetworkAction, PlayerStruck};
use shared::players::bow::FULL_DRAW_MS;
use shared::players::game_mode::GameMode;
use shared::players::melee::StruckKind;
use shared::players::{Inventory, Player};
use shared::world::{
    BlockId, CombatStyle, ItemId, MobAction, MobKind, WorldGenSettings, WorldPreset,
};
use shared::{
    GameFolderPaths, GameServerConfig, NewWorldSettings, REALTIME_TICKS_PER_SECOND,
    WORLD_TICKS_PER_SECOND,
};

use super::game::{aimed_cells, is_block};
use super::harness::{scaled, Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::{Acts, RawClient};
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::mob::strikes::PlayerStruckSeen;
use crate::mob::Mob;
use crate::player::ghost::Ghost;
use crate::player::hand::{HandMotion, HeldItem, ViewModel};
use crate::player::interpolation::{RemoteClock, RemoteMotion};
use crate::player::killcam::{ghost_id, Killcam};
use crate::player::model::PlayerAnimation;
use crate::player::sim_clock::SimClock;
use crate::player::smoothing::VisualErrorOffset;
use crate::player::CurrentPlayerMarker;
use crate::state::GameState;
use crate::ui::hud::hotbar::Hotbar;
use crate::world::prediction::BlockPredictionLedger;
use crate::world::ClientWorldMap;

/// The name of the second player.
const FRIEND: &str = "Friend";
/// The seed of the world of the tests.
const SEED: u32 = 1;

/// The ms of a tick of the server, the time of a frame at 60 Hz.
const TICK_MS: f64 = 1000.0 / REALTIME_TICKS_PER_SECOND as f64;

// ---------------------------------------------------------------------------------------------
// The server and the lockstep
// ---------------------------------------------------------------------------------------------

/// A server of a world of plains on this computer, without villages, dungeons nor animals, whose
/// operators are the player of the test and `FRIEND`, ticking on `clock`. It stops only with the
/// process.
fn spawn_server(clock: server::ServerClock) -> SocketAddr {
    let folder = GameFolder::new();
    let ops = [server::Entry::named("Tester"), server::Entry::named(FRIEND)];
    server::Permissions::add_operators(folder.path(), &ops).expect("the operators");
    let (socket, status) = server::acquire_local_socket_pair(IpAddr::V4(Ipv4Addr::LOCALHOST))
        .expect("the sockets of the server");
    let addr = socket.local_addr().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: folder.path().to_path_buf(),
        assets_folder_path: folder.path().join("assets"),
    };
    let config = GameServerConfig {
        world_name: "netcode".to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            // the same plains each run: a tree in the way of a sprint on one in a few
            seed: Some(SEED),
            generation: Some(WorldGenSettings {
                preset: WorldPreset::SingleBiome("plains".to_string()),
                villages: false,
                dungeons: false,
                ..Default::default()
            }),
            ..Default::default()
        },
        auth: Default::default(),
        content: Default::default(),
        mods: Default::default(),
    };
    let options = server::ServerOptions {
        network_packs: Vec::new(),
        ephemeral: true,
        telemetry: false,
        clock,
        bench: false,
        spawn_at_rim: None,
        park: None,
        habitants: false,
    };
    std::thread::spawn(move || {
        let _folder = folder;
        server::init_with_options(socket, Some(status), config, paths, None, options)
    });
    addr
}

/// The clock of the server the client is in lockstep with, and the time of the client so far.
#[derive(Resource)]
struct Lockstep {
    clock: server::ServerClock,
    /// The time of the frames of the client so far, in ns.
    elapsed_ns: u128,
    /// The ticks the server was let through.
    ticks: u64,
}

/// At the end of a frame, once the client sent its inputs: lets the server through the whole
/// ticks the time of the client holds by now, and waits until what they sent is on its way. The
/// ticks are floored as the client's fixed steps are (`SimClock::advance`): the server never
/// runs ahead of the inputs sent, which a frame of any length would starve it of.
fn tick_the_server(time: Res<Time<Real>>, mut lockstep: ResMut<Lockstep>) {
    lockstep.elapsed_ns += time.delta().as_nanos();
    let per_second = u128::from(REALTIME_TICKS_PER_SECOND);
    let due = (lockstep.elapsed_ns * per_second / 1_000_000_000) as u64;
    while lockstep.ticks < due {
        lockstep.clock.step();
        lockstep.ticks += 1;
    }
    let timeout = scaled(SERVER);
    let start = Instant::now();
    while !lockstep.clock.stepped() {
        assert!(
            start.elapsed() < timeout,
            "the server did not run its ticks within {timeout:?}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The blows the client was told of (`PlayerStruck`), in the order it was.
#[derive(Resource, Default)]
struct Struck(Vec<PlayerStruck>);

fn latch_struck(mut seen: MessageReader<PlayerStruckSeen>, mut struck: ResMut<Struck>) {
    struck
        .0
        .extend(seen.read().map(|PlayerStruckSeen(blow)| *blow));
}

/// The player of the test in the game on a server of its own, with `FRIEND` there too when
/// `friend`, both standing on the ground, the creatures of the world off. The server's clock is
/// not held yet.
struct Session {
    h: Harness,
    clock: server::ServerClock,
    friend: Option<RawClient>,
}

impl Session {
    #[track_caller]
    fn start(friend: bool) -> Self {
        let clock = server::ServerClock::default();
        let addr = spawn_server(clock.clone());
        let folder = GameFolder::new()
            .with_file("video.ron", "(render_distance: 4)")
            .with_servers(&[("Netcode", &format!("127.0.0.1:{}", addr.port()))]);
        let mut h = Harness::start(folder, Options::default());
        h.app
            .init_resource::<Struck>()
            .add_systems(Last, latch_struck);
        h.wait_for(&L::lang("home.multiplayer"), STARTUP);
        h.click(&L::lang("home.multiplayer"));
        h.join_server_card("Netcode");
        h.wait_for_game_state(GameState::Game, SERVER);
        h.wait_for(&L::marker::<Hotbar>(), SERVER);
        h.wait_until("the player on the ground", SERVER, |w| {
            me(w).is_some_and(|me| me.on_ground)
        });
        h.command("/gamerule mob_spawning false");
        let friend = friend.then(|| {
            let friend = RawClient::join(addr, 77, Some(FRIEND));
            friend.wait_ready(SERVER);
            // still, until told to act
            friend.act(Acts::default());
            h.wait_until("the friend in view", SERVER, |w| other(w).is_some());
            friend
        });
        Self { h, clock, friend }
    }

    /// Holds the server's clock, and runs the client's frames in lockstep with it, a tick a
    /// frame from now on.
    fn lockstep(&mut self) {
        self.clock.hold();
        let h = &mut self.h;
        h.world_mut().insert_resource(Lockstep {
            clock: self.clock.clone(),
            elapsed_ns: 0,
            ticks: 0,
        });
        set_frame_ms(h, TICK_MS);
        h.app
            .add_systems(Last, tick_the_server.run_if(resource_exists::<Lockstep>));
        // The inputs settle in the server's queue at the depth it aims at, which a slow start
        // left short or deep: the clock of the fixed steps no longer nudged for a second
        let mut steady = 0;
        for _ in 0..1800 {
            h.frames(1);
            if h.world().resource::<SimClock>().rate() == 1.0 {
                steady += 1;
                if steady == 60 {
                    return;
                }
            } else {
                steady = 0;
            }
        }
        panic!("the inputs never settled in the server's queue");
    }

    /// Lets the server's clock and the client's run free again.
    fn release(&mut self) {
        self.h.world_mut().remove_resource::<Lockstep>();
        self.h
            .world_mut()
            .insert_resource(TimeUpdateStrategy::Automatic);
        self.clock.release();
    }

    fn friend(&self) -> &RawClient {
        self.friend.as_ref().expect("a friend in the session")
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.release();
        }
    }
}

/// The command that puts a player's centre at `centre` (`/tp` takes its feet).
fn tp(centre: Vec3) -> String {
    let feet = centre - Vec3::Y * shared::players::PLAYER_HEIGHT / 2.0;
    format!("/tp {:.2} {:.2} {:.2}", feet.x, feet.y, feet.z)
}

/// Runs the next frames `ms` of the client's time each.
fn set_frame_ms(h: &mut Harness, ms: f64) {
    let step = Duration::from_secs_f64(ms / 1000.0);
    h.world_mut()
        .insert_resource(TimeUpdateStrategy::ManualDuration(step));
}

// ---------------------------------------------------------------------------------------------
// What the client shows
// ---------------------------------------------------------------------------------------------

/// The local player.
fn me(w: &World) -> Option<Player> {
    let mut players = w.try_query_filtered::<&Player, With<CurrentPlayerMarker>>()?;
    players.single(w).ok().cloned()
}

/// Where the local player is drawn this frame, its correction drawn away included.
fn drawn(w: &World) -> Vec3 {
    let mut players = w
        .try_query_filtered::<&Transform, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().translation
}

/// The gap of the corrections of the local player still drawn (`VisualErrorOffset`).
fn visual_error(w: &World) -> Vec3 {
    let mut players = w
        .try_query_filtered::<&VisualErrorOffset, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().0
}

/// The other player: its state, where it is drawn, and its pose then.
fn other(w: &World) -> Option<(Player, Option<Vec3>)> {
    let mut players =
        w.try_query_filtered::<(&Player, &RemoteMotion), Without<CurrentPlayerMarker>>()?;
    let (player, motion) = players.iter(w).next()?;
    Some((player.clone(), motion.shown().map(|shown| shown.position)))
}

/// The time of the server the others are drawn at this frame.
fn render_tick(w: &World) -> Option<f64> {
    let now = w.resource::<Time<Real>>().elapsed_secs_f64();
    w.resource::<RemoteClock>().render_tick(now)
}

/// How many of `item` the inventory holds.
fn count(w: &World, item: ItemId) -> u32 {
    let inventory = w.resource::<Inventory>();
    inventory
        .inner
        .values()
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum()
}

/// The hotbar slot holding `item`.
fn hotbar_slot_of(w: &World, item: ItemId) -> Option<u32> {
    let inventory = w.resource::<Inventory>();
    (0..9).find(|slot| {
        inventory
            .inner
            .get(slot)
            .is_some_and(|stack| stack.item_id == item)
    })
}

/// Selects the hotbar slot holding `item` with its number key.
#[track_caller]
fn select(h: &mut Harness, item: ItemId) {
    h.wait_until("the item in the hotbar", SERVER, |w| {
        hotbar_slot_of(w, item).is_some()
    });
    let slot = hotbar_slot_of(h.world(), item).unwrap();
    let keys = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    h.press(keys[slot as usize]);
}

/// Gives the player `count` of `item` (`/give`), and waits for them.
#[track_caller]
fn give(h: &mut Harness, item: ItemId, name: &str, count_of: u32) {
    let before = count(h.world(), item);
    h.command(&format!("/give {name} {count_of}"));
    h.wait_until("the items given", SERVER, |w| {
        count(w, item) == before + count_of
    });
}

/// Turns the camera of the local player to look along `direction`.
fn look_along(h: &mut Harness, direction: Vec3) {
    let d = direction.normalize();
    let world = h.world_mut();
    let mut cameras = world.query::<&mut CameraController>();
    let mut camera = cameras.single_mut(world).unwrap();
    camera.angle_x = (-d.x).atan2(-d.z);
    camera.angle_y = (-d.y).asin();
}

/// Turns the camera to `yaw` and `pitch` (down positive).
fn look(h: &mut Harness, yaw: f32, pitch: f32) {
    let world = h.world_mut();
    let mut cameras = world.query::<&mut CameraController>();
    let mut camera = cameras.single_mut(world).unwrap();
    camera.angle_x = yaw;
    camera.angle_y = pitch;
}

/// Presses or releases `button` over the game, for the next frame.
fn button(h: &mut Harness, button: MouseButton, state: ButtonState) {
    let w = h.world_mut();
    let mut windows = w.query_filtered::<Entity, With<PrimaryWindow>>();
    let input = MouseButtonInput {
        button,
        state,
        window: windows.single(w).unwrap(),
    };
    w.write_message(input);
    w.write_message(WindowEvent::MouseButtonInput(input));
}

/// Puts the cursor over the game, where a click reaches the world.
fn cursor_on_the_game(h: &mut Harness) {
    let center = h.center_of(&L::marker::<Hotbar>());
    h.move_cursor(center);
    h.frames(1);
}

/// The local player and the camera turned to look down at the ground a block or two ahead,
/// once it is in reach. The cell aimed at and the one a block placed there takes.
#[track_caller]
fn aim_at_the_ground(h: &mut Harness, yaw: f32) -> (IVec3, IVec3) {
    look(h, yaw, 0.9);
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    let player = world
        .query_filtered::<Entity, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap();
    h.wait_until("the ground within reach", SERVER, |w| {
        aimed_cells(w, camera, player).is_some_and(|(target, _)| {
            let centre = w.get::<Transform>(player).unwrap().translation;
            target.as_vec3().distance(centre) < 3.5
        })
    });
    h.frames(2);
    aimed_cells(h.world(), camera, player).unwrap()
}

/// The block at `position` as the client has it.
fn block(w: &World, position: IVec3) -> Option<BlockId> {
    let map = w.resource::<ClientWorldMap>();
    map.blocks.get_block(position).map(|block| block.id)
}

/// The cells around `centre` (8 blocks across, 7 high).
fn cells_around(centre: Vec3) -> Vec<IVec3> {
    let c = centre.floor().as_ivec3();
    let mut cells = Vec::new();
    for x in -4..=4 {
        for y in -3..=3 {
            for z in -4..=4 {
                cells.push(c + IVec3::new(x, y, z));
            }
        }
    }
    cells
}

/// The cells of `cells` that hold `id` now and did not in `before`.
fn new_blocks(w: &World, before: &[(IVec3, Option<BlockId>)], id: BlockId) -> Vec<IVec3> {
    before
        .iter()
        .filter(|(cell, was)| *was != Some(id) && block(w, *cell) == Some(id))
        .map(|(cell, _)| *cell)
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------------------------

/// The local player sprints and jumps across the plains with frames of 7 to 33 ms: the server
/// agrees with every step it predicted (no correction is ever drawn), and it is drawn between its
/// fixed steps, never moving more in a frame than its speed over the time of the frame. A blow of
/// the friend throws it, which no prediction foresees: the correction is drawn away over frames,
/// shrinking, never at once. A `/tp` is drawn at once, with no gap, and leaves its spells and its
/// game mode as they were.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn prediction_is_smooth_at_any_frame_rate_a_knockback_is_eased_and_a_teleport_snaps() {
    let mut s = Session::start(true);
    let start = me(s.h.world()).unwrap();
    // the friend 2.5 blocks east of the player, the player looking north
    s.friend()
        .run_command(&tp(start.position + Vec3::X * 2.5), SERVER);
    s.lockstep();
    let (h, friend) = (&mut s.h, s.friend.as_ref().unwrap());
    look(h, 0.0, 0.0);
    h.wait_until("the friend beside the player", SERVER, |w| {
        other(w).is_some_and(|(friend, _)| friend.on_ground)
    });
    cursor_on_the_game(h);

    // Sprinting north and jumping, at frames of every length
    let frame_ms = [7.0, TICK_MS, 33.0, 11.0, 25.0, TICK_MS, 3.0, 20.0];
    h.key_down(KeyCode::KeyW);
    h.key_down(KeyCode::ControlLeft);
    let mut last = drawn(h.world());
    let mut moved = 0.0;
    for frame in 0..240usize {
        let ms = frame_ms[frame % frame_ms.len()];
        set_frame_ms(h, ms);
        if frame % 40 == 10 {
            h.key_down(KeyCode::Space);
        } else if frame % 40 == 12 {
            h.key_up(KeyCode::Space);
        } else {
            h.frames(1);
        }
        let w = h.world();
        assert_eq!(
            visual_error(w),
            Vec3::ZERO,
            "frame {frame}: the server corrected a prediction on flat ground"
        );
        let now = drawn(w);
        let step = (now - last).xz().length();
        // a sprint-jump is under 8 blocks a second
        assert!(
            step <= 9.0 * ms as f32 / 1000.0 + 0.01,
            "frame {frame} of {ms} ms: drawn {step} blocks away from the last"
        );
        moved += step;
        last = now;
    }
    h.key_up(KeyCode::ControlLeft);
    h.key_up(KeyCode::KeyW);
    set_frame_ms(h, TICK_MS);
    h.frames(30);
    // some 24 blocks on the plains of `SEED`
    assert!(moved > 15.0, "the player sprinted {moved} blocks");
    assert_eq!(visual_error(h.world()), Vec3::ZERO);

    // Back beside the friend: drawn there at once, with no gap, its spells and mode kept
    let before = me(h.world()).unwrap();
    let back = start.position;
    h.command(&tp(back));
    let mut frames = 0;
    while me(h.world()).unwrap().teleport_epoch == before.teleport_epoch {
        assert_eq!(visual_error(h.world()), Vec3::ZERO);
        h.frames(1);
        frames += 1;
        assert!(frames < 600, "the teleport never came");
    }
    let after = me(h.world()).unwrap();
    assert!(
        after.position.xz().distance(back.xz()) < 1.0,
        "{} after a /tp to {back}",
        after.position
    );
    assert_eq!(
        visual_error(h.world()),
        Vec3::ZERO,
        "a teleport is drawn at once"
    );
    assert!(drawn(h.world()).xz().distance(back.xz()) < 1.0);
    assert_eq!(after.spellbook.known, before.spellbook.known);
    assert_eq!(after.game_mode, before.game_mode);
    h.wait_until("the player on the ground", SERVER, |w| {
        me(w).is_some_and(|me| me.on_ground)
    });
    h.frames(30);

    // The friend strikes the player, which is thrown: the correction is eased away
    let health = me(h.world()).unwrap().health;
    let target = me(h.world()).unwrap().eye_position();
    let eye = other(h.world()).unwrap().0.eye_position();
    friend.act(Acts {
        camera: Transform::from_translation(eye).looking_at(target, Vec3::Y),
        ..Default::default()
    });
    h.frames(5);
    friend.click();
    let mut frames = 0;
    while visual_error(h.world()) == Vec3::ZERO {
        h.frames(1);
        frames += 1;
        assert!(frames < 600, "the blow never corrected the prediction");
    }
    assert!(h
        .world()
        .resource::<Struck>()
        .0
        .iter()
        .any(|blow| blow.target == me(h.world()).unwrap().id));
    assert!(me(h.world()).unwrap().health < health, "the blow hurt");
    let mut gaps = vec![visual_error(h.world()).length()];
    while visual_error(h.world()) != Vec3::ZERO {
        h.frames(1);
        gaps.push(visual_error(h.world()).length());
        assert!(gaps.len() < 120, "the gap is never drawn away: {gaps:?}");
    }
    assert!(
        gaps.len() >= 4,
        "the correction was drawn away over {} frames only: {gaps:?}",
        gaps.len()
    );
    // a later correction of the same throw may widen it once more; never at once to nothing
    let widened = gaps.windows(2).filter(|pair| pair[1] > pair[0]).count();
    assert!(widened <= 2, "{gaps:?}");
    assert!(gaps[gaps.len() - 2] < 0.05, "{gaps:?}");
}

/// The player mines a block of dirt it holds the button on: the crack it predicts only grows,
/// whatever the server says meanwhile, and once broken the block never comes back. It then
/// places its stack of dirt as fast as the button repeats, turning between the blocks: the dirt
/// left and the blocks placed never make more than the stack, and end as the whole stack placed
/// and none left, none waiting for the server.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn mining_and_bridging_never_rewind_a_crack_resurrect_a_block_nor_give_one_back() {
    let mut s = Session::start(false);
    give(&mut s.h, ItemId::Dirt, "dirt", 4);
    s.lockstep();
    let h = &mut s.h;
    cursor_on_the_game(h);
    select(h, ItemId::Dirt);

    // A block to mine, placed with the one dirt of more than the stack
    let (_, cell) = aim_at_the_ground(h, 0.0);
    button(h, MouseButton::Right, ButtonState::Pressed);
    h.frames(1);
    button(h, MouseButton::Right, ButtonState::Released);
    h.wait_until("the dirt placed", SERVER, |w| {
        block(w, cell) == Some(BlockId::Dirt) && count(w, ItemId::Dirt) == 3
    });
    h.wait_until("the block settled", SERVER, |w| {
        !w.resource::<BlockPredictionLedger>().is_pending(cell)
    });
    h.frames(10);

    // Mined: its crack grows at each frame or holds, never goes back, until it breaks
    let progress = |w: &World| {
        w.resource::<ClientWorldMap>()
            .blocks
            .cracks()
            .progress(cell)
    };
    button(h, MouseButton::Left, ButtonState::Pressed);
    let mut cracks = vec![progress(h.world())];
    while is_block(h.world(), cell) {
        h.frames(1);
        let now = progress(h.world());
        if is_block(h.world(), cell) {
            assert!(
                now >= *cracks.last().unwrap(),
                "the crack went back: {cracks:?} then {now}"
            );
            cracks.push(now);
        }
        assert!(cracks.len() < 600, "the dirt never broke: {cracks:?}");
    }
    button(h, MouseButton::Left, ButtonState::Released);
    let grew: HashSet<u8> = cracks.iter().copied().collect();
    assert!(grew.len() >= 3, "the dirt broke at once: {cracks:?}");
    for _ in 0..120 {
        h.frames(1);
        assert!(!is_block(h.world(), cell), "the broken block came back");
    }
    assert!(!h
        .world()
        .resource::<BlockPredictionLedger>()
        .is_pending(cell));
    // its dirt may have been picked up: the stack is what is held now
    let stack = count(h.world(), ItemId::Dirt);
    assert!((3..=4).contains(&stack), "{stack} dirt");

    // Bridging: the button held, the player turning a quarter at each block
    let centre = me(h.world()).unwrap().position;
    let before: Vec<(IVec3, Option<BlockId>)> = cells_around(centre)
        .into_iter()
        .map(|cell| (cell, block(h.world(), cell)))
        .collect();
    aim_at_the_ground(h, 0.0);
    button(h, MouseButton::Right, ButtonState::Pressed);
    for frame in 0..120usize {
        look(h, (frame / 15) as f32 * std::f32::consts::FRAC_PI_2, 0.9);
        h.frames(1);
        let w = h.world();
        let placed = new_blocks(w, &before, BlockId::Dirt).len() as u32;
        let left = count(w, ItemId::Dirt);
        assert!(
            left + placed <= stack,
            "frame {frame}: {left} dirt left and {placed} placed of {stack}"
        );
    }
    button(h, MouseButton::Right, ButtonState::Released);
    h.wait_until("the stack placed", SERVER, |w| {
        count(w, ItemId::Dirt) == 0 && new_blocks(w, &before, BlockId::Dirt).len() as u32 == stack
    });
    h.frames(120);
    let placed = new_blocks(h.world(), &before, BlockId::Dirt);
    assert_eq!(placed.len() as u32, stack, "no block placed past the stack");
    assert_eq!(count(h.world(), ItemId::Dirt), 0, "no dirt given back");
    let ledger = h.world().resource::<BlockPredictionLedger>();
    assert!(placed.iter().all(|cell| !ledger.is_pending(*cell)));
}

/// A block placed in the frame the player turns to adventure, a mode the server learns before
/// the click and the client after it, is predicted, refused by the server and taken back with
/// its dirt: no ghost is left, and the dirt is never more than the player had. Once the client
/// knows the mode, a click places nothing at all. At no frame does the client show both the
/// ghost and its dirt given back. The player of `s`, in survival, holds 2 dirt; the click is in
/// the phase `phase` of the world ticks, among the real-time ticks.
fn a_refused_placement_is_taken_back(s: &mut Session, phase: u64) {
    let h = &mut s.h;
    cursor_on_the_game(h);
    select(h, ItemId::Dirt);
    let (_, ghost) = aim_at_the_ground(h, std::f32::consts::PI);
    assert!(!is_block(h.world(), ghost));
    // the click in its phase of the world ticks: the frames up to it are as many in each round
    let every = REALTIME_TICKS_PER_SECOND / WORLD_TICKS_PER_SECOND;
    while h.world().resource::<Lockstep>().ticks % every != phase {
        h.frames(1);
    }
    h.press(KeyCode::KeyT);
    h.type_text("/gamemode adventure");
    // the frames of Enter take no time: the server runs no tick before the click's, and learns
    // of the mode only with the click on its way
    set_frame_ms(h, 0.0);
    h.press(KeyCode::Enter);
    set_frame_ms(h, TICK_MS);
    button(h, MouseButton::Right, ButtonState::Pressed);
    h.frames(1);
    button(h, MouseButton::Right, ButtonState::Released);
    // (the dirt held, the ghost drawn) at each frame
    let mut shown = Vec::new();
    while me(h.world()).unwrap().game_mode != GameMode::Adventure || shown.len() < 60 {
        h.frames(1);
        let drawn = block(h.world(), ghost) == Some(BlockId::Dirt);
        let left = count(h.world(), ItemId::Dirt);
        shown.push((left, drawn));
        assert!(left <= 2, "{left} dirt of 2: {shown:?}");
        assert!(shown.len() < 600, "the client never learned the mode");
    }
    assert!(
        shown.iter().any(|(_, drawn)| *drawn),
        "the client predicted the block before it knew the mode"
    );
    assert!(
        shown
            .iter()
            .all(|&(left, drawn)| left + u32::from(drawn) <= 2),
        "dirt given back while its ghost is drawn: {shown:?}"
    );
    h.wait_until("the ghost taken back", SERVER, |w| {
        block(w, ghost).is_none()
            && count(w, ItemId::Dirt) == 2
            && !w.resource::<BlockPredictionLedger>().is_pending(ghost)
    });
    h.frames(60);
    assert_eq!(block(h.world(), ghost), None, "the ghost came back");
    assert_eq!(count(h.world(), ItemId::Dirt), 2);

    // Known to the client, the mode places nothing at all
    for _ in 0..3 {
        button(h, MouseButton::Right, ButtonState::Pressed);
        h.frames(1);
        button(h, MouseButton::Right, ButtonState::Released);
        for _ in 0..20 {
            h.frames(1);
            assert_eq!(block(h.world(), ghost), None, "a refused block was drawn");
            assert_eq!(count(h.world(), ItemId::Dirt), 2);
        }
    }
}

/// The server restates the cell of a refused click at the real-time tick that acknowledges it
/// (`broadcast_block_changes_system`): at no frame does the client show the dirt given back by
/// that acknowledgement beside the ghost, whatever the phase of the world ticks. One session
/// for every phase, the player back in survival between them.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_refused_placement_never_shows_its_dirt_given_back_beside_its_ghost() {
    let mut s = Session::start(false);
    give(&mut s.h, ItemId::Dirt, "dirt", 2);
    s.lockstep();
    for phase in 0..REALTIME_TICKS_PER_SECOND / WORLD_TICKS_PER_SECOND {
        if phase > 0 {
            s.h.command("/gamemode survival");
            s.h.wait_until("the player back in survival", SERVER, |w| {
                me(w).is_some_and(|me| me.game_mode == GameMode::Survival)
            });
        }
        a_refused_placement_is_taken_back(&mut s, phase);
    }
}

/// The friend walks, crouches and swings beside the player: it is drawn on the clock of the
/// server as the client follows it (`RemoteClock`), which only goes forward, a tick a frame at
/// 60 Hz, and the friend drawn never moves more in a frame than it walks, crouched when it
/// crouches, swinging when it swings. Its blows land, and are told (`PlayerStruck`): a hit, then
/// one the raised shield of the player parries. An arrow the player shoots flies, drawn a little
/// farther at each frame, until it sticks.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_friend_is_drawn_smoothly_crouching_swinging_and_striking_and_an_arrow_flies_smoothly() {
    let mut s = Session::start(true);
    give(&mut s.h, ItemId::Shield, "shield", 1);
    give(&mut s.h, ItemId::Bow, "bow", 1);
    give(&mut s.h, ItemId::Arrow, "arrow", 4);
    let start = me(s.h.world()).unwrap().position;
    // the friend 2.5 blocks east of the player, looking north
    s.friend().run_command(&tp(start + Vec3::X * 2.5), SERVER);
    // a sword in its first slot, the one it holds: its blows hurt, a bare hand only shoves
    s.friend().run_command("/give iron_sword 1", SERVER);
    s.lockstep();
    let (h, friend) = (&mut s.h, s.friend.as_ref().unwrap());
    h.wait_until("the friend beside the player", SERVER, |w| {
        other(w).is_some_and(|(friend, at)| {
            friend.on_ground && at.is_some_and(|at| at.xz().distance(friend.position.xz()) < 0.01)
        })
    });
    cursor_on_the_game(h);

    // Walking north, then crouching, then swinging at the air
    let north = Transform::from_translation(other(h.world()).unwrap().0.eye_position())
        .looking_to(Vec3::NEG_Z, Vec3::Y);
    let acts = |keys: Vec<NetworkAction>| Acts {
        keys,
        camera: north,
        hotbar_slot: 0,
    };
    let mut ticks = vec![render_tick(h.world()).unwrap()];
    let mut last = other(h.world()).unwrap().1.unwrap();
    let (mut walked, mut crouched, mut swung) = (0.0, false, false);
    let mut swings = 0;
    for frame in 0..240usize {
        match frame {
            0 => friend.act(acts(vec![NetworkAction::MoveForward])),
            100 => friend.act(acts(vec![NetworkAction::SneakOrFlyDown])),
            160 => friend.act(acts(Vec::new())),
            170 | 200 => {
                friend.click();
                swings += 1;
            }
            _ => {}
        }
        h.frames(1);
        let w = h.world();
        let tick = render_tick(w).unwrap();
        let (friend, at) = other(w).unwrap();
        let at = at.unwrap();
        let step = at.xz().distance(last.xz());
        // a walk is 4.3 blocks a second: under 0.1 block a frame
        assert!(
            step < 0.1,
            "frame {frame}: the friend drawn {step} blocks away from the last frame"
        );
        walked += step;
        last = at;
        crouched |= friend.is_sneaking;
        swung |= friend.is_swinging;
        let advanced = tick - ticks.last().unwrap();
        assert!(
            (0.0..=2.0).contains(&advanced),
            "frame {frame}: the time drawn went from {} to {tick}",
            ticks.last().unwrap()
        );
        ticks.push(tick);
    }
    assert_eq!(friend.clicks_sent(), swings);
    assert!(walked > 2.0, "the friend walked {walked} blocks");
    assert!(crouched, "the friend was never drawn crouched");
    assert!(swung, "the friend was never drawn swinging");
    // a tick a frame, on average, once the clock is locked
    let locked = &ticks[60..];
    let rate = (locked.last().unwrap() - locked[0]) / (locked.len() - 1) as f64;
    assert!(
        (0.9..1.1).contains(&rate),
        "the time drawn ran {rate} ticks a frame"
    );

    // The player beside the friend, which strikes it: once open, then on its raised shield
    let (there, _) = other(h.world()).unwrap();
    let epoch = me(h.world()).unwrap().teleport_epoch;
    h.command(&tp(there.position - Vec3::X * 2.5));
    h.wait_until("the player beside the friend", SERVER, |w| {
        me(w).is_some_and(|me| me.teleport_epoch != epoch && me.on_ground)
    });
    h.frames(30);
    let (drawn_friend, at) = other(h.world()).unwrap();
    let mine = me(h.world()).unwrap();
    look_along(h, at.unwrap() - mine.position);
    let striker = Transform::from_translation(drawn_friend.eye_position())
        .looking_at(mine.eye_position(), Vec3::Y);
    friend.act(Acts {
        camera: striker,
        ..Default::default()
    });
    friend.click();
    h.wait_until("the blow told", SERVER, |w| {
        w.resource::<Struck>()
            .0
            .iter()
            .any(|blow| blow.target == mine.id)
    });
    let first = *h.world().resource::<Struck>().0.last().unwrap();
    assert_eq!(first.striker, drawn_friend.id);
    assert!(
        matches!(first.kind, StruckKind::Plain | StruckKind::Critical),
        "{first:?}"
    );
    // its invulnerability over, the shield up
    h.frames(40);
    select(h, ItemId::Shield);
    button(h, MouseButton::Right, ButtonState::Pressed);
    h.wait_until("the shield raised", SERVER, |w| {
        me(w).is_some_and(|me| shared::players::shield::is_raised(&me))
    });
    h.frames(10);
    let told = h.world().resource::<Struck>().0.len();
    friend.click();
    h.wait_until("the parry told", SERVER, |w| {
        w.resource::<Struck>().0.len() > told
    });
    let parried = *h.world().resource::<Struck>().0.last().unwrap();
    assert!(
        matches!(parried.kind, StruckKind::Parried | StruckKind::ShieldDown),
        "{parried:?}"
    );
    button(h, MouseButton::Right, ButtonState::Released);
    h.frames(5);

    // An arrow shot ahead, at the ground, is drawn on its way, a little farther each frame
    select(h, ItemId::Bow);
    look(h, std::f32::consts::PI, 0.3);
    h.frames(5);
    button(h, MouseButton::Right, ButtonState::Pressed);
    h.wait_until("the bow fully drawn", SERVER, |w| {
        me(w).is_some_and(|me| me.bow_draw_ms == FULL_DRAW_MS)
    });
    let arrows = |w: &World| -> Vec<(MobAction, Vec3)> {
        let mut mobs = w.try_query::<(&Mob, &Transform)>().unwrap();
        mobs.iter(w)
            .filter(|(mob, _)| mob.kind == MobKind::Arrow)
            .map(|(mob, at)| (mob.action, at.translation))
            .collect()
    };
    button(h, MouseButton::Right, ButtonState::Released);
    h.wait_until("the arrow in flight", SERVER, |w| !arrows(w).is_empty());
    let mut path = vec![arrows(h.world())[0].1];
    loop {
        h.frames(1);
        let (action, at) = arrows(h.world())[0];
        if action == MobAction::Idle {
            break;
        }
        path.push(at);
        assert!(path.len() < 300, "the arrow never stuck");
    }
    assert!(
        path.len() >= 3,
        "the arrow was drawn in {} frames",
        path.len()
    );
    let steps: Vec<f32> = path
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .collect();
    let longest = steps.iter().copied().fold(0.0, f32::max);
    let heading = (path[path.len() - 1] - path[0]).xz().normalize();
    assert!(
        path.windows(2)
            .all(|pair| (pair[1] - pair[0]).xz().dot(heading) >= -1e-3),
        "the arrow was drawn going back: {path:?}"
    );
    // no frame draws it farther than three frames of its flight would take it
    let total: f32 = steps.iter().sum();
    assert!(
        longest <= 3.0 * total / steps.len() as f32 + 0.05,
        "a jump of {longest} on a path of {total} over {} frames: {steps:?}",
        steps.len()
    );
}

/// Under crossing blades, the friend guards with its sword: its body shows it, the blade across
/// it, and lowers it again. It then slays the player, whose killcam shows the sword in the hands
/// of the friend, whose eyes it looks out of, and gives the player its own hands back.
#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn the_guard_of_the_friend_is_seen_and_the_killcam_holds_its_sword() {
    let mut s = Session::start(true);
    s.h.command("/gamerule combat crossed");
    let start = me(s.h.world()).unwrap().position;
    s.friend().run_command(&tp(start + Vec3::X * 2.5), SERVER);
    s.friend().run_command("/give diamond_sword 1", SERVER);
    s.lockstep();
    let (h, friend) = (&mut s.h, s.friend.as_ref().unwrap());
    h.wait_until("the friend beside the player, armed", SERVER, |w| {
        let mut held = w
            .try_query_filtered::<&HeldItem, Without<CurrentPlayerMarker>>()
            .unwrap();
        let armed = held
            .iter(w)
            .any(|held| held.item() == Some(ItemId::DiamondSword));
        armed
            && me(w).is_some_and(|me| me.combat == CombatStyle::Crossed)
            && other(w).is_some_and(|(friend, at)| {
                friend.on_ground
                    && at.is_some_and(|at| at.xz().distance(friend.position.xz()) < 0.01)
            })
    });
    let mine = me(h.world()).unwrap();
    let (there, _) = other(h.world()).unwrap();
    look_along(h, there.position - mine.position);
    let acts = |keys: Vec<NetworkAction>| Acts {
        keys,
        camera: Transform::from_translation(there.eye_position())
            .looking_at(mine.eye_position(), Vec3::Y),
        hotbar_slot: 0,
    };
    let guard = |w: &World| {
        let mut bodies = w
            .try_query_filtered::<&PlayerAnimation, (With<Player>, Without<CurrentPlayerMarker>)>()
            .unwrap();
        bodies.single(w).unwrap().guard
    };
    friend.act(acts(Vec::new()));
    h.frames(30);
    assert_eq!(guard(h.world()), 0.0);
    h.snapshot("guard_lowered");
    friend.act(acts(vec![NetworkAction::RightClick]));
    h.wait_until("the guard of the friend seen", SERVER, |w| guard(w) > 0.95);
    h.snapshot("guard_raised");
    friend.act(acts(Vec::new()));
    h.wait_until("the guard lowered", SERVER, |w| guard(w) == 0.0);

    // Struck until it falls
    for _ in 0..40 {
        if me(h.world()).unwrap().is_dead() {
            break;
        }
        friend.click();
        h.frames(50);
        // thrown back by the blow: brought back in reach
        if !me(h.world()).unwrap().is_dead() {
            h.command(&tp(mine.position));
            h.frames(10);
        }
    }
    let hand = |w: &World| {
        let mut hands = w
            .try_query_filtered::<(&HandMotion, &InheritedVisibility), With<ViewModel>>()
            .unwrap();
        let (motion, seen) = hands.single(w).unwrap();
        motion.shown.filter(|_| seen.get())
    };
    h.wait_until("the sword of the killer in the killcam", SERVER, |w| {
        w.resource::<Killcam>().plays() && hand(w) == Some(ItemId::DiamondSword)
    });
    h.snapshot("killcam_sword");
    let mut swung = false;
    while h.world().resource::<Killcam>().plays() {
        let w = h.world();
        let mut ghosts = w.try_query::<(&Ghost, &PlayerAnimation)>().unwrap();
        let swings = ghosts
            .iter(w)
            .any(|(ghost, body)| ghost.id == ghost_id(there.id) && body.swing.is_some());
        if swings && !swung {
            swung = true;
            h.frames(5);
            h.snapshot("killcam_blow");
        }
        h.frames(1);
    }
    assert!(swung, "the killcam never showed a blow of the killer");
    h.frames(2);
    assert_eq!(hand(h.world()), None, "the dead player has no hand");
}
