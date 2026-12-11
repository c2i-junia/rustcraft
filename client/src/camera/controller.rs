use crate::camera::{
    carry, reupright, view_rotation, CameraController, GravityTurn, ViewSettings, Zoom,
};
use crate::player::*;
use crate::ui::hud::UIMode;
use crate::world::ClientWorldMap;
use bevy::math::bounding::Aabb3d;
use bevy::{input::mouse::MouseMotion, prelude::*, window::PrimaryWindow};
use shared::players::constants::{EYE_HEIGHT, MAX_PITCH_DEGREES};
use shared::players::movement::Look;
use shared::players::ViewMode;
use shared::world::ChunkMap;

/// How far behind the player the camera is in third-person view.
const THIRD_PERSON_DISTANCE: f32 = 10.0;
/// Half the side of the box kept free of blocks around the third-person camera. The box holds
/// the corners of the near plane (0.18 from the camera at most, with the default near plane and
/// the field of view on a 21:9 screen), so that the plane never cuts through a block, even when
/// the camera grazes one.
pub(crate) const CAMERA_CLEARANCE: f32 = 0.25;
/// Step by which the camera's box moves away from the player while looking for room: smaller
/// than the box, so that it never steps over a block.
const CAMERA_PROBE_STEP: f32 = 0.1;
/// Halvings that narrow the gap between the last free step and the first blocked one, so that
/// the camera slides smoothly instead of moving by whole steps.
const CAMERA_PROBE_REFINEMENTS: u32 = 12;

/// How far from `target` the third-person camera can be along `direction`: the full
/// `distance`, or less when a block stands in the way, so that the camera never ends up
/// inside, behind or against the terrain.
pub(crate) fn unobstructed_distance(
    blocks: &ChunkMap,
    target: Vec3,
    direction: Vec3,
    distance: f32,
) -> f32 {
    let Some(direction) = direction.try_normalize() else {
        return distance;
    };
    let is_free = |d: f32| {
        let camera_box = Aabb3d::new(target + direction * d, Vec3::splat(CAMERA_CLEARANCE));
        !blocks.check_collision_box(&camera_box)
    };
    let mut free = 0.0;
    while free < distance {
        let next = (free + CAMERA_PROBE_STEP).min(distance);
        if !is_free(next) {
            let mut blocked = next;
            for _ in 0..CAMERA_PROBE_REFINEMENTS {
                let middle = (free + blocked) / 2.0;
                if is_free(middle) {
                    free = middle;
                } else {
                    blocked = middle;
                }
            }
            return free;
        }
        free = next;
    }
    distance
}

/// How far over the ship its chase camera in space is, as a share of its distance.
const CHASE_OVER: f32 = 0.2;

/// How far the camera of a glider rolls, in radians, for a turn of a radian a second, and at
/// most; and how fast it follows the turn, as an exponential rate. The roll is drawn only: about
/// the look, it changes nothing of where the glider goes.
const GLIDE_ROLL_PER_TURN: f32 = 0.12;
const GLIDE_MAX_ROLL: f32 = 0.35;
const GLIDE_ROLL_EASING: f32 = 6.0;

