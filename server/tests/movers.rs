//! Movers over a delayed link: a client that walks into a wall gliding toward it predicts each
//! push exactly as the server makes it, its inputs stamped with the server's tick they are
//! simulated at (`PlayerFrameInput::sim_tick`, `OwnMotion::last_ack_tick`).

use std::collections::VecDeque;

use bevy::math::bounding::Aabb3d;
use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use server::testing::{push_inputs, realtime_tick, realtime_tick_app};
use server::ServerWorldMap;
use shared::fixed_step_ms;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::movement::simulate_player_movement;
use shared::players::{MovementState, Player, PLAYER_HEIGHT};
use shared::world::movers::expected_sim_tick;
use shared::world::{BlockId, ChunkMap, Mover, MoverCell, MoverKey, WorldRules};

const WALKER: u64 = 1;

/// A server whose world is a stone floor with its top at y = 1, with a player standing at
/// `x`, `z`.
fn arena(x: f32, z: f32) -> App {
    let (min, max) = (IVec3::new(-32, 0, -32), IVec3::new(31, 0, 31));
    let mut chunks = ChunkMap::with_loaded_region(min.with_y(-16), max.with_y(15));
    chunks.set_underground(shared::world::depths::Underground::Shallow);
    chunks.fill_box(min.with_y(-16), max, BlockId::Stone);
    chunks.take_changed_blocks();
    let mut world_map = ServerWorldMap {
        name: "movers".into(),
        chunks,
        ..Default::default()
    };
    let walker = Player::new(
        WALKER,
        "walker".into(),
        Vec3::new(x, 1.0 + PLAYER_HEIGHT / 2.0, z),
        Transform::default(),
    );
    world_map.players.insert(WALKER, walker);
    let mut app = realtime_tick_app(world_map, 1000);
    let mut rules = WorldRules::default();
    rules.set("mob_spawning", false);
    rules.set("fall_damage", false);
    app.insert_resource(rules);
    app
}

/// A wall of stone two blocks high across x from -8 to 8, which glides south (+z) from z -6 to
/// z 8 from `start`, a block every 12 ticks.
fn wall(start: u64) -> Mover {
    gliding(1, start, -6.0, 8.0)
}

/// The mover `id`, a wall of stone two blocks high and one thick across x from -8 to 8, whose
/// north face glides along z from `from` to `to` from `start`, a block every 12 ticks.
fn gliding(id: u32, start: u64, from: f32, to: f32) -> Mover {
    let cells = (-8..=8)
        .flat_map(|x| {
            (1..=2).map(move |y| MoverCell {
                at: IVec3::new(x, y, 0),
                block: BlockId::Stone,
            })
        })
        .collect();
    let ticks = (12.0 * (to - from).abs()).round() as u64;
    Mover::new(
        id,
        cells,
        vec![
            MoverKey {
                tick: start,
                origin: Vec3::new(0.0, 0.0, from),
            },
            MoverKey {
                tick: start + ticks,
                origin: Vec3::new(0.0, 0.0, to),
            },
        ],
    )
}

/// What the server sends back for an input: its number, the tick it simulated it at, and the
/// state after it.
type Ack = (u32, u64, MovementState);

/// The link of a frame: the delays up and down in ticks, and how many inputs the client sends
/// in it (one, two when its clock runs ahead of the server's ticks).
struct Link {
    up: u64,
    down: u64,
    inputs: u32,
}

