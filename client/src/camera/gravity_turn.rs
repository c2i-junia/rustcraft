//! The view of a player whose gravity changes (`Player::gravity`): its look is kept in the new
//! frame (`reupright`), and the view eases from where it was drawn to there over
//! `ViewSettings::gravity_turn_ms`. The body turns at once: the camera as the simulation knows
//! it, which the inputs and the aim read, is the turned one, and the eased view is drawn only,
//! given back at the start of the next frame, as `EyeThroughPortal` does.

use super::{CameraController, ViewSettings};
use crate::player::CurrentPlayerMarker;
use bevy::prelude::*;
use shared::gravity::Gravity;
use shared::players::constants::MAX_PITCH_DEGREES;
use shared::players::movement::Look;
use shared::world::solar::Crossing;

/// The rotation of a camera that looks so in the frame of `gravity`, before its roll.
pub fn view_rotation(gravity: Gravity, look: Look) -> Quat {
    gravity.rotation() * look.rotation()
}

/// The look in the frame of `gravity` of a camera that looks so in the world, as under `Down`:
/// what a mod turns the player to (`ServerToClientMessage::ModLook`). Where it looks is kept,
/// its pitch clamped; under `Down` it is the same look.
pub fn frame_look(gravity: Gravity, world: Look) -> Look {
    if gravity == Gravity::Down {
        return world;
    }
    let ahead = gravity.to_local(world.rotation() * Vec3::NEG_Z);
    let max_pitch = MAX_PITCH_DEGREES.to_radians();
    Look {
        yaw: (-ahead.x).atan2(-ahead.z),
        pitch: (-ahead.y)
            .clamp(-1.0, 1.0)
            .asin()
            .clamp(-max_pitch, max_pitch),
    }
}

/// The sine of the pitch, in the new frame, past which a kept look is steep: about 45°.
const STEEP: f32 = 0.7;
/// The length of the part of a direction across the up under which it gives no heading.
const NO_HEADING: f32 = 0.05;

/// The look in the frame of `to` of a player that looked so in the frame of `from`: where it
/// looks is kept, upright in the new frame. When that look is steep in the new frame, its part
/// across the new up is small and may point back, which rolls the view over: walking into a
/// wall that becomes the floor while looking a little down, the view would turn by 180°. The
/// heading is then also taken from the top of the old view, and the look of the two that turns
/// the view the least wins.
pub fn reupright(from: Gravity, look: Look, to: Gravity) -> Look {
    upright_look(view_rotation(from, look), to)
}

/// The look in the frame of `to` of a camera turned by `old` in the world (`reupright`).
fn upright_look(old: Quat, to: Gravity) -> Look {
    let local = to.rotation().inverse() * old;
    let (forward, up) = (local * Vec3::NEG_Z, local * Vec3::Y);
    let max_pitch = MAX_PITCH_DEGREES.to_radians();
    let pitch = (-forward.y)
        .clamp(-1.0, 1.0)
        .asin()
        .clamp(-max_pitch, max_pitch);
    let yaw_of = |heading: Vec2| (-heading.x).atan2(-heading.y);
    let kept = Look {
        yaw: yaw_of(forward.xz()),
        pitch,
    };
    // Of an upright view looking down toward h, the top of the view leans toward h; looking
    // up, away from it
    let ahead = up.xz() * if forward.y > 0.0 { -1.0 } else { 1.0 };
    if forward.y.abs() <= STEEP || ahead.length() <= NO_HEADING {
        return kept;
    }
    let topped = Look {
        yaw: yaw_of(ahead),
        pitch,
    };
    let turn = |look: Look| old.angle_between(view_rotation(to, look));
    if forward.xz().length() < NO_HEADING || turn(topped) < turn(kept) {
        topped
    } else {
        kept
    }
}

