//! How a dropped item moves on screen: where the server said it was at the time drawn, turning
//! and bobbing, and flying to whoever picks it up.

use bevy::prelude::*;

use super::{DroppedItemRoot, DroppedItemSpin, FlyingTo};
use crate::player::interpolation::{placed, RemoteClock};
/// Turns per second.
const SPIN_SPEED: f32 = std::f32::consts::TAU / 4.0;
/// Height of a bob above the resting place, in blocks, and its speed in radians per second.
const BOB_HEIGHT: f32 = 0.1;
const BOB_SPEED: f32 = std::f32::consts::PI;

/// Places each item where the server said it was at the time drawn (`RemoteClock::render_tick`),
/// between its states of the ticks around it: as the mobs and the other players, on one
/// timeline. One that lies still is left alone.
pub(super) fn follow_the_server(
    time: Res<Time<Real>>,
    clock: Option<Res<RemoteClock>>,
    mut items: Query<(&mut DroppedItemRoot, &mut Transform)>,
) {
    let render_tick = clock.and_then(|clock| clock.render_tick(time.elapsed_secs_f64()));
    for (mut item, mut transform) in &mut items {
        if let Some(render_tick) = render_tick {
            if item.track.has_past(render_tick) {
                item.bypass_change_detection()
                    .track
                    .forget_before(render_tick);
            }
        }
        if let Some((position, _)) = placed(&item.track, render_tick) {
            if transform.translation != position {
                transform.translation = position;
            }
        }
    }
}

pub(super) fn spin_and_bob(time: Res<Time>, mut spins: Query<(&DroppedItemSpin, &mut Transform)>) {
    let now = time.elapsed_secs();
    for (spin, mut transform) in &mut spins {
        let t = now + spin.phase;
        transform.rotation = Quat::from_rotation_y(t * SPIN_SPEED);
        transform.translation.y = spin.lift + BOB_HEIGHT * ((t * BOB_SPEED).sin() + 1.0) / 2.0;
    }
}

pub(super) fn fly_to_target(
    mut commands: Commands,
    time: Res<Time>,
    mut flying: Query<(Entity, &mut FlyingTo, &mut Transform)>,
    targets: Query<&GlobalTransform>,
) {
    let delta = time.delta_secs();
    for (entity, mut flight, mut transform) in &mut flying {
        let Ok(target) = targets.get(flight.target) else {
            commands.entity(entity).despawn();
            continue;
        };
        if flight.seconds_left <= delta {
            commands.entity(entity).despawn();
            continue;
        }
        // Covers the share of the way left that this frame is of the time left
        let share = delta / flight.seconds_left;
        transform.translation = transform.translation.lerp(target.translation(), share);
        flight.seconds_left -= delta;
    }
}