/// Walks a client into the wall over the link `link` gives each frame (never reordered):
/// returns how many of its acknowledged states differed from its prediction, and whether the
/// wall pushed it.
fn walk_into_the_wall(link: impl Fn(u32) -> Link) -> (usize, bool) {
    let mut app = arena(3.5, 6.5);
    for _ in 0..10 {
        app.update();
    }
    let start = realtime_tick(&app) + 40;
    let mut world = app.world().resource::<ServerWorldMap>().chunks.clone();
    // The path is told ahead: the client knows it as the server does
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .chunks
        .movers_mut()
        .set(wall(start));
    world.movers_mut().set(wall(start));
    let mut me = app.world().resource::<ServerWorldMap>().players[&WALKER].clone();
    let (mut up, mut down): (VecDeque<(u64, PlayerFrameInput)>, VecDeque<(u64, Ack)>) =
        (VecDeque::new(), VecDeque::new());
    let mut unacknowledged: VecDeque<PlayerFrameInput> = VecDeque::new();
    let (mut offset, mut mismatches, mut pushed) = (None::<i64>, 0, false);
    let mut seq = 0u32;
    for frame in 1..=300u32 {
        let now = realtime_tick(&app);
        let Link {
            up: delay_up,
            down: delay_down,
            inputs,
        } = link(frame);
        // The client takes what came back, then predicts its input and sends it
        while down.front().is_some_and(|(at, _)| *at <= now) {
            let (_, (acked, tick, state)) = down.pop_front().unwrap();
            let Some(index) = unacknowledged.iter().position(|i| i.seq == acked) else {
                continue;
            };
            // as `PlayerTickInputsBuffer::note_ack`
            let refused = unacknowledged[index].sim_tick != Some(tick);
            if refused {
                offset = Some(tick as i64 - i64::from(acked));
            }
            let predicted = unacknowledged[index].predicted;
            unacknowledged.drain(..=index);
            let mismatch = !predicted.approx_eq(&state);
            mismatches += usize::from(mismatch);
            // as `reconcile_prediction`: the stamps sent stay, the server judges them
            if mismatch || refused {
                me.set_movement_state(state);
                for input in &mut unacknowledged {
                    let now = offset.map(|offset| (i64::from(input.seq) + offset) as u64);
                    let replayed = PlayerFrameInput {
                        sim_tick: expected_sim_tick(input.sim_tick, now),
                        ..input.clone()
                    };
                    simulate_player_movement(&mut me, &world, &replayed);
                    input.predicted = me.movement_state();
                }
            }
        }
        for _ in 0..inputs {
            seq += 1;
            let mut input = PlayerFrameInput {
                seq,
                delta_ms: fixed_step_ms(u64::from(seq)),
                inputs: [NetworkAction::MoveForward].into_iter().collect(),
                sim_tick: offset.map(|offset| (i64::from(seq) + offset) as u64),
                ..Default::default()
            };
            simulate_player_movement(&mut me, &world, &input);
            pushed |= me.mover_pressed;
            input.predicted = me.movement_state();
            unacknowledged.push_back(input.clone());
            let arrives = (now + delay_up).max(up.back().map_or(0, |(at, _)| *at));
            up.push_back((arrives, input));
        }
        // The server's tick: the inputs come, then the state goes back
        while up.front().is_some_and(|(at, _)| *at <= now) {
            let (_, input) = up.pop_front().unwrap();
            push_inputs(&mut app, WALKER, [input]);
        }
        app.update();
        let server = &app.world().resource::<ServerWorldMap>();
        let walker = &server.players[&WALKER];
        let body = Aabb3d::new(walker.position, walker.half_size());
        assert!(
            !server
                .chunks
                .movers()
                .overlaps(&body, walker.last_input_tick),
            "in the wall at {} at tick {}",
            walker.position,
            walker.last_input_tick
        );
        let ack = (
            walker.last_input_seq,
            walker.last_input_tick,
            walker.movement_state(),
        );
        let back = (now + delay_down).max(down.back().map_or(0, |(at, _)| *at));
        down.push_back((back, ack));
    }
    (mismatches, pushed)
}

