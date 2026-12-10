//! Pictures of the giants in the game (`docs/rfcs/giants.md`), for a human to look at: each
//! family at two sizes, on a server of a world of one biome, fighting a player of a raw client
//! (its prey, drawn beside it for scale) up to its death. The server's clock is held and let
//! through a tick at a time, a frame of the client after each, its clock running as the
//! server's: each picture shows the moment of the fight it is named after, however slow the
//! machine draws. The test's own client is the camera, in Creative, which no giant takes as its
//! prey; a raw client in Creative, the keeper, summons the giants (`/giant`) and fells them
//! (`/giant kill`).
//!
//! Saved with `UI_SNAPSHOTS=1` in `target/ui-snapshots/e2e__giants__<test>/`. Nothing is
//! asserted of what they show: a scene that cannot be played (no slope for a behemoth to run
//! into) is told and passed.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::giants::GiantPose;
use shared::world::hostiles::Difficulty;
use shared::world::{
    BlockHitbox, BlockId, BlockTransparency, MobKind, ToolKind, WorldGenSettings, WorldPreset,
};
use shared::{GameFolderPaths, GameServerConfig, NewWorldSettings, WORLD_TICK_RATIO};

use super::harness::{scaled, Harness, Options, SERVER, STARTUP};
use super::locator::Locator as L;
use super::raw_client::{Acts, RawClient};
use super::seed::GameFolder;
use crate::camera::CameraController;
use crate::mob::Mob;
use crate::player::hand::ViewModelFrame;
use crate::state::GameState;
use crate::ui::hud::boss::BossBarRoot;
use crate::world::rendering::graphics::ShaderQuality;
use crate::world::ClientWorldMap;

/// How many raw clients may play a prey in a test: each is an operator of the server, to take
/// itself where its scene wants it (`/tp`).
const PREYS: u64 = 24;

/// The farthest the camera stands from what it looks at, in blocks: farther, the fog of the
/// render distance hides the ground about a big giant, which seems to float.
const SIGHT: f32 = 150.0;

/// The name of the `n`-th prey.
fn prey_name(n: u64) -> String {
    format!("Prey{n}")
}