/// Turns the camera with the mouse and places it on the player (first person) or on a sphere
/// around it (third person), behind it or in front of it, in the frame of the player's gravity:
/// the mouse turns it about the frame's up, and the eyes are along it. When the gravity
/// changes, the look is kept in the new frame (`reupright`) and the view eases there
/// (`ease_the_gravity_turn`).
pub fn camera_control_system(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut mouse_motion_events: MessageReader<MouseMotion>,
    mut camera_query: Query<
        (&mut Transform, &mut CameraController),
        (With<Camera>, Without<CurrentPlayerMarker>),
    >,
    player_query: Query<
        (&Transform, &Children, &shared::players::Player),
        With<CurrentPlayerMarker>,
    >,
    bodies: Query<
        &Transform,
        (
            With<PlayerBody>,
            Without<Camera>,
            Without<CurrentPlayerMarker>,
        ),
    >,
    view_mode: Res<ViewMode>,
    ui_mode: Res<UIMode>,
    (zoom, settings): (Res<Zoom>, Res<ViewSettings>),
    world_map: Res<ClientWorldMap>,
    (time, mut roll, mut turn): (Res<Time>, Local<f32>, ResMut<GravityTurn>),
    mut pilot: ResMut<crate::vehicles::pilot::Pilot>,
    ring: Option<Res<crate::spells::Ring>>,
) {
    // The window can be missing while the app is closing, the player while it is spawning
    let (Ok(window), Ok((player_transform, children, player))) =
        (windows.single(), player_query.single())
    else {
        return;
    };
    let player_position = player_transform.translation;
    // The eyes go down with the body of a sneaking player, along the up of its gravity, and lie
    // on the pillow of a sleeper
    let eyes = match player.sleeping {
        Some(rest) => rest.eyes() - player_position,
        None => player.gravity.to_world(
            bodies
                .iter_many(children)
                .next()
                .map_or(Vec3::Y * EYE_HEIGHT, |body| {
                    body.translation + Vec3::Y * EYE_HEIGHT * body.scale.y
                }),
        ),
    };

    // if the window is not focused, ignore camera movement
    // nor while the spell wheel shows: the mouse picks a glyph on it (`crate::spells`)
    let choosing = ring.is_some_and(|ring| ring.frozen());
    if !window.focused || *ui_mode != UIMode::Closed || choosing {
        mouse_motion_events.clear();
    }
    let delta: Vec2 = mouse_motion_events.read().map(|event| event.delta).sum();
    let max_pitch = MAX_PITCH_DEGREES.to_radians();

    for (mut camera_transform, mut controller) in camera_query.iter_mut() {
        // aboard a ship in space, the view is the one of its deck or of its pilot
        if let Some(ride) = pilot.bypass_change_detection().ride_mut() {
            let sensitivity =
                settings.radians_per_pixel() * zoom.look_scale(settings.fov_radians());
            ride.mouse(-delta.x * sensitivity, delta.y * sensitivity);
            let view = ride.view();
            let ship = world_map.blocks.vehicles().get(ride.ship);
            *camera_transform = match (*view_mode, ship) {
                (ViewMode::FirstPerson, ship) => {
                    let up = ship.map_or(Vec3::Y, |ship| ship.pose.dir_to_world(Vec3::Y));
                    controller.distance = 0.0;
                    Transform::from_translation(player_position + up * eyes.length())
                        .with_rotation(view)
                }
                (mode, ship) => {
                    controller.distance =
                        crate::vehicles::chase_distance(player, &world_map.blocks)
                            .unwrap_or(THIRD_PERSON_DISTANCE);
                    // around the ship, from a little over it: what is ahead shows
                    let middle = ship
                        .filter(|_| ride.steers)
                        .map_or(player_position, |ship| ship.centre_of_mass())
                        + view * Vec3::Y * (controller.distance * CHASE_OVER);
                    let view = match mode {
                        ViewMode::ThirdPersonFront => {
                            view * Quat::from_rotation_y(std::f32::consts::PI)
                        }
                        _ => view,
                    };
                    let behind = view * Vec3::Z;
                    let distance = unobstructed_distance(
                        &world_map.blocks,
                        middle,
                        behind,
                        controller.distance,
                    );
                    Transform::from_translation(middle + behind * distance).with_rotation(view)
                }
            };
            // where the player looks, for all that reads it, and for the view once it is out
            controller.gravity = player.gravity;
            let look = Look::upright(player.gravity.rotation().inverse() * view, false);
            controller.angle_x = look.yaw;
            controller.angle_y = look.pitch;
            continue;
        }
        if controller.gravity != player.gravity {
            let look = Look {
                yaw: controller.angle_x,
                pitch: controller.angle_y,
            };
            // over the edge of a body (a sky islet), the view turns with the body; else it
            // keeps where it looks
            let over_an_edge = world_map
                .blocks
                .bodies()
                .pull(player.position, player.gravity)
                .is_some_and(|pull| pull.gravity == player.gravity);
            let look = if over_an_edge {
                carry(controller.gravity, look, player.gravity)
            } else {
                reupright(controller.gravity, look, player.gravity)
            };
            controller.angle_x = look.yaw;
            controller.angle_y = look.pitch;
            controller.gravity = player.gravity;
            turn.begin();
        }
        let frame = controller.gravity;
        let sensitivity = settings.radians_per_pixel() * zoom.look_scale(settings.fov_radians());
        // A glider leans into its turns: the camera rolls with the speed of the turn
        let seconds = time.delta_secs();
        let turn = if seconds > 0.0 {
            -delta.x * sensitivity / seconds
        } else {
            0.0
        };
        let lean = if player.is_gliding {
            (turn * GLIDE_ROLL_PER_TURN).clamp(-GLIDE_MAX_ROLL, GLIDE_MAX_ROLL)
        } else {
            0.0
        };
        *roll += (lean - *roll) * (1.0 - (-seconds * GLIDE_ROLL_EASING).exp());
        if roll.abs() < 1e-4 {
            *roll = 0.0;
        }
        controller.angle_x -= delta.x * sensitivity;
        controller.angle_y =
            (controller.angle_y + delta.y * sensitivity).clamp(-max_pitch, max_pitch);

        match *view_mode {
            ViewMode::FirstPerson => {
                controller.distance = 0.0;
                camera_transform.translation = player_position + eyes;
                // Horizontal rotation first, then the vertical one, inverted so that moving
                // the mouse up looks up
                let look = Look {
                    yaw: controller.angle_x,
                    pitch: controller.angle_y,
                };
                camera_transform.rotation =
                    view_rotation(frame, look) * Quat::from_rotation_z(*roll);
            }
            ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => {
                // At the helm of a vehicle, far enough to see it whole
                controller.distance = crate::vehicles::chase_distance(player, &world_map.blocks)
                    .unwrap_or(THIRD_PERSON_DISTANCE);
                // From the player toward the camera behind it, which looks the way the player
                // does; the camera in front of the player is on the other side, looking back
                let behind = frame.to_world(Vec3::new(
                    controller.angle_y.cos() * controller.angle_x.sin(),
                    controller.angle_y.sin(),
                    controller.angle_y.cos() * controller.angle_x.cos(),
                ));
                let direction = if *view_mode == ViewMode::ThirdPersonFront {
                    -behind
                } else {
                    behind
                };
                let distance = unobstructed_distance(
                    &world_map.blocks,
                    player_position,
                    direction,
                    controller.distance,
                );
                // `looking_at` needs the camera away from the player to give a rotation
                let distance = distance.max(CAMERA_CLEARANCE);
                *camera_transform =
                    Transform::from_translation(player_position + direction * distance)
                        .looking_at(player_position, frame.up());
            }
        }
    }
}

