//! Movers over a delayed link: a client that walks into a wall gliding toward it predicts each
//! push exactly as the server makes it, its inputs stamped with the server's tick they are
//! simulated at (`PlayerFrameInput::sim_tick`, `OwnMotion::last_ack_tick`).

use std::collections::VecDeque;

use bevy::math::bounding::Aabb3d;
use bevy::math::{IVec3, Vec3};
use bevy::prelude::{App, Transform};
use server::testing::{realtime_tick, realtime_tick_app, send_input};
use server::ServerWorldMap;
use shared::fixed_step_ms;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::movement::simulate_player_movement;
use shared::players::{MovementState, Player, PLAYER_HEIGHT};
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
    let cells = (-8..=8)
        .flat_map(|x| {
            (1..=2).map(move |y| MoverCell {
                at: IVec3::new(x, y, 0),
                block: BlockId::Stone,
            })
        })
        .collect();
    Mover::new(
        1,
        cells,
        vec![
            MoverKey {
                tick: start,
                origin: Vec3::new(0.0, 0.0, -6.0),
            },
            MoverKey {
                tick: start + 12 * 14,
                origin: Vec3::new(0.0, 0.0, 8.0),
            },
        ],
    )
}

/// What the server sends back for an input: its number, the tick it simulated it at, and the
/// state after it.
type Ack = (u32, u64, MovementState);

/// Walks a client into the wall over a link of `delays` ticks each way (one per frame, never
/// reordered): returns how many of its acknowledged states differed from its prediction, and
/// whether the wall pushed it.
fn walk_into_the_wall(delays: impl Fn(u32) -> (u64, u64)) -> (usize, bool) {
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
    for frame in 1..=300u32 {
        let now = realtime_tick(&app);
        let (delay_up, delay_down) = delays(frame);
        // The client takes what came back, then predicts its input and sends it
        while down.front().is_some_and(|(at, _)| *at <= now) {
            let (_, (acked, tick, state)) = down.pop_front().unwrap();
            let Some(index) = unacknowledged.iter().position(|i| i.seq == acked) else {
                continue;
            };
            // as `PlayerTickInputsBuffer::note_ack`
            if unacknowledged[index].sim_tick != Some(tick) {
                offset = Some(tick as i64 - i64::from(acked));
            }
            let predicted = unacknowledged[index].predicted;
            unacknowledged.drain(..=index);
            if !predicted.approx_eq(&state) {
                mismatches += 1;
                me.set_movement_state(state);
                for input in &mut unacknowledged {
                    simulate_player_movement(&mut me, &world, input);
                    input.predicted = me.movement_state();
                }
            }
        }
        let mut input = PlayerFrameInput {
            seq: frame,
            delta_ms: fixed_step_ms(u64::from(frame)),
            inputs: [NetworkAction::MoveForward].into_iter().collect(),
            sim_tick: offset.map(|offset| (i64::from(frame) + offset) as u64),
            ..Default::default()
        };
        simulate_player_movement(&mut me, &world, &input);
        pushed |= me.mover_pressed;
        input.predicted = me.movement_state();
        unacknowledged.push_back(input.clone());
        let arrives = (now + delay_up).max(up.back().map_or(0, |(at, _)| *at));
        up.push_back((arrives, input));
        // The server's tick: the inputs come, then the state goes back
        while up.front().is_some_and(|(at, _)| *at <= now) {
            let (_, input) = up.pop_front().unwrap();
            send_input(&mut app, WALKER, input);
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
            (ping_ticks / 2 + wobble, ping_ticks - ping_ticks / 2)
        });
        assert!(pushed, "the wall reached the walker at ping {ping_ticks}");
        assert_eq!(
            mismatches, 0,
            "a push mispredicted at ping {ping_ticks} ticks"
        );
    }
}