/// The look in the frame of `to` of a player that looked so in the frame of `from` and was
/// carried over an edge to the face of `to`, as walking over the edge of a body (a sky islet):
/// the view turns with the body, by the quarter turn from the old up to the new, so that what
/// was ahead along the old face is ahead along the new one, the pitch kept. Walking off a top
/// face looking ahead, the view goes on down the side rather than staring at the sky, as
/// `reupright` would have it. Only for a look over the edge, out along the new up: one toward
/// the new face (a body falling onto it), and a half turn, which has no edge, are
/// `reupright`'s.
pub fn carry(from: Gravity, look: Look, to: Gravity) -> Look {
    let over = (view_rotation(from, look) * Vec3::NEG_Z).dot(to.up()) > 0.0;
    if from.up().dot(to.up()) != 0.0 || !over {
        return reupright(from, look, to);
    }
    let turned = Quat::from_rotation_arc(from.up(), to.up()) * view_rotation(from, look);
    let forward = to.rotation().inverse() * turned * Vec3::NEG_Z;
    let max_pitch = MAX_PITCH_DEGREES.to_radians();
    Look {
        yaw: (-forward.x).atan2(-forward.z),
        pitch: (-forward.y)
            .clamp(-1.0, 1.0)
            .asin()
            .clamp(-max_pitch, max_pitch),
    }
}

/// How far a player may move in a frame for its view to ease when its gravity changes: a flip
/// moves the centre by less than 2 blocks, a respawn or a teleport much more.
pub(crate) const MAX_EASED_SHIFT: f32 = 4.0;

/// How fast the view is set upright after a crossing between two frames of the solar system, in
/// radians a second: nothing the player did turned it, and all the sky turns with it.
const UPRIGHT_SPEED: f32 = 0.25;

/// The view's ease to a new gravity, and the camera as the simulation knows it while the eased
/// view is drawn.
#[derive(Resource, Default)]
pub struct GravityTurn {
    /// Set by `camera_control_system` in the frame the gravity changed.
    pending: bool,
    /// The camera as it was drawn the frame before, and the centre of the player then.
    drawn: Option<(Transform, Vec3)>,
    /// The camera the simulation knows, while the eased view is drawn.
    known: Option<Transform>,
    ease: Option<Ease>,
}

impl GravityTurn {
    /// The gravity of the player changed this frame: its view eases from where it was drawn.
    pub fn begin(&mut self) {
        self.pending = true;
    }

    /// The player went with `crossing` into another frame of the solar system
    /// (`shared::world::solar`): its camera, and the ease under way, turn with it, so that the
    /// sky and its ship stay where they were in the view.
    pub fn carry(&mut self, crossing: &Crossing, camera: &mut Transform) {
        camera.translation = crossing.point(camera.translation);
        camera.rotation = crossing.turn * camera.rotation;
        if let Some((drawn, centre)) = &mut self.drawn {
            drawn.translation = crossing.point(drawn.translation);
            drawn.rotation = crossing.turn * drawn.rotation;
            *centre = crossing.point(*centre);
        }
        if let Some(ease) = &mut self.ease {
            ease.rotation = crossing.turn * ease.rotation * crossing.turn.inverse();
            ease.offset = crossing.turn * ease.offset;
        }
    }

    /// Carries the view of a player on its feet with `crossing`, where its gravity is
    /// `gravity`: what is not upright there is eased away.
    pub fn cross(
        &mut self,
        crossing: &Crossing,
        gravity: Gravity,
        controller: &mut CameraController,
        camera: &mut Transform,
    ) {
        self.carry(crossing, camera);
        let look = Look {
            yaw: controller.angle_x,
            pitch: controller.angle_y,
        };
        let known = view_rotation(controller.gravity, look);
        let left = self
            .ease
            .as_ref()
            .map_or(Quat::IDENTITY, Ease::rotation_left);
        let known = crossing.turn * known;
        let seen = left * known;
        let look = upright_look(known, gravity);
        (controller.angle_x, controller.angle_y) = (look.yaw, look.pitch);
        controller.gravity = gravity;
        let rotation = seen * view_rotation(gravity, look).inverse();
        self.ease = Some(Ease {
            rotation,
            offset: Vec3::ZERO,
            least: rotation.angle_between(Quat::IDENTITY) / UPRIGHT_SPEED,
            elapsed: 0.0,
            left: 1.0,
        });
    }
}