/// A server of a new world of `seed` of the one biome `biome`, Easy, writing nothing, its
/// players the test's client, the keeper and the preys, all operators, on `clock`.
fn spawn_world(seed: u32, biome: &str, clock: server::ServerClock) -> SocketAddr {
    let folder = GameFolder::new();
    let ops: Vec<server::Entry> = ["Tester".to_string(), "Keeper".to_string()]
        .into_iter()
        .chain((1..=PREYS).map(prey_name))
        .map(server::Entry::named)
        .collect();
    server::Permissions::add_operators(folder.path(), &ops).expect("the operators");
    let (socket, status) = server::acquire_local_socket_pair(IpAddr::V4(Ipv4Addr::LOCALHOST))
        .expect("the sockets of the server");
    let addr = socket.local_addr().unwrap();
    let paths = GameFolderPaths {
        game_folder_path: folder.path().to_path_buf(),
        assets_folder_path: folder.path().join("assets"),
    };
    let config = GameServerConfig {
        world_name: "Giants".to_string(),
        is_solo: false,
        solo_host: None,
        saves: None,
        max_render_distance: shared::DEFAULT_MAX_RENDER_DISTANCE,
        max_players: shared::MAX_PLAYERS,
        new_world: NewWorldSettings {
            seed: Some(seed),
            generation: Some(WorldGenSettings {
                preset: WorldPreset::SingleBiome(biome.to_string()),
                villages: false,
                dungeons: false,
                deep: true,
                ..Default::default()
            }),
            game_mode: Some(GameMode::Survival),
            difficulty: Some(Difficulty::Easy),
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

/// What the client shows of the giant nearest to a point.
#[derive(Clone, Debug)]
struct Seen {
    /// The bottom-centre of its box.
    feet: Vec3,
    /// Its front and its right, along the ground.
    forward: Vec3,
    right: Vec3,
    pose: GiantPose,
    poses: u8,
    size: f32,
    /// Its scale against its model as built, and how slowly it plays its attacks
    /// (`Giant::tempo`).
    scale: f32,
    tempo: f32,
}

impl Seen {
    /// A point `ahead` sizes before it, `right` sizes to its right and `up` sizes above its feet.
    fn at(&self, ahead: f32, right: f32, up: f32) -> Vec3 {
        self.feet + (self.forward * ahead + self.right * right + Vec3::Y * up) * self.size
    }

    /// The world ticks `seconds` of a clip last for it (`fight::ticks`).
    fn ticks(&self, seconds: f32) -> u32 {
        (seconds * self.tempo * shared::WORLD_TICKS_PER_SECOND as f32).round() as u32
    }
}

/// Whether a giant may stand on `id`, as the server's `crush::is_soft` tells: not a plant, a
/// leaf, wood, glass or what breaks at a touch.
fn holds_up(id: BlockId) -> bool {
    !matches!(id.get_hitbox(), BlockHitbox::None)
        && !id.is_glass()
        && !id.is_mined_faster_by(ToolKind::Axe)
        && !id.is_mined_faster_by(ToolKind::Hoe)
        && id.get_hardness().is_some_and(|hardness| hardness > 0.2)
}

/// A server of one biome, the test's client as its camera, the keeper, and the prey.
struct Stage {
    h: Harness,
    clock: server::ServerClock,
    held: bool,
    addr: SocketAddr,
    camera: Entity,
    keeper: RawClient,
    /// Where the test's client came into the world.
    origin: Vec3,
    /// The preys made so far; the one in play.
    preys: u64,
    prey: Option<RawClient>,
}

impl Stage {
    /// A server of a world of `seed` of the one biome `biome`, at noon in clear weather, the
    /// test's client in it in Creative with its camera free, and the keeper.
    fn open(seed: u32, biome: &str) -> Self {
        server::testing::generation_at_full_priority();
        let clock = server::ServerClock::default();
        let addr = spawn_world(seed, biome, clock.clone());
        let folder = GameFolder::new()
            .with_file("video.ron", "(render_distance: 16)")
            .with_servers(&[("Giants", &format!("127.0.0.1:{}", addr.port()))]);
        // with the physical sky, the water and the shading of a player's game
        let options = Options {
            shaders: Some(ShaderQuality::High),
            ..Options::default()
        };
        let mut h = Harness::start(folder, options);
        h.wait_for(&L::lang("home.multiplayer"), STARTUP);
        h.click(&L::lang("home.multiplayer"));
        h.join_server_card("Giants");
        h.wait_for_game_state(GameState::Game, SERVER);
        let keeper = RawClient::join(addr, 900, Some("Keeper"));
        keeper.wait_ready(SERVER);
        for command in ["/gamemode creative", "/time set day", "/weather clear"] {
            keeper.run_command(command, SERVER);
        }
        h.command("/gamemode creative");
        let world = h.world_mut();
        let camera = world
            .query_filtered::<Entity, With<CameraController>>()
            .single(world)
            .unwrap();
        world.entity_mut(camera).remove::<CameraController>();
        let mut stage = Self {
            h,
            clock,
            held: false,
            addr,
            camera,
            keeper,
            origin: Vec3::ZERO,
            preys: 0,
            prey: None,
        };
        stage.settle();
        stage.origin = stage.player();
        stage
    }

    /// Runs frames, the server free, until no chunk came for 3 s.
    fn settle(&mut self) {
        assert!(!self.held);
        let mut last = (usize::MAX, Instant::now());
        while last.1.elapsed().as_secs_f64() < 3. {
            self.h.frames(1);
            let held = self
                .h
                .world()
                .resource::<ClientWorldMap>()
                .blocks
                .chunk_positions()
                .count();
            if held != last.0 {
                last = (held, Instant::now());
            }
        }
    }

    /// Where the test's client stands.
    fn player(&mut self) -> Vec3 {
        let world = self.h.world_mut();
        let mut players =
            world.query_filtered::<&Transform, With<crate::player::CurrentPlayerMarker>>();
        players.single(world).unwrap().translation
    }

    /// The height of the ground the client holds at `x`, `z`: the top of the highest cell a
    /// giant stands on (`holds_up`).
    fn ground(&self, x: f32, z: f32) -> Option<f32> {
        let map = &self.h.world().resource::<ClientWorldMap>().blocks;
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        (-64..320)
            .rev()
            .find(|&y| {
                map.get_block(IVec3::new(x, y, z))
                    .is_some_and(|block| holds_up(block.id))
            })
            .map(|y| (y + 1) as f32)
    }

    /// The height above the highest block of any kind at `x`, `z`, leaves and trunks too.
    fn top(&self, x: f32, z: f32) -> Option<f32> {
        let map = &self.h.world().resource::<ClientWorldMap>().blocks;
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        (-64..320)
            .rev()
            .find(|&y| map.get_block(IVec3::new(x, y, z)).is_some())
            .map(|y| (y + 1) as f32)
    }

    /// Whether the column at `x`, `z` is open to the sky above its ground: nothing above it,
    /// a player standing there seen from afar.
    fn open_sky(&self, x: f32, z: f32) -> bool {
        let map = &self.h.world().resource::<ClientWorldMap>().blocks;
        let Some(ground) = self.ground(x, z) else {
            return false;
        };
        let (x, z) = (x.floor() as i32, z.floor() as i32);
        (ground as i32..320).all(|y| map.get_block(IVec3::new(x, y, z)).is_none())
    }

    /// The feet of a player standing at the open spot nearest to `near` along the ground, within
    /// `within` blocks; on the ground at `near` when none is open.
    fn spot(&self, near: Vec3, within: f32) -> Vec3 {
        let centre = near.xz().floor() + Vec2::splat(0.5);
        let reach = within.ceil() as i32;
        let mut best: Option<(f32, Vec2)> = None;
        for dx in -reach..=reach {
            for dz in -reach..=reach {
                let at = centre + Vec2::new(dx as f32, dz as f32);
                let distance = at.distance(centre);
                if distance > within || best.is_some_and(|(nearest, _)| nearest <= distance) {
                    continue;
                }
                if self.open_sky(at.x, at.y) {
                    best = Some((distance, at));
                }
            }
        }
        let at = best.map_or(centre, |(_, at)| at);
        let y = self.ground(at.x, at.y).unwrap_or(near.y);
        Vec3::new(at.x, y, at.y)
    }

    /// What the client shows of the giant nearest to the test's player, if it shows one.
    fn seen(&mut self) -> Option<Seen> {
        let from = self.player();
        let world = self.h.world_mut();
        let mut mobs = world.query::<(&Mob, &Transform)>();
        mobs.iter(world)
            .filter_map(|(mob, transform)| {
                let giant = mob.giant.as_ref()?;
                let half = mob.kind.size().y * mob.scale / 2.0;
                let forward = (transform.rotation * Vec3::Z)
                    .with_y(0.0)
                    .normalize_or(Vec3::Z);
                Some(Seen {
                    feet: transform.translation - Vec3::Y * half,
                    forward,
                    right: Vec3::new(-forward.z, 0.0, forward.x),
                    pose: giant.pose,
                    poses: giant.poses,
                    size: giant.size,
                    scale: giant.scale(mob.kind),
                    tempo: giant.tempo(mob.kind),
                })
            })
            .min_by(|a, b| {
                let (a, b) = (a.feet.distance(from), b.feet.distance(from));
                a.total_cmp(&b)
            })
    }

    /// The giant the client shows.
    #[track_caller]
    fn giant(&mut self) -> Seen {
        self.seen().expect("a giant in view")
    }

    /// Where the client shows the boulder in flight, if one flies.
    fn boulder(&mut self) -> Option<Vec3> {
        let world = self.h.world_mut();
        let mut mobs = world.query::<(&Mob, &Transform)>();
        mobs.iter(world)
            .find(|(mob, _)| mob.kind == MobKind::Boulder)
            .map(|(_, transform)| transform.translation)
    }

    /// Whether the client shows the prey in play dead, or shows it not.
    fn prey_down(&mut self) -> bool {
        let name = prey_name(self.preys);
        let world = self.h.world_mut();
        let mut players = world.query::<&Player>();
        !players
            .iter(world)
            .any(|player| player.name == name && !player.is_dead())
    }

    fn hold(&mut self) {
        self.clock.hold();
        self.held = true;
    }

    fn release(&mut self) {
        self.clock.release();
        self.held = false;
        self.h
            .world_mut()
            .insert_resource(TimeUpdateStrategy::Automatic);
    }

    /// Lets `ticks` world ticks of the held server through, `per_frame` of them before each frame
    /// of the client, whose clock runs as much.
    fn run(&mut self, ticks: u32, per_frame: u32) {
        assert!(self.held);
        let mut left = ticks;
        while left > 0 {
            let now = left.min(per_frame.max(1));
            left -= now;
            for _ in 0..now * WORLD_TICK_RATIO as u32 {
                self.clock.step();
            }
            let timeout = scaled(SERVER);
            let start = Instant::now();
            while !self.clock.stepped() {
                assert!(start.elapsed() < timeout, "the server did not tick");
                std::thread::sleep(Duration::from_millis(1));
            }
            let seconds = now as f32 * shared::WORLD_TICK_SECS;
            self.h
                .world_mut()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
                    seconds,
                )));
            self.h.frames(1);
        }
    }

    /// Runs the held server a tick a frame until `done` holds of what the client shows, at most
    /// `most` ticks; returns the ticks it ran, `None` when `done` never held.
    fn run_until(
        &mut self,
        what: &str,
        most: u32,
        per_frame: u32,
        mut done: impl FnMut(&mut Self) -> bool,
    ) -> Option<u32> {
        let mut ran = 0;
        while ran < most {
            if done(self) {
                return Some(ran);
            }
            self.run(per_frame, per_frame);
            ran += per_frame;
        }
        let met = done(self);
        if !met {
            eprintln!("giants: {what} did not come within {most} ticks");
        }
        met.then_some(ran)
    }

    /// Runs the held server until the giant takes `pose` (anew), at most `most` ticks.
    fn until_pose(&mut self, pose: GiantPose, most: u32, per_frame: u32) -> bool {
        let before = self.seen().map(|seen| seen.poses);
        self.run_until(&format!("{pose:?}"), most, per_frame, |stage| {
            stage
                .seen()
                .is_some_and(|seen| seen.pose == pose && Some(seen.poses) != before)
        })
        .is_some()
    }

    /// The camera at `from`, two blocks above the trees around at least, looking at `to`; within
    /// `SIGHT` of it, where the fog leaves the ground about a giant.
    fn look(&mut self, from: Vec3, to: Vec3) {
        let from = to + (from - to).clamp_length_max(SIGHT);
        let floor = (-2..=2)
            .flat_map(|dx| (-2..=2).map(move |dz| (dx as f32, dz as f32)))
            .filter_map(|(dx, dz)| self.top(from.x + dx, from.z + dz))
            .fold(f32::MIN, f32::max)
            + 2.0;
        let from = from.with_y(from.y.max(floor));
        let camera = self.camera;
        *self.h.world_mut().get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(from).looking_at(to, Vec3::Y);
    }

    /// The picture `name`, the clock of the client all but standing while it is taken, without
    /// the hand nor the HUD but the boss bar.
    fn shot(&mut self, name: &str) {
        let world = self.h.world_mut();
        world.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_micros(
            200,
        )));
        let hands: Vec<Entity> = world
            .query_filtered::<Entity, With<ViewModelFrame>>()
            .iter(world)
            .collect();
        for hand in hands {
            world.entity_mut(hand).insert(Visibility::Hidden);
        }
        let bars: Vec<Entity> = world
            .query_filtered::<Entity, With<BossBarRoot>>()
            .iter(world)
            .collect();
        let mut roots = world.query_filtered::<(Entity, &mut Node), Without<ChildOf>>();
        for (root, mut node) in roots.iter_mut(world) {
            if !bars.contains(&root) {
                node.display = Display::None;
            }
        }
        self.h.snapshot(name);
        eprintln!("giants: shot {name}");
    }

    /// Runs `command` as the keeper, the server free a moment.
    fn keeper(&mut self, command: &str) -> String {
        let held = self.held;
        self.release();
        let answer = self.keeper.run_command(command, SERVER);
        if held {
            self.hold();
        }
        answer
    }

    /// The keeper and the test's client go to `at`, where the client holds the chunks around.
    fn go_to(&mut self, at: Vec3) {
        let held = self.held;
        self.release();
        let tp = format!("/tp {:.1} {:.1} {:.1}", at.x, at.y + 1.0, at.z);
        self.keeper.run_command(&tp, SERVER);
        self.h.command(&tp);
        self.h.wait_until("the client there", SERVER, |w| {
            let mut players = w
                .try_query_filtered::<&Transform, With<crate::player::CurrentPlayerMarker>>()
                .unwrap();
            players
                .iter(w)
                .next()
                .is_some_and(|player| player.translation.xz().distance(at.xz()) < 4.0)
        });
        self.settle();
        if held {
            self.hold();
        }
    }

    /// Whether the column at `x`, `z` is dry land: no water on top.
    fn dry(&self, x: f32, z: f32) -> bool {
        let map = &self.h.world().resource::<ClientWorldMap>().blocks;
        let (Some(_), Some(top)) = (self.ground(x, z), self.top(x, z)) else {
            return false;
        };
        let surface = IVec3::new(x.floor() as i32, top as i32 - 1, z.floor() as i32);
        !map.get_block(surface)
            .is_some_and(|block| block.id.get_visibility() == BlockTransparency::Liquid)
    }

    /// Whether the column at `x`, `z` is dry land under a tree: something 3 blocks at least
    /// over its ground.
    fn wooded(&self, x: f32, z: f32) -> bool {
        self.dry(x, z)
            && self
                .ground(x, z)
                .zip(self.top(x, z))
                .is_some_and(|(ground, top)| top - ground >= 3.0)
    }

    /// The spot within `within` of `near` with the most trees about it, within `spread`: where a
    /// giant stands among them.
    fn woods(&self, near: Vec3, within: f32, spread: f32) -> Vec3 {
        let trees = |at: Vec2| {
            (-2..=2)
                .flat_map(|dx| (-2..=2).map(move |dz| Vec2::new(dx as f32, dz as f32)))
                .map(|off| at + off * spread / 2.0)
                .filter(|at| self.wooded(at.x, at.y))
                .count()
        };
        let reach = (within / 8.0) as i32;
        let best = (-reach..=reach)
            .flat_map(|dx| (-reach..=reach).map(move |dz| Vec2::new(dx as f32, dz as f32) * 8.0))
            .filter(|off| off.length() <= within)
            .map(|off| near.xz() + off)
            .max_by(|a, b| {
                let (ta, tb) = (trees(*a), trees(*b));
                let (da, db) = (a.distance(near.xz()), b.distance(near.xz()));
                ta.cmp(&tb).then(db.total_cmp(&da))
            })
            .unwrap_or(near.xz());
        let y = self.ground(best.x, best.y).unwrap_or(near.y);
        Vec3::new(best.x, y, best.y)
    }

    /// The dry spot within `within` of `near` whose ground rises the most `reach` blocks away,
    /// from `need` to `most` blocks, and the way it rises.
    fn steepest(
        &self,
        near: Vec3,
        within: f32,
        reach: f32,
        (need, most): (f32, f32),
    ) -> Option<(Vec3, Vec3)> {
        let ways: Vec<Vec3> = (0..24)
            .map(|i| {
                let angle = i as f32 / 24.0 * std::f32::consts::TAU;
                Vec3::new(angle.cos(), 0.0, angle.sin())
            })
            .collect();
        let steps = (within / 8.0) as i32;
        let mut best: Option<(f32, Vec3, Vec3)> = None;
        for dx in -steps..=steps {
            for dz in -steps..=steps {
                let at = near + Vec3::new(dx as f32, 0.0, dz as f32) * 8.0;
                let Some(ground) = self.ground(at.x, at.z).filter(|_| self.dry(at.x, at.z)) else {
                    continue;
                };
                for &way in &ways {
                    let to = at + way * reach;
                    let rise = self.ground(to.x, to.z).unwrap_or(ground) - ground;
                    let fits = (need..=most).contains(&rise);
                    if fits && best.is_none_or(|(steepest, ..)| rise > steepest) {
                        best = Some((rise, at.with_y(ground), way));
                    }
                }
            }
        }
        best.map(|(_, at, way)| (at, way))
    }

    /// A giant of `family` and `size` summoned to stand at `at`: the keeper and the test's client
    /// go one and a half sizes from there, on dry land, and the keeper summons it looking that
    /// way; once the client shows it.
    fn summon(&mut self, family: &str, size: f32, at: Vec3) -> Seen {
        let reach = size * 1.5;
        let ways = (0..16).map(|i| {
            let angle = i as f32 / 16.0 * std::f32::consts::TAU;
            Vec3::new(angle.cos(), 0.0, angle.sin())
        });
        let from = ways
            .map(|way| at + way * reach)
            .find(|from| self.dry(from.x, from.z))
            .unwrap_or(at - Vec3::Z * reach);
        let from = self.spot(from, 8.0);
        self.go_to(from);
        let eye = from + Vec3::Y * 1.6;
        self.keeper.act(Acts {
            camera: Transform::from_translation(eye).looking_at(at.with_y(eye.y), Vec3::Y),
            ..Default::default()
        });
        // answered once the server read its look
        self.keeper("/weather clear");
        let answer = self.keeper(&format!("/giant {family} {size}"));
        eprintln!("giants: {answer}");
        let held = self.held;
        self.release();
        self.h.wait_until("the giant", SERVER, |w| {
            let mut mobs = w.try_query::<&Mob>().unwrap();
            mobs.iter(w).any(|mob| {
                mob.giant
                    .as_ref()
                    .is_some_and(|giant| (giant.size - size).abs() < 0.5)
            })
        });
        // its model loaded and placed
        self.h.frames(30);
        if held {
            self.hold();
        }
        self.giant()
    }

    /// A new prey, in Survival, standing at `at` looking at `toward`; the last one gone.
    fn new_prey(&mut self, at: Vec3, toward: Vec3) {
        let held = self.held;
        self.release();
        if let Some(old) = self.prey.take() {
            old.leave();
        }
        self.preys += 1;
        assert!(self.preys <= PREYS, "out of preys");
        let prey = RawClient::join(self.addr, 900 + self.preys, Some(&prey_name(self.preys)));
        prey.wait_ready(SERVER);
        prey.run_command(&format!("/tp {:.1} {:.1} {:.1}", at.x, at.y, at.z), SERVER);
        let eye = at + Vec3::Y * 1.6;
        prey.act(Acts {
            camera: Transform::from_translation(eye).looking_at(toward.with_y(eye.y), Vec3::Y),
            ..Default::default()
        });
        self.prey = Some(prey);
        if held {
            self.hold();
        }
    }

    /// The prey in play goes to `at`; a new one comes there if it is down.
    fn move_prey(&mut self, at: Vec3, toward: Vec3) {
        if self.prey.is_none() || self.prey_down() {
            self.new_prey(at, toward);
            return;
        }
        let held = self.held;
        self.release();
        let prey = self.prey.as_ref().unwrap();
        prey.run_command(&format!("/tp {:.1} {:.1} {:.1}", at.x, at.y, at.z), SERVER);
        if held {
            self.hold();
        }
    }

    /// The prey in play leaves: the giant it angered forgets it.
    fn drop_prey(&mut self) {
        let held = self.held;
        self.release();
        if let Some(old) = self.prey.take() {
            old.leave();
        }
        if held {
            self.hold();
        }
    }
}

