//! What the stance of a player shows: a sneaking player crouches and the camera lowers its
//! eyes with it, lower as it charges the Spring Soles, lower still while it slides, a sprinting
//! one sees wider, and a zooming one narrower. A player whose gravity turned lies along it.

use bevy::prelude::*;
use shared::gravity::Gravity;
use shared::players::Player;

use crate::camera::{ease_in_out, CameraController, ViewSettings, Zoom, MAX_EASED_SHIFT};

use super::interpolation::RemoteMotion;
use super::CurrentPlayerMarker;

/// The body of a player, a child of its entity, squashed toward the feet while it sneaks or
/// slides. The entity of the player stays at its position, which the other systems read.
#[derive(Component)]
pub struct PlayerBody;

pub use shared::players::constants::SNEAK_BODY_SCALE;
use shared::players::constants::{SLIDE_BODY_SCALE, SPRING_BODY_SCALE, SPRING_CHARGE_MS};

/// Field of view of a sprinting player, relative to the one the player set.
pub(crate) const SPRINT_FOV_SCALE: f32 = 1.1;

/// Field of view of a gliding player at `GLIDE_FOV_SPEED` and faster, relative to the one the
/// player set: it widens with the speed of the glide.
const GLIDE_FOV_SCALE: f32 = 1.25;
const GLIDE_FOV_SPEED: f32 = 50.0;

/// Field of view of a player on the grapple's chain at `ROPE_FOV_SPEED` and faster: it widens
/// with the speed of the swing and of the pull.
const ROPE_FOV_SCALE: f32 = 1.15;
const ROPE_FOV_SPEED: f32 = 24.0;

/// How fast the body and the field of view follow the stance: the share of the way left that
/// is covered in a second, as an exponential decay rate.
const STANCE_EASING: f32 = 15.0;

/// The share of the way to the stance covered in a frame of `delta` seconds.
fn easing(delta: f32) -> f32 {
    1.0 - (-delta * STANCE_EASING).exp()
}

/// The local transform of the body of a player of `height` at `scale` of its standing height:
/// its feet stay where they are.
pub fn body_transform(height: f32, scale: f32) -> Transform {
    Transform::from_translation(Vec3::Y * (-height * (1.0 - scale) / 2.0))
        .with_scale(Vec3::new(1.0, scale, 1.0))
}

/// Eases the body of each player toward its stance.
pub fn crouch_bodies_system(
    time: Res<Time>,
    players: Query<(&Player, &Children)>,
    mut bodies: Query<&mut Transform, With<PlayerBody>>,
) {
    let t = easing(time.delta_secs());
    for (player, children) in &players {
        let target = if player.footwork.sliding {
            SLIDE_BODY_SCALE
        } else if player.is_sneaking {
            // Lower still as the Spring Soles charge
            let charge = player.footwork.spring_ms as f32 / SPRING_CHARGE_MS as f32;
            SNEAK_BODY_SCALE.lerp(SPRING_BODY_SCALE, charge)
        } else {
            1.0
        };
        let mut children = bodies.iter_many_mut(children);
        while let Some(mut body) = children.fetch_next() {
            if body.scale.y == target {
                continue;
            }
            let mut scale = body.scale.y.lerp(target, t);
            if (scale - target).abs() < 1e-3 {
                scale = target;
            }
            *body = body_transform(player.height, scale);
        }
    }
}

/// The turn of the body of a player to its gravity (`Player::gravity`): the entity of the player
/// is turned by the frame's rotation, so that its body, its label, what it holds and wears lie
/// along it, and its model looks and walks in the frame.
#[derive(Component, Default, Debug)]
pub struct BodyTurn {
    /// The gravity the body turns to, none before the body is first placed.
    gravity: Option<Gravity>,
    /// The rotation the body turns from, and the seconds since it started.
    from: Quat,
    elapsed: f32,
    /// Where the body was the frame before.
    last: Vec3,
}

/// The turn of the vehicle a player at `position` sits in, or rides in space, where its deck may
/// be turned any way: its body is turned with it.
fn deck_under(player: &Player, position: Vec3, world: &shared::world::ChunkMap) -> Option<Quat> {
    let (_, vehicle) = match player.deck {
        Some(deck) => (deck.vehicle, world.vehicles().get(deck.vehicle)?),
        None => world.vehicles().near(position, 0.0).next()?,
    };
    let turns = match player.sitting {
        Some(seat) => vehicle.block(seat.at).is_some(),
        None => shared::vehicles::flight::in_space(world, position.y, false),
    };
    turns.then_some(vehicle.pose.rotation)
}