#[test]
fn a_push_by_a_wall_is_predicted_without_a_correction_at_any_ping() {
    // No delay, 80 ms with a tick of jitter, and 200 ms with two
    for (ping_ticks, jitter) in [(0u64, 0u32), (5, 1), (12, 2)] {
        let (mismatches, pushed) = walk_into_the_wall(|frame| {
            let wobble = u64::from(frame.wrapping_mul(2_654_435_761) % (jitter + 1));
            Link {
                up: ping_ticks / 2 + wobble,
                down: ping_ticks - ping_ticks / 2,
                inputs: 1,
            }
        });
        assert!(pushed, "the wall reached the walker at ping {ping_ticks}");
        assert_eq!(
            mismatches, 0,
            "a push mispredicted at ping {ping_ticks} ticks"
        );
    }
}

/// A client whose frames stall sends nothing for a while: the server makes up a few of its
/// inputs, then leaves it still, and goes on from its next input later than its stamp said. It
/// refuses the stamps from there and simulates the inputs at its own ticks; the client learns
/// of it from the first one acknowledged, but those it sent before are refused as well, and
/// must be predicted where the server takes them, or each is corrected in turn in a push.
#[test]
fn a_stall_of_the_client_in_a_push_costs_one_correction_only() {
    // 80 ms of ping; in the push, the inputs of a sixth of a second held up and sent at once
    let (from, to) = (176u32, 186u32);
    let (mismatches, pushed) = walk_into_the_wall(|frame| Link {
        up: 3 + u64::from(to.saturating_sub(frame)) * u64::from(frame >= from),
        down: 2,
        inputs: 1,
    });
    assert!(pushed, "the wall reached the walker");
    assert!(
        mismatches <= 1,
        "{mismatches} corrections for one stall of the client"
    );
}

/// The players the server says the movers squeezed in the next `ticks` ticks of `app`, the
/// player of `arena` standing still.
fn squeezed_in(app: &mut App, ticks: u32) -> Vec<(u64, u32)> {
    let mut squeezed = Vec::new();
    for _ in 0..ticks {
        push_inputs(
            app,
            WALKER,
            [PlayerFrameInput {
                seq: realtime_tick(app) as u32,
                ..Default::default()
            }],
        );
        app.update();
        let server = app.world().resource::<ServerWorldMap>();
        for squeeze in &server.squeezes {
            if !squeezed.contains(&(squeeze.player, squeeze.mover)) {
                squeezed.push((squeeze.player, squeeze.mover));
            }
        }
    }
    squeezed
}

/// Two walls closing on a player from both sides, as the Bellows of The Wall do, squeeze it:
/// the server tells the mods (`movers.squeezed`), which crush it. A wall pushing it over an
/// open floor squeezes nobody.
#[test]
fn two_walls_closing_squeeze_a_player_and_one_alone_does_not() {
    let mut app = arena(3.5, 0.5);
    app.update();
    let start = realtime_tick(&app) + 20;
    app.world_mut()
        .resource_mut::<ServerWorldMap>()
        .chunks
        .movers_mut()
        .set(gliding(1, start, -6.0, 4.0));
    assert!(
        squeezed_in(&mut app, 180).is_empty(),
        "a wall alone squeezed the player it pushed"
    );
    let pushed_to = app.world().resource::<ServerWorldMap>().players[&WALKER].position;
    assert!(pushed_to.z > 1.0, "the wall pushed the player: {pushed_to}");

    let mut app = arena(3.5, 0.5);
    app.update();
    let start = realtime_tick(&app) + 20;
    let movers = &mut app.world_mut().resource_mut::<ServerWorldMap>();
    // the south one's north face from z 7 to 1, where the north one's ends: no room between
    movers.chunks.movers_mut().set(gliding(1, start, -6.0, 0.0));
    movers.chunks.movers_mut().set(gliding(2, start, 7.0, 1.0));
    let squeezed = squeezed_in(&mut app, 120);
    assert!(
        squeezed.iter().any(|(player, _)| *player == WALKER),
        "nobody squeezed between two walls closed on each other: {squeezed:?}"
    );
}