/// The spot of the `n`-th scene of a stage: far enough from the others that the giants of one do
/// not walk into the next.
fn scene_spot(stage: &mut Stage, n: u32) -> Vec3 {
    let at = stage.origin + Vec3::new(n as f32 * 400.0, 0.0, 0.0);
    // above the hills, before the chunks there are held
    let ground = stage.ground(at.x, at.z).unwrap_or(at.y + 40.0);
    at.with_y(ground)
}

/// A titan of `size`: standing, angered by the prey at its feet, its roar, stomp, sweep and
/// throw, then its fall and its cairn.
fn titan_scene(stage: &mut Stage, n: u32, size: f32) {
    let name = |what: &str| format!("titan{size:.0}_{what}");
    let at = scene_spot(stage, n);
    stage.go_to(at);
    let at = stage.woods(at, 112.0, size * 0.4);
    let titan = stage.summon("titan", size, at);
    // the prey ahead of it, out of reach of its feet
    let ahead = stage.spot(titan.at(0.6, 0.15, 0.0), titan.size * 0.2);
    stage.new_prey(ahead, titan.feet);
    stage.hold();
    stage.run(20, 1);
    let titan = stage.giant();
    stage.look(titan.at(1.3, 0.8, 0.3), titan.at(0.0, 0.0, 0.5));
    stage.shot(&name("stands"));
    stage.look(titan.at(2.4, 1.2, 0.7), titan.at(0.0, 0.0, 0.4));
    stage.shot(&name("over_the_forest"));

    // at its feet: it roars, then stomps
    let titan = stage.giant();
    let feet = stage.spot(titan.at(0.18, 0.0, 0.0), titan.size * 0.06);
    stage.move_prey(feet, titan.feet);
    if stage.until_pose(GiantPose::Roar, 400, 2) {
        stage.run(titan.ticks(1.0), 1);
        let titan = stage.giant();
        stage.look(titan.at(0.9, 0.35, 0.12), titan.at(0.0, 0.0, 0.85));
        stage.shot(&name("roar"));
    }
    if stage.until_pose(GiantPose::Stomp, 400, 1) {
        let titan = stage.giant();
        stage.look(titan.at(0.55, 1.1, 0.22), titan.at(0.1, -0.1, 0.35));
        stage.run(titan.ticks(0.75), 1);
        stage.shot(&name("stomp"));
        stage.run(titan.ticks(0.25) + 3, 1);
        stage.shot(&name("slam"));
        stage.run(10, 1);
        stage.shot(&name("slam_dust"));
    }

    // in mid range: it sweeps
    let titan = stage.giant();
    stage.drop_prey();
    stage.run(4, 1);
    let feet = stage.spot(titan.at(0.18, 0.0, 0.0), titan.size * 0.06);
    stage.new_prey(feet, titan.feet);
    if stage.until_pose(GiantPose::Roar, 400, 2) {
        let titan = stage.giant();
        let mid = stage.spot(titan.at(6.5 / 16.0, 0.0, 0.0), titan.size * 0.04);
        stage.move_prey(mid, titan.feet);
        if stage.until_pose(GiantPose::Sweep, 400, 1) {
            let titan = stage.giant();
            stage.look(titan.at(1.2, -0.7, 0.3), titan.at(0.25, 0.0, 0.3));
            stage.run(titan.ticks(0.96), 1);
            stage.shot(&name("sweep"));
        }
    }

    // far: it throws a boulder
    let titan = stage.giant();
    stage.drop_prey();
    stage.run(4, 1);
    let feet = stage.spot(titan.at(0.18, 0.0, 0.0), titan.size * 0.06);
    stage.new_prey(feet, titan.feet);
    if stage.until_pose(GiantPose::Roar, 400, 2) {
        let titan = stage.giant();
        let reach = (40.0 * titan.scale).min(160.0) * 0.6;
        let far = stage.spot(titan.feet + titan.forward * reach, 6.0);
        stage.move_prey(far, titan.feet);
        if stage.until_pose(GiantPose::Throw, 400, 1) {
            let titan = stage.giant();
            let side = titan.at(0.4, 1.3, 0.3);
            stage.look(side, titan.at(0.3, 0.0, 0.2));
            stage.run(titan.ticks(0.62), 1);
            stage.shot(&name("dig"));
            stage.run(titan.ticks(1.79 - 0.62) + 3, 1);
            stage.shot(&name("throw"));
            // the boulder on its way, from beside its way
            let middle = (titan.feet + far) / 2.0;
            let across = titan.right * (reach * 0.9 + titan.size * 0.6);
            stage.look(
                middle + across + Vec3::Y * reach * 0.3,
                middle + Vec3::Y * reach * 0.15,
            );
            let flying = stage.run_until("the boulder", 40, 1, |stage| stage.boulder().is_some());
            if flying.is_some() {
                stage.run(6, 1);
                stage.shot(&name("boulder"));
                let mut burst = far;
                stage.run_until("the boulder's burst", 200, 1, |stage| {
                    let flying = stage.boulder();
                    burst = flying.unwrap_or(burst);
                    flying.is_none()
                });
                stage.run(2, 1);
                stage.look(burst + across * 0.5 + Vec3::Y * 12.0, burst);
                stage.shot(&name("impact"));
            }
        }
    }

    // its fall, and its cairn
    stage.run(10, 2);
    let titan = stage.giant();
    stage.drop_prey();
    let killed = stage.keeper("/giant kill");
    eprintln!("giants: {killed}");
    let side = titan.at(0.55, 1.4, 0.45);
    let lies = titan.at(0.55, 0.0, 0.1);
    stage.look(side, lies);
    if stage.until_pose(GiantPose::Fall, 40, 1) {
        stage.run(titan.ticks(1.3), 1);
        stage.shot(&name("falls"));
        stage.run(titan.ticks(0.6) + 4, 1);
        stage.shot(&name("fallen"));
        stage.run_until("the titan gone", 400, 2, |stage| stage.seen().is_none());
        stage.run(60, 4);
        stage.look(titan.at(0.55, 0.9, 0.6), lies);
        stage.shot(&name("cairn"));
    }
    stage.release();
    stage.drop_prey();
}

