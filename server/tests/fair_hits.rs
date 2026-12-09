//! The fairness of the blows between players over the network (`docs/design/combat.md`, A3):
//! a striker with a simulated ping strikes a target that circles it, walking, sprinting, jumping
//! and sliding, on a server without a network (`server::testing`). The striker clicks only on
//! what its screen shows: the target drawn as a client draws it (`RemoteClock`, between the
//! states of the ticks around the time drawn), aimed at a point of its box, within reach. The
//! rate of those blows the server refuses must stay under 3 % with the rewind of the blows
//! (`mob::rewind`); without it (an input that tells no time drawn, as before), the rate is
//! printed beside.
//!
//! The server runs at the real-time rate (`server::testing::realtime_tick_app`, one update a
//! real-time tick): the boxes it judges a blow on are those of the real-time ticks, and the time
//! a client draws is told in them.

use bevy::math::bounding::Aabb3d;
use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use rand::{rngs::StdRng, Rng, SeedableRng};
use server::testing::{realtime_tick, realtime_tick_app, send_input};
use server::ServerWorldMap;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::constants::EYE_HEIGHT;
use shared::players::game_mode::MAX_HEALTH;
use shared::players::melee::REACH;
use shared::players::{Player, PLAYER_HEIGHT};
use shared::world::{aabb_ray_hit, BlockId, ChunkMap, ItemId, ItemStack, WorldRules};

const STRIKER: u64 = 1;
const TARGET: u64 = 2;
/// The ms of a real-time tick, and of a fixed step of the striker's client.
const TICK_MS: f64 = 1000.0 / shared::REALTIME_TICKS_PER_SECOND as f64;
/// The ticks the time drawn is behind the server on a clean network
/// (`MIN_INTERPOLATION_DELAY_SECS`).
const DRAWN_BEHIND: f64 = 2.0;
/// The ticks between two clicks, 800 ms: the sword recharged and the target's invulnerability
/// over.
const CLICK_EVERY: u64 = 48;
/// The blows each run counts, for each lag of the client's frames behind the ticks.
const BLOWS: usize = 60;
/// How late after a tick the client's frames come, in ms: the time an input waits to be read
/// by the next tick depends on it.
const PHASES: [f64; 3] = [3.0, 8.0, 14.0];
/// The real-time ticks of a world tick, which the target's gaits last a number of.
const WORLD_TICK: u32 = shared::WORLD_TICK_RATIO as u32;

/// A stone floor whose top is at y = 1 around the origin, the striker standing on it at the
/// origin with a sword, the target two blocks north of it.
fn arena() -> App {
    let mut chunks =
        ChunkMap::with_loaded_region(IVec3::new(-48, -16, -48), IVec3::new(47, 15, 47));
    chunks.set_underground(shared::world::depths::Underground::Shallow);
    chunks.fill_box(
        IVec3::new(-48, -16, -48),
        IVec3::new(47, 0, 47),
        BlockId::Stone,
    );
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "fair".into(),
        chunks,
        ..Default::default()
    };
    let standing = |x: f32, z: f32| Vec3::new(x, 1.0 + PLAYER_HEIGHT / 2.0, z);
    let mut striker = Player::new(
        STRIKER,
        "striker".into(),
        standing(0.5, 0.5),
        Transform::default(),
    );
    striker.inventory.inner.insert(
        0,
        ItemStack {
            item_id: ItemId::IronSword,
            item_type: ItemId::IronSword.get_default_type(),
            nb: 1,
        },
    );
    let target = Player::new(
        TARGET,
        "target".into(),
        standing(0.5, -1.5),
        Transform::default(),
    );
    world_map.players.insert(STRIKER, striker);
    world_map.players.insert(TARGET, target);
    let mut app = realtime_tick_app(world_map, 1000);
    // No creature comes between them, nor a fall hurts: only the blows count
    let mut rules = WorldRules::default();
    rules.set("mob_spawning", false);
    rules.set("fall_damage", false);
    app.insert_resource(rules);
    app
}

fn player(app: &App, id: u64) -> &Player {
    &app.world().resource::<ServerWorldMap>().players[&id]
}