/// The camera as the simulation knows it, at the eyes of the player, while it is drawn from
/// the other side of a portal (`draw_the_eye_through_portals`): given back at the start of the
/// next frame (`give_the_eye_back`), so that the inputs, the aim and the shots read it.
#[derive(Resource, Default)]
pub struct EyeThroughPortal(Option<Transform>);

impl EyeThroughPortal {
    /// Whether the camera is drawn this frame from the other side of a portal.
    pub fn is_through(&self) -> bool {
        self.0.is_some()
    }
}

/// Draws the player's camera from where its eye is seen when it went through a portal ahead of
/// the centre of the player (`Portals::eye_through`): rising into a ceiling portal or falling
/// out of a ceiling twin, the eye, 0.8 above the centre, is in the portal's wall, and is drawn
/// from in front of the twin, looking through it, as a frame before. The simulation, which
/// crosses with the centre, is not changed.
pub fn draw_the_eye_through_portals(
    mut eye: ResMut<EyeThroughPortal>,
    world_map: Res<ClientWorldMap>,
    player: Query<&Transform, (With<CurrentPlayerMarker>, Without<CameraController>)>,
    mut camera: Query<&mut Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
) {
    let (Ok(player), Ok(mut camera)) = (player.single(), camera.single_mut()) else {
        return;
    };
    let Some(through) = world_map
        .blocks
        .portals()
        .eye_through(player.translation, camera.translation)
    else {
        return;
    };
    eye.0 = Some(*camera);
    camera.translation = through.transform_point3(camera.translation);
    camera.rotation = Quat::from_mat3a(&through.matrix3) * camera.rotation;
}