#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test --profile play -p client --lib e2e::giants -- --ignored --test-threads=1"]
fn titans_in_the_game() {
    let mut stage = Stage::open(11, "rustcraft:forest");
    for (n, size) in [32.0, 100.0].into_iter().enumerate() {
        titan_scene(&mut stage, n as u32, size);
    }
}

/// A wyrm of `size`: circling, then hunting the prey, its roar, its runs and its breath, the
/// fire it leaves, its landing, and its fall out of the sky.
fn wyrm_scene(stage: &mut Stage, n: u32, size: f32) {
    let name = |what: &str| format!("wyrm{size:.0}_{what}");
    let at = scene_spot(stage, n);
    stage.go_to(at);
    let at = stage.woods(at, 112.0, size * 0.4);
    let wyrm = stage.summon("wyrm", size, at);
    let at = stage.spot(at, 24.0);
    stage.hold();
    stage.run(40, 2);
    let wyrm = stage.seen().unwrap_or(wyrm);
    let below = at + (at - wyrm.feet).with_y(0.0).normalize_or(Vec3::X) * size * 0.4;
    stage.look(below + Vec3::Y * 2.0, wyrm.feet);
    stage.shot(&name("circles"));

    // the prey where the keeper stands: it hunts it
    stage.new_prey(at, wyrm.feet);
    if stage.until_pose(GiantPose::Roar, 200, 1) {
        stage.run(20, 1);
        let wyrm = stage.giant();
        let back = (at - wyrm.feet).with_y(0.0).normalize_or(Vec3::X);
        stage.look(at + back * size * 0.5 + Vec3::Y * size * 0.15, wyrm.feet);
        stage.shot(&name("roar"));
    }
    let mut runs = 0;
    let mut prey = at;
    while runs < 3 {
        // the breath before, played out
        stage.run_until("the breath's end", 200, 2, |stage| {
            stage
                .seen()
                .is_some_and(|seen| seen.pose != GiantPose::Breath)
        });
        if !hunted(stage, GiantPose::Breath, 600, prey) {
            break;
        }
        runs += 1;
        stage.run(8, 1);
        let wyrm = stage.giant();
        let back = (prey - wyrm.feet).with_y(0.0).normalize_or(Vec3::X);
        stage.look(prey + back * size * 0.35 + Vec3::Y * size * 0.12, wyrm.feet);
        stage.shot(&name(&format!("breath{runs}")));
        stage.run(16, 1);
        let wyrm = stage.giant();
        let middle = (wyrm.feet + prey) / 2.0;
        let across = Vec3::new(-back.z, 0.0, back.x);
        stage.look(middle + across * size * 0.9 + Vec3::Y * size * 0.2, middle);
        stage.shot(&name(&format!("breath{runs}_side")));
        // it dodges behind the wyrm, out of the breath, to live until its landing
        let burnt = prey;
        let wyrm = stage.giant();
        prey = stage.spot(wyrm.feet.with_y(prey.y) - wyrm.forward * size, 24.0);
        stage.move_prey(prey, wyrm.feet);
        // the test's client follows, as the player it hunts would: its render distance keeps
        // the wyrm awake through its runs, which those of the prey (the least) do not
        stage.go_to(prey);
        stage.run(40, 2);
        stage.look(burnt + across * size * 0.5 + Vec3::Y * size * 0.25, burnt);
        stage.shot(&name(&format!("fire{runs}")));
    }
    if hunted(stage, GiantPose::Land, 900, prey) {
        let wyrm = stage.giant();
        stage.look(wyrm.at(1.4, 0.8, 0.25), wyrm.at(0.0, 0.0, 0.1));
        stage.run(wyrm.ticks(0.55), 1);
        stage.shot(&name("lands"));
        if stage.until_pose(GiantPose::Bite, 60, 1) {
            stage.run(wyrm.ticks(0.5), 1);
            stage.shot(&name("bite"));
        }
    }

    // up again, it falls out of the sky
    stage.run_until("its flight", 600, 2, |stage| {
        stage.seen().is_some_and(|seen| seen.pose == GiantPose::Fly)
    });
    stage.run(30, 2);
    stage.drop_prey();
    let killed = stage.keeper("/giant kill");
    eprintln!("giants: {killed}");
    if stage.until_pose(GiantPose::Fall, 40, 1) {
        let wyrm = stage.giant();
        let side = wyrm.feet.with_y(at.y) + wyrm.right * size * 1.6 + Vec3::Y * size * 0.3;
        stage.look(side, wyrm.feet.with_y((wyrm.feet.y + at.y) / 2.0));
        stage.run(wyrm.ticks(0.7), 1);
        stage.shot(&name("falls"));
        // where it lies, as last seen
        let mut lies = wyrm.feet;
        stage.run_until("its crash", 400, 1, |stage| {
            let Some(seen) = stage.seen() else {
                return true;
            };
            lies = seen.feet;
            stage
                .ground(seen.feet.x, seen.feet.z)
                .is_some_and(|ground| seen.feet.y - ground < 1.5)
        });
        stage.run(4, 1);
        stage.look(lies + wyrm.right * size * 1.2 + Vec3::Y * size * 0.5, lies);
        stage.shot(&name("crash"));
    }
    stage.release();
    stage.drop_prey();
}