/// From the view drawn to the turned camera: the rotation and the offset of the drawn view from
/// it, which go to nothing, and the seconds gone.
struct Ease {
    rotation: Quat,
    offset: Vec3,
    /// The least it lasts, in seconds, but for who wants no ease at all.
    least: f32,
    elapsed: f32,
    /// How much of it was drawn left last.
    left: f32,
}

impl Ease {
    fn rotation_left(&self) -> Quat {
        Quat::IDENTITY.slerp(self.rotation, self.left)
    }
}

/// Slow at both ends.
pub(crate) fn ease_in_out(k: f32) -> f32 {
    if k < 0.5 {
        2.0 * k * k
    } else {
        1.0 - (-2.0 * k + 2.0).powi(2) / 2.0
    }
}

/// Draws the camera between where it was drawn when the gravity changed and where it is now,
/// the eye moving with it. Runs after `camera_control_system`, which places the turned camera.
pub fn ease_the_gravity_turn(
    mut turn: ResMut<GravityTurn>,
    settings: Res<ViewSettings>,
    time: Res<Time>,
    mut camera: Query<&mut Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    player: Query<&Transform, With<CurrentPlayerMarker>>,
) {
    let (Ok(mut camera), Ok(player)) = (camera.single_mut(), player.single()) else {
        return;
    };
    let centre = player.translation;
    let duration = settings.gravity_turn_secs();
    if std::mem::take(&mut turn.pending) {
        turn.ease = match turn.drawn {
            Some((drawn, from)) if duration > 0.0 && from.distance(centre) < MAX_EASED_SHIFT => {
                Some(Ease {
                    rotation: drawn.rotation * camera.rotation.inverse(),
                    offset: drawn.translation - camera.translation,
                    least: 0.0,
                    elapsed: 0.0,
                    left: 1.0,
                })
            }
            _ => None,
        };
    }
    if let Some(ease) = &mut turn.ease {
        let lasts = if duration > 0.0 {
            duration.max(ease.least)
        } else {
            0.0
        };
        let k = (ease.elapsed / lasts).min(1.0);
        ease.elapsed += time.delta_secs();
        let e = ease_in_out(if k.is_nan() { 1.0 } else { k });
        ease.left = 1.0 - e;
        let known = *camera;
        camera.rotation = ease.rotation.slerp(Quat::IDENTITY, e) * known.rotation;
        camera.translation = known.translation + ease.offset * (1.0 - e);
        turn.known = Some(known);
        if k >= 1.0 || k.is_nan() {
            turn.ease = None;
        }
    }
    turn.drawn = Some((*camera, centre));
}