/// Puts the camera back where the simulation knows it, if it was drawn through a portal the
/// frame before (`draw_the_eye_through_portals`).
pub fn give_the_eye_back(
    mut eye: ResMut<EyeThroughPortal>,
    mut camera: Query<&mut Transform, With<CameraController>>,
) {
    if let (Some(known), Ok(mut camera)) = (eye.0.take(), camera.single_mut()) {
        *camera = known;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::BlockId;

    const PLAYER: Vec3 = Vec3::new(0.5, 70.5, 0.5);

    fn world() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-32, 32, -32), IVec3::new(32, 95, 32))
    }

    #[test]
    fn the_camera_keeps_its_full_distance_in_the_open() {
        assert_eq!(
            unobstructed_distance(&world(), PLAYER, Vec3::NEG_Y, THIRD_PERSON_DISTANCE),
            THIRD_PERSON_DISTANCE
        );
    }

    #[test]
    fn the_camera_stays_above_the_ground_below_the_player() {
        let mut blocks = world();
        // Ground whose top is 3.5 blocks under the player's centre
        blocks.fill_box(IVec3::new(-5, 60, -5), IVec3::new(5, 66, 5), BlockId::Stone);
        let distance = unobstructed_distance(&blocks, PLAYER, Vec3::NEG_Y, THIRD_PERSON_DISTANCE);
        assert!(
            (distance - (3.5 - CAMERA_CLEARANCE)).abs() < 1e-4,
            "{distance}"
        );
    }

    #[test]
    fn the_camera_keeps_its_distance_from_the_ground_it_grazes() {
        let mut blocks = world();
        // Ground whose top is 3.5 blocks under the player's centre
        blocks.fill_box(
            IVec3::new(-20, 60, -20),
            IVec3::new(20, 66, 20),
            BlockId::Stone,
        );
        // Low enough for the camera to end up 0.05 above the ground, missing it
        let direction = Vec3::new(0.0, -0.345, (1.0f32 - 0.345 * 0.345).sqrt());
        let distance = unobstructed_distance(&blocks, PLAYER, direction, THIRD_PERSON_DISTANCE);
        let camera = PLAYER + direction * distance;
        assert!(camera.y - 67.0 >= CAMERA_CLEARANCE - 1e-4, "{camera}");
    }

    #[test]
    fn the_camera_stops_in_front_of_a_wall_behind_the_player() {
        let mut blocks = world();
        blocks.fill_box(IVec3::new(-5, 60, 4), IVec3::new(5, 80, 4), BlockId::Stone);
        let direction = Vec3::new(0.0, 1.0, 1.0);
        let distance = unobstructed_distance(&blocks, PLAYER, direction, THIRD_PERSON_DISTANCE);
        let camera = PLAYER + direction.normalize() * distance;
        assert!(camera.z < 4.0, "{camera}");
    }
    /// Out of a ceiling portal, its eye still in the ceiling, the player's camera is drawn
    /// from above the floor portal it fell into, looking through it, and given back as it was
    /// the next frame, for the inputs.
    #[test]
    fn an_eye_left_in_a_ceiling_is_drawn_through_its_portal_and_given_back() {
        use shared::world::{FaceDirection, Portal, PortalColor};
        let mut blocks = world();
        blocks.fill_box(
            IVec3::new(16, 80, -6),
            IVec3::new(26, 80, 6),
            BlockId::Stone,
        );
        let floor = Portal {
            owner: 7,
            color: PortalColor::Blue,
            anchor: IVec3::new(0, 63, -1),
            face: FaceDirection::PlusY,
            up: FaceDirection::MinusZ,
        };
        let ceiling = Portal {
            owner: 7,
            color: PortalColor::Orange,
            anchor: IVec3::new(20, 80, 0),
            face: FaceDirection::MinusY,
            up: FaceDirection::PlusX,
        };
        blocks.portals_mut().insert(floor);
        blocks.portals_mut().insert(ceiling);
        let through = blocks.portals().through(&ceiling).unwrap();
        let mut app = App::new();
        app.insert_resource(ClientWorldMap {
            blocks,
            ..default()
        })
        .init_resource::<EyeThroughPortal>()
        .add_systems(First, give_the_eye_back)
        .add_systems(Update, draw_the_eye_through_portals);
        // Just out of the ceiling, the eye 0.7 into it
        let centre = Vec3::from(ceiling.frame().translation) - Vec3::Y * 0.1;
        let known = Transform::from_translation(centre + Vec3::Y * 0.8)
            .looking_to(Vec3::new(0.3, -0.5, 0.2), Vec3::Y);
        app.world_mut()
            .spawn((CurrentPlayerMarker {}, Transform::from_translation(centre)));
        let camera = app
            .world_mut()
            .spawn((known, CameraController::default()))
            .id();
        app.update();
        let drawn = *app.world().get::<Transform>(camera).unwrap();
        let wanted = through.transform_point3(known.translation);
        assert!(drawn.translation.distance(wanted) < 1e-4, "{drawn:?}");
        assert!(floor.signed_distance(drawn.translation) > 0.6, "{drawn:?}");
        let forward = Quat::from_mat3a(&through.matrix3) * known.forward().as_vec3();
        assert!(drawn.forward().dot(forward) > 0.9999, "{drawn:?}");
        // The next frame starts with the camera as the simulation knows it
        app.world_mut().run_schedule(First);
        assert_eq!(*app.world().get::<Transform>(camera).unwrap(), known);
        // Out of the ceiling, the eye is drawn where it is
        let lower = centre - Vec3::Y;
        app.world_mut()
            .query_filtered::<&mut Transform, With<CurrentPlayerMarker>>()
            .single_mut(app.world_mut())
            .unwrap()
            .translation = lower;
        let out = known.with_translation(lower + Vec3::Y * 0.8);
        *app.world_mut().get_mut::<Transform>(camera).unwrap() = out;
        app.update();
        assert_eq!(*app.world().get::<Transform>(camera).unwrap(), out);
    }
}