/// Turns the body of each player to its gravity, the others' to the one of the state they are
/// drawn at (`interpolation`). When the gravity changes, the body turns from where it was over
/// the view's turn (`ViewSettings::gravity_turn_ms`), at once after a teleport or a respawn, and
/// the first time it is placed.
pub fn turn_bodies_to_their_gravity(
    time: Res<Time>,
    settings: Res<ViewSettings>,
    world: Option<Res<crate::world::ClientWorldMap>>,
    mut players: Query<(
        &Player,
        Option<&RemoteMotion>,
        &mut Transform,
        &mut BodyTurn,
    )>,
) {
    let duration = settings.gravity_turn_secs();
    for (player, remote, mut transform, mut turn) in &mut players {
        let gravity = match remote {
            Some(remote) => match remote.shown() {
                Some(shown) => shown.gravity,
                None => continue,
            },
            None => player.gravity,
        };
        let position = transform.translation;
        let moved = position.distance(std::mem::replace(&mut turn.last, position));
        if turn.gravity != Some(gravity) {
            let eased = turn.gravity.is_some() && moved < MAX_EASED_SHIFT;
            turn.gravity = Some(gravity);
            turn.from = transform.rotation;
            turn.elapsed = if eased { 0.0 } else { f32::INFINITY };
        } else {
            turn.elapsed += time.delta_secs();
        }
        let target = world
            .as_deref()
            .and_then(|world| deck_under(player, position, &world.blocks))
            .unwrap_or_else(|| gravity.rotation());
        let rotation = if duration > 0.0 && turn.elapsed < duration {
            turn.from
                .slerp(target, ease_in_out(turn.elapsed / duration))
        } else {
            target
        };
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
}

/// Widens the field of view of the camera while the local player sprints, glides or swings,
/// and narrows it while they zoom, from the one the player set (`ViewSettings::fov`).
pub fn fov_system(
    time: Res<Time>,
    (zoom, settings, wobble, spell): (
        Res<Zoom>,
        Res<ViewSettings>,
        Option<Res<crate::scenery::veil::FovWobble>>,
        Option<Res<crate::spells::SpellFov>>,
    ),
    player: Query<&Player, With<CurrentPlayerMarker>>,
    mut projections: Query<&mut Projection, With<CameraController>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let scale = if player.is_gliding {
        let speed = (player.velocity.length() / GLIDE_FOV_SPEED).min(1.0);
        1.0 + (GLIDE_FOV_SCALE - 1.0) * speed
    } else if player.footwork.rope.is_some() {
        let speed = (player.velocity.length() / ROPE_FOV_SPEED).min(1.0);
        1.0 + (ROPE_FOV_SCALE - 1.0) * speed
    } else if player.is_sprinting {
        SPRINT_FOV_SCALE
    } else {
        1.0
    };
    // The veil of a portal's film swells and shrinks it a little (`scenery::veil`)
    let wobble = wobble.map_or(1.0, |wobble| wobble.0);
    // and a spell cast kicks it (`crate::spells::kick_fov`)
    let spell = spell.map_or(1.0, |spell| spell.0);
    // A photo camera at the eye sees through its lens, whatever the body does
    let target = match zoom.lens {
        Some(lens) => lens,
        None => settings.fov_radians() * scale * zoom.scale() * wobble * spell,
    };
    let t = easing(time.delta_secs());
    for mut projection in &mut projections {
        // Reached through `bypass_change_detection` first: a camera at its field of view must
        // not be marked changed every frame
        let Projection::Perspective(perspective) = projection.bypass_change_detection() else {
            continue;
        };
        if perspective.fov == target {
            continue;
        }
        let mut fov = perspective.fov.lerp(target, t);
        if (fov - target).abs() < 1e-4 {
            fov = target;
        }
        if let Projection::Perspective(perspective) = projection.as_mut() {
            perspective.fov = fov;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn a_crouched_body_keeps_its_feet_on_the_ground() {
        let height = 1.8;
        for scale in [1.0, SNEAK_BODY_SCALE, 0.5] {
            let body = body_transform(height, scale);
            let feet = body.translation.y - height * body.scale.y / 2.0;
            assert!(
                (feet + height / 2.0).abs() < 1e-6,
                "scale {scale}: feet at {feet}"
            );
        }
    }

    #[test]
    fn the_stance_is_reached_whatever_the_frame_rate() {
        for delta in [1.0 / 30.0, 1.0 / 144.0] {
            let mut scale = 1.0_f32;
            let frames = (0.5 / delta) as u32;
            for _ in 0..frames {
                scale = scale.lerp(SNEAK_BODY_SCALE, easing(delta));
            }
            assert!((scale - SNEAK_BODY_SCALE).abs() < 1e-3, "{delta}: {scale}");
        }
    }

    mod in_an_app {
        use super::*;
        use crate::player::interpolation::{interpolate_remote_players, RemoteClock, Snapshot};
        use bevy::time::TimeUpdateStrategy;
        use web_time::Duration;

        const CENTRE: Vec3 = Vec3::new(0.5, 70.5, 0.5);

        /// Frames of 50 ms, the bodies turning over the default 300 ms.
        fn app() -> App {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    50,
                )))
                .init_resource::<ViewSettings>()
                .init_resource::<RemoteClock>()
                .add_systems(
                    Update,
                    (interpolate_remote_players, turn_bodies_to_their_gravity).chain(),
                );
            app
        }

        fn player() -> Player {
            Player::new(2, "other".into(), CENTRE, Transform::default())
        }

        fn rotation(app: &App, entity: Entity) -> Quat {
            app.world().get::<Transform>(entity).unwrap().rotation
        }

        #[test]
        fn another_player_lies_along_its_gravity_from_the_first_state_drawn() {
            for gravity in Gravity::ALL {
                let mut app = app();
                // The time drawn is long past the states: the last one is drawn
                app.world_mut()
                    .resource_mut::<RemoteClock>()
                    .observe(0.0, 1000);
                let mut motion = RemoteMotion::default();
                motion.push(Snapshot::at(1, CENTRE, Quat::IDENTITY, gravity));
                let other = app
                    .world_mut()
                    .spawn((
                        player(),
                        Transform::from_translation(CENTRE),
                        motion,
                        BodyTurn::default(),
                    ))
                    .id();
                app.update();
                let turned = rotation(&app, other);
                assert_eq!(turned, gravity.rotation(), "{gravity:?}");
                assert!((turned * Vec3::Y - gravity.up()).length() < 1e-6);
                // The feet of the body, below its centre in the frame, are on the pull side
                let feet = turned * (Vec3::NEG_Y * 0.9);
                assert!((feet - gravity.pull().as_vec3() * 0.9).length() < 1e-6);
                if gravity == Gravity::Down {
                    assert_eq!(turned, Quat::IDENTITY, "the world's bodies are not turned");
                }
            }
        }

        #[test]
        fn a_body_turns_to_a_new_gravity_over_the_views_turn_and_at_once_after_a_teleport() {
            let mut app = app();
            let me = app
                .world_mut()
                .spawn((
                    player(),
                    Transform::from_translation(CENTRE),
                    BodyTurn::default(),
                ))
                .id();
            app.update();
            assert_eq!(rotation(&app, me), Quat::IDENTITY);

            app.world_mut().get_mut::<Player>(me).unwrap().gravity = Gravity::East;
            let east = Gravity::East.rotation();
            app.update();
            assert!(rotation(&app, me).angle_between(Quat::IDENTITY) < 1e-3);
            app.update();
            app.update();
            let halfway = rotation(&app, me).angle_between(Quat::IDENTITY);
            assert!(halfway > 0.1 && halfway < FRAC_PI_2 - 0.1, "{halfway}");
            for _ in 0..5 {
                app.update();
            }
            assert_eq!(rotation(&app, me), east);

            // A respawn far away under the world's gravity: no turn on the way
            let world = app.world_mut();
            world.get_mut::<Player>(me).unwrap().gravity = Gravity::Down;
            world.get_mut::<Transform>(me).unwrap().translation = CENTRE + Vec3::X * 50.0;
            app.update();
            assert_eq!(rotation(&app, me), Quat::IDENTITY);
        }
    }
}