/// How the target moves for a while, around the striker.
#[derive(Clone, Copy, Debug)]
enum Gait {
    Walk,
    Sprint,
    SprintJump,
    Slide,
}

/// The target circling the striker: along the circle one way or the other, keeping 1.6 to 2.4
/// blocks from it, in a gait that changes every 6 to 14 world ticks.
struct Circler {
    rng: StdRng,
    gait: Gait,
    clockwise: bool,
    left: u32,
}

impl Circler {
    fn input(&mut self, target: &Player, striker: Vec3, tick: u64) -> PlayerFrameInput {
        if self.left == 0 {
            self.left = self.rng.gen_range(6..=14) * WORLD_TICK;
            self.clockwise = self.rng.gen_bool(0.5);
            self.gait =
                [Gait::Walk, Gait::Sprint, Gait::SprintJump, Gait::Slide][self.rng.gen_range(0..4)];
        }
        self.left -= 1;
        let out = (target.position - striker).with_y(0.0);
        let radius = out.length();
        let out = out.normalize_or_zero();
        let along = if self.clockwise {
            Vec3::new(-out.z, 0.0, out.x)
        } else {
            Vec3::new(out.z, 0.0, -out.x)
        };
        let eye = target.position + Vec3::Y * EYE_HEIGHT;
        let camera = Transform::from_translation(eye).looking_to(along, Vec3::Y);
        let mut inputs = vec![NetworkAction::MoveForward];
        // Back toward the circle: the striker is on the right or the left of the way
        let right = along.cross(Vec3::Y);
        let inward = right.dot(-out) > 0.0;
        if radius > 2.4 {
            inputs.push(if inward {
                NetworkAction::MoveRight
            } else {
                NetworkAction::MoveLeft
            });
        } else if radius < 1.6 {
            inputs.push(if inward {
                NetworkAction::MoveLeft
            } else {
                NetworkAction::MoveRight
            });
        }
        match self.gait {
            Gait::Walk => {}
            Gait::Sprint => inputs.push(NetworkAction::Sprint),
            Gait::SprintJump => inputs.extend([NetworkAction::Sprint, NetworkAction::JumpOrFlyUp]),
            Gait::Slide => inputs.extend([NetworkAction::Sprint, NetworkAction::SlideOrRoll]),
        }
        PlayerFrameInput {
            time_ms: (tick as f64 * TICK_MS) as u64,
            delta_ms: shared::fixed_step_ms(tick),
            inputs: inputs.into_iter().collect(),
            camera,
            ..Default::default()
        }
    }
}

/// The middle of the target's box at the end of each tick, as the server sent it.
#[derive(Default)]
struct Sent(Vec<(u64, Vec3)>);

impl Sent {
    /// Where a client drawing the time `render_tick` shows the target, from the states that had
    /// reached it: between the two around that time (`RemoteMotion::sample`).
    fn drawn(&self, render_tick: f64, known: u64) -> Option<Vec3> {
        let states: Vec<_> = self.0.iter().filter(|(tick, _)| *tick <= known).collect();
        let after = states
            .iter()
            .position(|(tick, _)| *tick as f64 > render_tick)?;
        let (from, to) = (states.get(after.checked_sub(1)?)?, states[after]);
        let t = ((render_tick - from.0 as f64) / (to.0 - from.0) as f64) as f32;
        Some(from.1.lerp(to.1, t))
    }
}

/// The blows of a striker of ping `ping_ms` that hit the target as its screen showed it, and
/// how many of them the server refused, with the rewind or without, over each phase.
fn run(ping_ms: f64, rewind: bool) -> (usize, usize) {
    PHASES
        .iter()
        .map(|&phase| run_at(ping_ms, rewind, phase))
        .fold((0, 0), |(a, b), (c, d)| (a + c, b + d))
}

