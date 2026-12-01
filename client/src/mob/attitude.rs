//! The flight attitude of pack flyers: drawn pitched along their climb or dive, and banked into
//! their turns.

use bevy::prelude::*;
use shared::content::content;
use shared::world::MobKind;

use super::{Mob, MobModel};

/// The most a flyer pitches or rolls, in radians.
const MAX_ANGLE: f32 = 0.6;
/// The least horizontal speed the pitch is reckoned against, in blocks a second: a slow drifter,
/// rising or sinking with little way on, stays nearly level instead of see-sawing at the limit.
const LEVEL_SPEED: f32 = 4.0;
/// How much a flyer rolls per radian a second it turns.
const BANK: f32 = 0.35;
/// The time constant of the easing of the velocity, the yaw rate and the attitude, in seconds.
const EASE_SECONDS: f32 = 0.25;

/// The pitch and the roll, in radians, of a flyer of `velocity` (blocks a second) turning at
/// `yaw_rate` (radians a second): nose up when it climbs, banked into a turn.
pub(super) fn flight_attitude(velocity: Vec3, yaw_rate: f32) -> (f32, f32) {
    let pitch = velocity.y.atan2(velocity.xz().length().max(LEVEL_SPEED));
    let roll = -BANK * yaw_rate;
    (
        pitch.clamp(-MAX_ANGLE, MAX_ANGLE),
        roll.clamp(-MAX_ANGLE, MAX_ANGLE),
    )
}

/// What a flyer drawn did last frame, and the smoothed attitude it is drawn at.
#[derive(Component, Default)]
pub struct Attitude {
    last: Option<(Vec3, f32)>,
    velocity: Vec3,
    yaw_rate: f32,
    pitch: f32,
    roll: f32,
}

/// Tilts the model of each pack flyer along its flight, and levels it when it is still.
pub fn tilt_flyers(
    mut commands: Commands,
    time: Res<Time>,
    mut mobs: Query<
        (Entity, &Mob, &Transform, Option<&mut Attitude>, &Children),
        Without<MobModel>,
    >,
    mut models: Query<&mut Transform, With<MobModel>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let ease = 1.0 - (-dt / EASE_SECONDS).exp();
    for (entity, mob, transform, attitude, children) in &mut mobs {
        if !matches!(mob.kind, MobKind::Pack(_)) || !content().mob(mob.kind).flies {
            continue;
        }
        let Some(mut attitude) = attitude else {
            commands.entity(entity).insert(Attitude::default());
            continue;
        };
        let yaw = transform.rotation.to_euler(EulerRot::YXZ).0;
        if let Some((position, last_yaw)) = attitude.last {
            let velocity = (transform.translation - position) / dt;
            let turn = (yaw - last_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            attitude.velocity = attitude.velocity.lerp(velocity, ease);
            attitude.yaw_rate += (turn / dt - attitude.yaw_rate) * ease;
        }
        attitude.last = Some((transform.translation, yaw));
        let (pitch, roll) = flight_attitude(attitude.velocity, attitude.yaw_rate);
        attitude.pitch += (pitch - attitude.pitch) * ease;
        attitude.roll += (roll - attitude.roll) * ease;
        // The model faces -Z: raising its nose turns it about +X
        let tilt = Quat::from_rotation_x(attitude.pitch) * Quat::from_rotation_z(attitude.roll);
        for &child in children {
            if let Ok(mut model) = models.get_mut(child) {
                model.rotation = tilt;
            }
        }
    }
}

#[cfg(test)]
mod flight_attitude {
    use super::*;

    #[test]
    fn a_climb_pitches_the_nose_up_and_a_dive_down() {
        // A climb of 45 degrees is past the limit: the clamp wins
        assert_eq!(flight_attitude(Vec3::new(0.0, 4.0, 4.0), 0.0).0, 0.6);
        let gentle = flight_attitude(Vec3::new(0.0, 1.0, 4.0), 0.0).0;
        assert!((gentle - 1.0_f32.atan2(4.0)).abs() < 1e-6);
        assert_eq!(flight_attitude(Vec3::new(0.0, -10.0, 1.0), 0.0).0, -0.6);
        assert_eq!(flight_attitude(Vec3::new(3.0, 0.0, 0.0), 0.0).0, 0.0);
    }

    #[test]
    fn a_slow_drifter_stays_nearly_level() {
        // A parasol rising at 1 b/s with 0.3 b/s of drift, then sinking: well within the limit
        let rising = flight_attitude(Vec3::new(0.3, 1.0, 0.0), 0.0).0;
        assert!((rising - 1.0_f32.atan2(4.0)).abs() < 1e-6);
        let sinking = flight_attitude(Vec3::new(0.0, -1.0, 0.3), 0.0).0;
        assert!((sinking + 1.0_f32.atan2(4.0)).abs() < 1e-6);
    }

    #[test]
    fn a_turn_banks_into_it() {
        assert!((flight_attitude(Vec3::ZERO, 1.0).1 + 0.35).abs() < 1e-6);
        assert_eq!(flight_attitude(Vec3::ZERO, 5.0).1, -0.6);
        assert_eq!(flight_attitude(Vec3::ZERO, -5.0).1, 0.6);
    }

    #[test]
    fn standing_still_levels_out() {
        assert_eq!(flight_attitude(Vec3::ZERO, 0.0), (0.0, 0.0));
    }
}