/// Runs the held server until the wyrm takes `pose` anew, at most `most` ticks, a prey always
/// before it: one burnt to death (the fire of its breath spreads) is followed by a new one, about
/// `at`.
fn hunted(stage: &mut Stage, pose: GiantPose, most: u32, at: Vec3) -> bool {
    let mut left = most;
    while left > 0 {
        if stage.prey.is_none() || stage.prey_down() {
            eprintln!("giants: a new prey");
            let wyrm = stage.giant();
            stage.new_prey(stage.spot(at, 24.0), wyrm.feet);
        }
        let slice = left.min(100);
        if stage.until_pose(pose, slice, 2) {
            return true;
        }
        left -= slice;
    }
    false
}

#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test --profile play -p client --lib e2e::giants -- --ignored --test-threads=1"]
fn wyrms_in_the_game() {
    let mut stage = Stage::open(12, "rustcraft:forest");
    for (n, size) in [40.0, 110.0].into_iter().enumerate() {
        wyrm_scene(&mut stage, n as u32, size);
    }
}

/// A behemoth of `size`: grazing, then angered by the prey too close, its roar and its charge
/// through the trees, then its fall.
fn behemoth_scene(stage: &mut Stage, n: u32, size: f32) {
    let name = |what: &str| format!("behemoth{size:.0}_{what}");
    let at = scene_spot(stage, n);
    stage.go_to(at);
    let at = stage.woods(at, 112.0, size * 0.4);
    let behemoth = stage.summon("behemoth", size, at);
    let territory = 10.0 * behemoth.scale + 6.0;
    let outside = stage.spot(behemoth.feet + behemoth.forward * (territory + 10.0), 6.0);
    stage.new_prey(outside, behemoth.feet);
    stage.hold();
    stage.run(20, 1);
    let behemoth = stage.giant();
    stage.look(behemoth.at(1.5, 1.0, 0.4), behemoth.at(0.4, 0.0, 0.3));
    stage.shot(&name("stands"));

    // too close: it roars, paws the ground, and charges
    let close = stage.spot(behemoth.feet + behemoth.forward * territory * 0.75, 4.0);
    stage.move_prey(close, behemoth.feet);
    if stage.until_pose(GiantPose::Roar, 300, 1) {
        let behemoth = stage.giant();
        stage.look(behemoth.at(1.1, 0.6, 0.3), behemoth.at(0.0, 0.0, 0.45));
        stage.run(behemoth.ticks(1.58) + 1, 1);
        stage.shot(&name("roar"));
    }
    if stage.until_pose(GiantPose::Charge, 300, 1) {
        let behemoth = stage.giant();
        let start = behemoth.feet;
        let road = (close - behemoth.feet).length();
        let middle = behemoth.feet + behemoth.forward * road * 0.5;
        stage.look(
            middle + behemoth.right * (road * 0.6 + size) + Vec3::Y * size * 0.35,
            middle + Vec3::Y * size * 0.3,
        );
        stage.run(6, 1);
        stage.shot(&name("charge"));
        stage.run(10, 1);
        stage.shot(&name("charge2"));
        stage.run_until("the charge's end", 200, 1, |stage| {
            stage
                .seen()
                .is_some_and(|seen| seen.pose != GiantPose::Charge)
        });
        stage.run(6, 1);
        // the road it cut, from behind where it set off
        let end = stage.giant().feet;
        let way = (end - start).with_y(0.0).normalize_or(Vec3::X);
        let across = Vec3::new(-way.z, 0.0, way.x);
        stage.look(
            start - way * size * 1.2 + across * size * 0.3 + Vec3::Y * size * 0.9,
            (start + end) / 2.0,
        );
        stage.shot(&name("road"));
    }

    // its fall
    let behemoth = stage.giant();
    stage.drop_prey();
    let killed = stage.keeper("/giant kill");
    eprintln!("giants: {killed}");
    stage.look(behemoth.at(0.3, 1.5, 0.4), behemoth.at(0.0, 0.0, 0.2));
    if stage.until_pose(GiantPose::Fall, 40, 1) {
        stage.run(behemoth.ticks(1.4), 1);
        stage.shot(&name("fallen"));
    }
    stage.release();
    stage.drop_prey();
}