/// Puts the camera back where the simulation knows it, if the eased view was drawn the frame
/// before (`ease_the_gravity_turn`).
pub fn give_the_turned_view_back(
    mut turn: ResMut<GravityTurn>,
    mut camera: Query<&mut Transform, With<CameraController>>,
) {
    if let (Some(known), Ok(mut camera)) = (turn.known.take(), camera.single_mut()) {
        *camera = known;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    fn forward(gravity: Gravity, look: Look) -> Vec3 {
        view_rotation(gravity, look) * Vec3::NEG_Z
    }

    /// Looks all around, from straight down to straight up.
    fn looks() -> impl Iterator<Item = Look> {
        (0..16).flat_map(|i| {
            (-8..=8).map(move |j| Look {
                yaw: i as f32 * PI / 8.0 - PI,
                pitch: j as f32 * 1.5 / 8.0,
            })
        })
    }

    #[test]
    fn carried_over_an_edge_the_look_goes_on_along_the_new_face() {
        // walking east on the top of a body, looking ahead and a little down, over its east
        // edge: the new floor is its east face, whose up is east
        let look = Look {
            yaw: -FRAC_PI_2,
            pitch: 0.2,
        };
        assert!(forward(Gravity::Down, look).x > 0.9, "east");
        let carried = carry(Gravity::Down, look, Gravity::West);
        let ahead = forward(Gravity::West, carried);
        // down the east face, as much down into the face as before
        assert!(ahead.y < -0.9, "{ahead}");
        assert!((carried.pitch - look.pitch).abs() < 1e-5);
        // the same from every face to every face across an edge, whatever the look
        for from in Gravity::ALL {
            for to in Gravity::ALL {
                if from.up().dot(to.up()) != 0.0 {
                    continue;
                }
                for look in looks().filter(|look| look.pitch.abs() < 1.4) {
                    let before = forward(from, look);
                    let carried = carry(from, look, to);
                    if before.dot(to.up()) <= 0.0 {
                        // looking at the new face, not over the edge
                        assert_eq!(carried, reupright(from, look, to));
                        continue;
                    }
                    let after = forward(to, carried);
                    let turn = Quat::from_rotation_arc(from.up(), to.up());
                    assert!((turn * before - after).length() < 1e-4, "{from:?} {to:?}");
                }
            }
        }
    }

    #[test]
    fn under_the_worlds_gravity_the_view_is_the_cameras_of_before() {
        for look in looks() {
            assert_eq!(
                view_rotation(Gravity::Down, look),
                Quat::from_rotation_y(look.yaw) * Quat::from_rotation_x(-look.pitch)
            );
        }
    }

    /// In every frame, the yaw is where the player walks: the forward of the view brought into
    /// the frame (as `wished_direction` does with the inputs' camera) has the yaw's heading, and
    /// the mouse turns the view about the frame's up.
    #[test]
    fn the_look_is_in_the_frame_of_the_gravity() {
        for gravity in Gravity::ALL {
            for look in looks() {
                let local = gravity.to_local(forward(gravity, look));
                let heading = Vec2::new(-look.yaw.sin(), -look.yaw.cos());
                assert!(
                    (local.xz().normalize() - heading).length() < 1e-4,
                    "{gravity:?} {look:?}: {local}"
                );
                assert!((local.y + look.pitch.sin()).abs() < 1e-5, "{gravity:?}");
                // The yaw turns about the up of the frame
                let turned = Look {
                    yaw: look.yaw + 0.3,
                    ..look
                };
                let about = Quat::from_axis_angle(gravity.up(), 0.3);
                let wanted = about * forward(gravity, look);
                assert!((forward(gravity, turned) - wanted).length() < 1e-4);
                // The top of the view leans to the up of the frame
                let up = view_rotation(gravity, look) * Vec3::Y;
                assert!((up.dot(gravity.up()) - look.pitch.cos()).abs() < 1e-5);
            }
        }
    }

    /// A quarter turn onto a wall keeps where the player looks, whenever the look is not steep
    /// in the new frame.
    #[test]
    fn a_quarter_turn_keeps_where_the_player_looks() {
        for to in [Gravity::North, Gravity::South, Gravity::East, Gravity::West] {
            for look in looks() {
                let before = forward(Gravity::Down, look);
                if before.dot(to.up()).abs() > STEEP {
                    continue;
                }
                let after = reupright(Gravity::Down, look, to);
                assert!(
                    (forward(to, after) - before).length() < 1e-4,
                    "{to:?} {look:?}: {after:?}"
                );
                // And back, when the look is not steep in the world's frame either
                if before.y.abs() > STEEP {
                    continue;
                }
                let back = reupright(to, after, Gravity::Down);
                let back = forward(Gravity::Down, back);
                assert!((back - before).length() < 1e-4, "{to:?} {look:?}");
            }
        }
    }

    /// Walking north into a wall that becomes the floor, looking a little down: the look, kept,
    /// would point down at the wall with the view upside down. The top of the old view, the
    /// wall going up, becomes ahead: the smaller turn.
    #[test]
    fn a_steep_look_takes_the_smaller_turn() {
        let look = Look {
            yaw: 0.0,
            pitch: 20f32.to_radians(),
        };
        let old = view_rotation(Gravity::Down, look);
        let after = reupright(Gravity::Down, look, Gravity::North);
        let new = view_rotation(Gravity::North, after);
        let ahead = new * Vec3::NEG_Z;
        // Still at the wall, 70° down in the new frame, toward where the wall goes up
        assert!((after.pitch - 70f32.to_radians()).abs() < 1e-4, "{after:?}");
        assert!(ahead.y > 0.3 && ahead.z < -0.9, "{ahead}");
        assert!(old.angle_between(new) < 45f32.to_radians());
        // The look kept exactly would have turned the view by nearly half a turn
        let kept = Look {
            yaw: PI,
            pitch: after.pitch,
        };
        assert!((forward(Gravity::North, kept) - old * Vec3::NEG_Z).length() < 1e-4);
        assert!(old.angle_between(view_rotation(Gravity::North, kept)) > 2.5);
        // Looking straight at the wall, the look gives no heading at all: the top of the view
        let straight = reupright(
            Gravity::Down,
            Look {
                yaw: 0.0,
                pitch: 0.0,
            },
            Gravity::North,
        );
        let ahead = forward(Gravity::North, straight);
        assert!(ahead.y > 0.0 && ahead.z < -0.99, "{ahead}");
    }

    /// Onto the ceiling, the look is kept and the view turns over about it.
    #[test]
    fn a_half_turn_keeps_the_look_and_turns_the_view_over() {
        for look in looks() {
            let before = forward(Gravity::Down, look);
            if before.y.abs() > STEEP {
                continue;
            }
            let after = reupright(Gravity::Down, look, Gravity::Up);
            assert!(
                (forward(Gravity::Up, after) - before).length() < 1e-4,
                "{look:?}"
            );
            assert!(
                (after.pitch + look.pitch).abs() < 1e-4,
                "{look:?} {after:?}"
            );
            let up = view_rotation(Gravity::Up, after) * Vec3::Y;
            assert!(up.y < 0.0, "{look:?}");
        }
        // Level, the view only rolls over
        let level = Look {
            yaw: FRAC_PI_2,
            pitch: 0.0,
        };
        let after = reupright(Gravity::Down, level, Gravity::Up);
        let roll =
            view_rotation(Gravity::Down, level).angle_between(view_rotation(Gravity::Up, after));
        assert!((roll - PI).abs() < 1e-3, "{roll}");
    }

    /// A mod turns the player to a look in the world (`ModLook`): in any frame, the view then
    /// looks that way, upright in the frame; under the world's gravity, the look is the mod's.
    #[test]
    fn a_look_given_in_the_world_is_kept_in_the_frame() {
        let max_pitch = MAX_PITCH_DEGREES.to_radians();
        for world in looks() {
            assert_eq!(frame_look(Gravity::Down, world), world);
            let ahead = forward(Gravity::Down, world);
            for gravity in Gravity::ALL {
                let look = frame_look(gravity, world);
                // Steeper than the pitch allows in the frame, the look is clamped
                if gravity.to_local(ahead).y.abs() >= max_pitch.sin() - 1e-3 {
                    continue;
                }
                assert!(
                    (forward(gravity, look) - ahead).length() < 1e-4,
                    "{gravity:?} {world:?} {look:?}"
                );
            }
        }
        // Standing on an east wall, a mod's look north stays north, level in the frame
        let north = frame_look(Gravity::East, Look::default());
        assert!(
            north.pitch.abs() < 1e-6 && north.yaw.abs() < 1e-6,
            "{north:?}"
        );
    }

    #[test]
    fn the_ease_is_slow_at_both_ends() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        assert!(ease_in_out(0.1) < 0.1 && ease_in_out(0.9) > 0.9);
    }

    mod in_an_app {
        use super::*;
        use crate::camera::{camera_control_system, Zoom};
        use crate::player::{body_transform, PlayerBody};
        use crate::ui::hud::UIMode;
        use crate::world::ClientWorldMap;
        use bevy::input::mouse::MouseMotion;
        use bevy::time::TimeUpdateStrategy;
        use bevy::window::PrimaryWindow;
        use shared::players::{constants::EYE_HEIGHT, Player, ViewMode};
        use web_time::Duration;

        const CENTRE: Vec3 = Vec3::new(0.5, 70.5, 0.5);
        const FRAME_MS: u64 = 50;

        /// The camera placed on a player at `CENTRE`, with the view turning to a new gravity in
        /// `turn_ms`.
        fn placed(view: ViewMode, turn_ms: f32) -> (App, Entity, Entity) {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .add_message::<MouseMotion>()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    FRAME_MS,
                )))
                .insert_resource(view)
                .insert_resource(UIMode::Closed)
                .insert_resource(ViewSettings {
                    gravity_turn_ms: turn_ms,
                    ..default()
                })
                .init_resource::<Zoom>()
                .init_resource::<ClientWorldMap>()
                .init_resource::<GravityTurn>()
                .init_resource::<crate::vehicles::pilot::Pilot>()
                .add_systems(First, give_the_turned_view_back)
                .add_systems(
                    Update,
                    (camera_control_system, ease_the_gravity_turn).chain(),
                );
            app.world_mut().spawn((Window::default(), PrimaryWindow));
            let player = app
                .world_mut()
                .spawn((
                    CurrentPlayerMarker {},
                    Transform::from_translation(CENTRE),
                    Player {
                        position: CENTRE,
                        ..default()
                    },
                ))
                .with_children(|player| {
                    player.spawn((PlayerBody, body_transform(1.8, 1.0)));
                })
                .id();
            let camera = app
                .world_mut()
                .spawn((
                    Camera::default(),
                    Transform::default(),
                    CameraController {
                        angle_x: 0.4,
                        angle_y: 0.2,
                        ..default()
                    },
                ))
                .id();
            (app, player, camera)
        }

        fn turn_to(app: &mut App, player: Entity, gravity: Gravity) {
            app.world_mut().get_mut::<Player>(player).unwrap().gravity = gravity;
        }

        fn camera(app: &App, camera: Entity) -> Transform {
            *app.world().get::<Transform>(camera).unwrap()
        }

        #[test]
        fn the_eyes_are_along_the_up_of_the_gravity() {
            for gravity in Gravity::ALL {
                let (mut app, player, id) = placed(ViewMode::FirstPerson, 0.0);
                turn_to(&mut app, player, gravity);
                app.update();
                let placed = camera(&app, id);
                let eyes = CENTRE + gravity.up() * EYE_HEIGHT;
                assert!(placed.translation.distance(eyes) < 1e-5, "{gravity:?}");
                assert!(placed.up().dot(gravity.up()) > 0.0, "{gravity:?}");
            }
        }

        /// Behind the player in third person, the camera is placed in the frame: on the ceiling,
        /// looking up in its frame (down in the world, as before the turn), the camera is below
        /// the player in its frame, above it in the world, the view's top along the frame's up.
        #[test]
        fn the_third_person_camera_is_behind_the_player_in_its_frame() {
            let (mut app, player, id) = placed(ViewMode::ThirdPerson, 0.0);
            turn_to(&mut app, player, Gravity::Up);
            app.update();
            let placed = camera(&app, id);
            let controller = app.world().get::<CameraController>(id).unwrap();
            let look = Look {
                yaw: controller.angle_x,
                pitch: controller.angle_y,
            };
            assert!(look.pitch < 0.0, "{look:?}");
            assert!(placed.translation.y > CENTRE.y, "{placed:?}");
            let toward = (CENTRE - placed.translation).normalize();
            assert!(placed.forward().dot(toward) > 0.9999);
            assert!((placed.forward().as_vec3() - forward(Gravity::Up, look)).length() < 1e-4);
            assert!(placed.up().y < 0.0);
        }

        /// On a change of gravity, the camera the simulation knows turns at once, keeping where
        /// the player looks, while the view drawn eases there from where it was.
        #[test]
        fn the_view_eases_to_a_new_gravity_and_the_body_turns_at_once() {
            let (mut app, player, id) = placed(ViewMode::FirstPerson, 300.0);
            app.update();
            let before = camera(&app, id);
            turn_to(&mut app, player, Gravity::Up);
            app.update();
            // Drawn where it was
            let drawn = camera(&app, id);
            assert!(drawn.rotation.angle_between(before.rotation) < 1e-3);
            assert!(drawn.translation.distance(before.translation) < 1e-4);
            // Known turned: the next frame's inputs read it
            app.world_mut().run_schedule(First);
            let known = camera(&app, id);
            assert!(known.translation.distance(CENTRE - Vec3::Y * EYE_HEIGHT) < 1e-5);
            assert!(known.up().y < 0.0);
            assert!((known.forward().as_vec3() - before.forward().as_vec3()).length() < 1e-4);
            let start = drawn.rotation.angle_between(known.rotation);
            assert!(start > 3.0, "{start}");
            // Halfway, half turned
            let mut previous = start;
            for _ in 0..3 {
                app.update();
                let left = camera(&app, id).rotation.angle_between(known.rotation);
                assert!(left < previous, "{left} after {previous}");
                previous = left;
            }
            assert!(previous > 0.1 && previous < start - 0.1, "{previous}");
            // Turned after 300 ms
            for _ in 0..4 {
                app.update();
            }
            let done = camera(&app, id);
            assert!(done.rotation.angle_between(known.rotation) < 1e-3);
            assert!(done.translation.distance(known.translation) < 1e-5);
            assert!(app.world().resource::<GravityTurn>().ease.is_none());
        }

        #[test]
        fn without_an_ease_or_after_a_jump_the_view_turns_at_once() {
            let (mut app, player, id) = placed(ViewMode::FirstPerson, 0.0);
            app.update();
            turn_to(&mut app, player, Gravity::Up);
            app.update();
            assert!(camera(&app, id).up().y < -0.9);
            // A respawn far away
            let (mut app, player, id) = placed(ViewMode::FirstPerson, 300.0);
            app.update();
            turn_to(&mut app, player, Gravity::Up);
            app.world_mut()
                .get_mut::<Transform>(player)
                .unwrap()
                .translation += Vec3::X * 50.0;
            app.update();
            assert!(camera(&app, id).up().y < -0.9);
        }
    }

    /// The bug caught: the sky and the ship turning about a player whose frame turns as it
    /// leaves the Earth, or its look lost.
    #[test]
    fn a_crossing_turns_the_camera_with_what_it_sees_and_then_sets_it_upright() {
        let crossing = Crossing {
            from: Vec3::new(10.0, 1616.0, 5.0),
            to: Vec3::new(900.0, 12_000.0, -300.0),
            turn: Quat::from_axis_angle(Vec3::new(0.6, 0.0, 0.8), 0.5),
            boost: Vec3::ZERO,
        };
        for look in looks().filter(|look| look.pitch.abs() < 0.9) {
            let before = view_rotation(Gravity::Down, look);
            let mut controller = CameraController {
                angle_x: look.yaw,
                angle_y: look.pitch,
                ..default()
            };
            let mut camera = Transform::from_rotation(before);
            let mut turn = GravityTurn::default();
            turn.cross(&crossing, Gravity::Down, &mut controller, &mut camera);
            let known = view_rotation(
                controller.gravity,
                Look {
                    yaw: controller.angle_x,
                    pitch: controller.angle_y,
                },
            );
            let left = turn.ease.as_ref().unwrap();
            // drawn first as the crossing turned it, then eased to the same look, upright
            let drawn = left.rotation * known;
            assert!(drawn.angle_between(crossing.turn * before) < 1e-2);
            let ahead = crossing.turn * before * Vec3::NEG_Z;
            if ahead.y.abs() < STEEP {
                assert!((known * Vec3::NEG_Z).distance(ahead) < 1e-2, "{look:?}");
            }
        }
    }
}