/// `run` with the client's frames `phase` ms after the ticks.
fn run_at(ping_ms: f64, rewind: bool, phase: f64) -> (usize, usize) {
    let mut app = arena();
    let one_way = ping_ms / 2.0;
    let mut circler = Circler {
        rng: StdRng::seed_from_u64(7),
        gait: Gait::Walk,
        clockwise: true,
        left: 0,
    };
    let mut aim = StdRng::seed_from_u64(11);
    let mut sent = Sent::default();
    // The inputs of the striker on their way, with the tick that reads each
    let mut on_the_way: Vec<(u64, PlayerFrameInput, bool)> = Vec::new();
    let (mut seen, mut refused) = (0, 0);
    let mut last_click = 0;
    let mut frame = 0u64;
    while seen < BLOWS {
        let tick = realtime_tick(&app);
        // The client's frame at `t`, between the last tick and this one
        let t = (tick as f64 - 1.0) * TICK_MS + phase;
        frame += 1;
        let known = ((t - one_way) / TICK_MS).floor() as u64;
        let render_tick = (t - one_way) / TICK_MS - DRAWN_BEHIND;
        let striker = player(&app, STRIKER);
        let eye = striker.position + Vec3::Y * EYE_HEIGHT;
        let drawn = sent.drawn(render_tick, known);
        // Aimed at a point of the box drawn, not only its middle
        let half = player(&app, TARGET).half_size();
        let aimed_at = drawn.map(|centre| {
            centre
                + Vec3::new(
                    aim.gen_range(-0.75..0.75) * half.x,
                    aim.gen_range(-0.75..0.75) * half.y,
                    aim.gen_range(-0.75..0.75) * half.z,
                )
        });
        let look = aimed_at.map_or(Vec3::NEG_Z, |at| (at - eye).normalize());
        let within = drawn.is_some_and(|centre| {
            aabb_ray_hit(&Aabb3d::new(centre, half), &eye, &look, &(1.0 / look))
                .is_some_and(|(hit, _)| hit.distance(eye) <= REACH)
        });
        let clicks = within && frame - last_click >= CLICK_EVERY;
        if clicks {
            last_click = frame;
        }
        let input = PlayerFrameInput {
            time_ms: (t as u64) + 1,
            delta_ms: shared::fixed_step_ms(frame),
            inputs: clicks
                .then_some(NetworkAction::LeftClick)
                .into_iter()
                .collect(),
            camera: Transform::from_translation(eye).looking_to(look, Vec3::Y),
            remote_tick: rewind.then_some(render_tick),
            ..Default::default()
        };
        let read_at = ((t + one_way) / TICK_MS).ceil() as u64;
        on_the_way.push((read_at.max(tick), input, clicks));

        // The tick: the target moves, then the striker's inputs that arrived strike
        let target = player(&app, TARGET);
        let striker_at = player(&app, STRIKER).position;
        let target_input = circler.input(target, striker_at, tick);
        send_input(&mut app, TARGET, target_input);
        let mut struck = false;
        on_the_way.retain(|(at, input, clicks)| {
            if *at > tick {
                return true;
            }
            send_input(&mut app, STRIKER, input.clone());
            struck |= clicks;
            false
        });
        app.update();
        let map = app
            .world_mut()
            .resource_mut::<ServerWorldMap>()
            .into_inner();
        let target = map.players.get_mut(&TARGET).unwrap();
        if struck {
            seen += 1;
            if target.health == MAX_HEALTH {
                refused += 1;
            }
        }
        target.health = MAX_HEALTH;
        sent.0.push((tick, target.position));
        if sent.0.len() > 64 {
            sent.0.remove(0);
        }
    }
    (seen, refused)
}

#[test]
fn blows_seen_on_screen_are_refused_under_three_percent_with_the_rewind() {
    for ping in [0.0, 60.0, 150.0] {
        let (seen, refused) = run(ping, true);
        let (seen_before, refused_before) = run(ping, false);
        let rate = refused as f64 / seen as f64;
        let before = refused_before as f64 / seen_before as f64;
        println!(
            "ping {ping} ms: {:.1} % refused with the rewind ({refused}/{seen}), {:.1} % without \
             ({refused_before}/{seen_before})",
            rate * 100.0,
            before * 100.0,
        );
        assert!(rate < 0.03, "ping {ping} ms: {:.1} % refused", rate * 100.0);
    }
}