/// A behemoth of `size` charges a prey up the steepest rise near the scene's spot, of ground its
/// size does not break, and is stunned.
fn stun_scene(stage: &mut Stage, n: u32, size: f32) {
    let name = |what: &str| format!("behemoth{size:.0}_{what}");
    let at = scene_spot(stage, n);
    stage.go_to(at);
    let scale = size / MobKind::Behemoth.native_size().unwrap_or(12.0);
    let reach = (10.0 * scale + 6.0) * 0.8;
    let need = 3.0 * scale + 2.0;
    // a prey higher than its size above it does not anger it
    let most = size * 0.8;
    let Some((foot, way)) = stage.steepest(at, 160.0, reach, (need, most)) else {
        eprintln!("giants: no rise of {need:.0} blocks for a behemoth of {size} to run into");
        return;
    };
    let behemoth = stage.summon("behemoth", size, foot);
    let up = stage.spot(foot + way * reach, 3.0);
    stage.new_prey(up, behemoth.feet);
    stage.hold();
    if stage.until_pose(GiantPose::Stunned, 600, 1) {
        let behemoth = stage.giant();
        stage.look(behemoth.at(0.8, 1.2, 0.4), behemoth.at(0.2, 0.0, 0.3));
        stage.run(behemoth.ticks(0.8), 1);
        stage.shot(&name("stunned"));
    }
    stage.release();
    stage.drop_prey();
}

#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test --profile play -p client --lib e2e::giants -- --ignored --test-threads=1"]
fn behemoths_in_the_game() {
    let mut stage = Stage::open(13, "rustcraft:grove");
    for (n, size) in [24.0, 80.0].into_iter().enumerate() {
        behemoth_scene(&mut stage, n as u32, size);
    }
}

#[test]
#[ignore = "pictures for a human: UI_SNAPSHOTS=1 cargo test --profile play -p client --lib e2e::giants -- --ignored --test-threads=1"]
fn a_behemoth_stunned_in_the_game() {
    // the forest of the wyrms, with its mountains to charge into
    let mut stage = Stage::open(12, "rustcraft:forest");
    stun_scene(&mut stage, 1, 12.0);
}
