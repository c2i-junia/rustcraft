//! The camera of a round of a mini-game away from the player's own eyes. A player out of the round
//! (`ServerToClientMessage::Spectating`) follows one of those still in play, its camera turning
//! about it with the mouse, or flies free, or looks through its own eyes again: left click goes
//! to the next, right click to the one before, and a line at the bottom of the screen says which
//! (`ui::hud::spectator`).
//!
//! The camera is moved after the simulation placed it (`stage_the_camera`), and given back at the
//! start of the next frame (`give_the_staged_eye_back`), as the view through a portal is: the
//! inputs, the aim and the look sent to the server read the player's own eyes. While the camera
//! is away, the player's body stands still: its keys and its clicks drive the camera.

use bevy::input::mouse::MouseButton;
use bevy::prelude::*;
use shared::messages::{PlayerId, WatchedPlayerView};
use shared::players::Player;

use crate::camera::{unobstructed_distance, CameraController, CAMERA_CLEARANCE};
use crate::input::data::GameAction;
use crate::input::keyboard::{is_action_just_pressed, is_action_pressed};
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::hud::UIMode;
use crate::world::ClientWorldMap;

/// How far from the player it follows the camera is, at most.
pub const FOLLOW_DISTANCE: f32 = 6.0;
/// How high over the centre of the followed player the camera looks.
const FOLLOW_AIM: f32 = 0.6;
/// The speed of the free camera, in blocks per second, and with the sprint key.
pub const FREE_SPEED: f32 = 12.0;
const FREE_SPRINT_SPEED: f32 = 30.0;
/// How fast the camera glides to where it goes, as an exponential rate: it eases from one player
/// to the next, and from the player's eyes, instead of jumping.
const GLIDE_RATE: f32 = 8.0;

/// The players the player of this client may follow while it watches the round, as the server
/// last said; `None` while it plays.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct Spectating(pub Option<Vec<WatchedPlayerView>>);

/// Forgets what a server said of an earlier session.
pub fn forget_spectating(mut spectating: ResMut<Spectating>, mut camera: ResMut<SpectatorCamera>) {
    spectating.0 = None;
    *camera = SpectatorCamera::default();
}

/// What the camera of a player who watches shows.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum WatchMode {
    /// The player's own eyes.
    #[default]
    Own,
    /// It follows this player, turning about it with the mouse.
    Follow(PlayerId),
    /// It flies free, from here.
    Free(Vec3),
}

/// The camera of a player who watches the round.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct SpectatorCamera {
    pub mode: WatchMode,
}

impl SpectatorCamera {
    /// The next view of the cycle, from the player's own eyes, through each player in play, to
    /// the free camera, and back (`forward`), or the one before; the free camera starts at `at`.
    pub fn cycle(&self, players: &[WatchedPlayerView], forward: bool, at: Vec3) -> WatchMode {
        let mut views: Vec<WatchMode> = vec![WatchMode::Own];
        views.extend(players.iter().map(|watched| WatchMode::Follow(watched.id)));
        views.push(WatchMode::Free(at));
        let index = views
            .iter()
            .position(|view| match (view, self.mode) {
                (WatchMode::Free(_), WatchMode::Free(_)) => true,
                (view, mode) => *view == mode,
            })
            .unwrap_or(0);
        let next = if forward {
            (index + 1) % views.len()
        } else {
            (index + views.len() - 1) % views.len()
        };
        views[next]
    }
}

/// Whether the camera is away from the player's eyes (`CameraAway`): its clicks do not reach
/// the world meanwhile.
pub fn camera_is_away(away: Res<CameraAway>) -> bool {
    away.0
}

/// Whether the camera is drawn from elsewhere than the player's eyes this frame, as the inputs
/// left it (`watch_where_the_camera_is`): the hand is hidden, and the player's own body drawn.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub struct CameraAway(pub bool);

/// Says whether the camera is away from the player's eyes this frame: it watches from elsewhere,
/// or a shot plays (`camera::shot`).
pub fn watch_where_the_camera_is(
    camera: Res<SpectatorCamera>,
    shot: Res<crate::camera::shot::Shot>,
    mut away: ResMut<CameraAway>,
) {
    away.set_if_neq(CameraAway(camera.mode != WatchMode::Own || shot.plays()));
}

/// The camera as the simulation knows it, at the eyes of the player, while it is drawn from
/// elsewhere this frame (`stage_the_camera`): given back at the start of the next frame.
#[derive(Resource, Default)]
pub struct StagedEye(pub(crate) Option<Transform>);

/// Puts the camera back at the eyes of the player, if it was drawn from elsewhere the frame
/// before. It runs before the camera drawn through a portal is given back, which was taken after.
pub fn give_the_staged_eye_back(
    mut eye: ResMut<StagedEye>,
    mut camera: Query<&mut Transform, With<CameraController>>,
) {
    if let (Some(known), Ok(mut camera)) = (eye.0.take(), camera.single_mut()) {
        *camera = known;
    }
}

/// Whether the player of this client watches a round.
pub fn watching(spectating: Res<Spectating>) -> bool {
    spectating.0.is_some()
}

/// Follows what the server says: once the player watches, its camera follows the first player
/// in play; when the one it follows is no longer in play, the next; once it plays again, its
/// own eyes.
pub fn follow_the_players_in_play(
    spectating: Res<Spectating>,
    mut camera: ResMut<SpectatorCamera>,
    mut watched: Local<bool>,
) {
    if !spectating.is_changed() {
        return;
    }
    let Some(players) = &spectating.0 else {
        *watched = false;
        camera.mode = WatchMode::Own;
        return;
    };
    let first = players.first().map(|watched| WatchMode::Follow(watched.id));
    if !std::mem::replace(&mut *watched, true) {
        camera.mode = first.unwrap_or(WatchMode::Own);
        return;
    }
    if let WatchMode::Follow(id) = camera.mode {
        if !players.iter().any(|watched| watched.id == id) {
            camera.mode = first.unwrap_or(WatchMode::Own);
        }
    }
}

/// The clicks and keys of a player who watches go through the views (left click or the key of
/// `GameAction::SpectateNext` to the next, right click or that of `SpectatePrevious`
/// to the one before); the movement keys fly the free camera.
#[allow(clippy::too_many_arguments)]
pub fn drive_the_spectator_camera(
    spectating: Res<Spectating>,
    mut camera: ResMut<SpectatorCamera>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    time: Res<Time>,
    eyes: Query<(&Transform, &CameraController)>,
) {
    let Some(players) = &spectating.0 else {
        return;
    };
    let Ok((eye, controller)) = eyes.single() else {
        return;
    };
    if *ui_mode != UIMode::Closed {
        return;
    }
    for (button, action, forward) in [
        (MouseButton::Left, GameAction::SpectateNext, true),
        (MouseButton::Right, GameAction::SpectatePrevious, false),
    ] {
        if mouse.just_pressed(button) || is_action_just_pressed(action, &keys, &key_map) {
            camera.mode = camera.cycle(players, forward, eye.translation);
        }
    }
    if let WatchMode::Free(at) = &mut camera.mode {
        let pressed = |action| is_action_pressed(action, &keys, &key_map);
        let look = free_look(controller);
        let flat = Vec3::new(look.forward().x, 0.0, look.forward().z).normalize_or_zero();
        let right = Vec3::new(-flat.z, 0.0, flat.x);
        let mut way = Vec3::ZERO;
        for (action, step) in [
            (GameAction::MoveForward, look.forward().as_vec3()),
            (GameAction::MoveBackward, -look.forward().as_vec3()),
            (GameAction::MoveRight, right),
            (GameAction::MoveLeft, -right),
            (GameAction::Jump, Vec3::Y),
            (GameAction::FlyDown, Vec3::NEG_Y),
        ] {
            if pressed(action) {
                way += step;
            }
        }
        let speed = if pressed(GameAction::Sprint) {
            FREE_SPRINT_SPEED
        } else {
            FREE_SPEED
        };
        *at += way.normalize_or_zero() * speed * time.delta_secs();
    }
}

/// The rotation of a camera that looks as the mouse turned the controller, as the first-person
/// camera does.
fn free_look(controller: &CameraController) -> Transform {
    Transform::from_rotation(
        Quat::from_rotation_y(controller.angle_x) * Quat::from_rotation_x(-controller.angle_y),
    )
}

/// Where the camera that follows a player at `target` (the centre of its body) is: behind it as
/// the mouse turned the controller, as the third-person camera is, nearer when a block stands in
/// the way.
pub fn follow_pose(
    blocks: &shared::world::ChunkMap,
    target: Vec3,
    controller: &CameraController,
) -> Transform {
    let aim = target + Vec3::Y * FOLLOW_AIM;
    let behind = Vec3::new(
        controller.angle_y.cos() * controller.angle_x.sin(),
        controller.angle_y.sin(),
        controller.angle_y.cos() * controller.angle_x.cos(),
    );
    let distance =
        unobstructed_distance(blocks, aim, behind, FOLLOW_DISTANCE).max(CAMERA_CLEARANCE);
    Transform::from_translation(aim + behind * distance).looking_at(aim, Vec3::Y)
}

/// Draws the camera from where the player who watches chose: behind the player it follows, or
/// where the free camera is. It glides there from where it was drawn the frame before.
#[allow(clippy::type_complexity)]
pub fn stage_the_camera(
    camera_state: Res<SpectatorCamera>,
    mut eye: ResMut<StagedEye>,
    mut glide: Local<Option<Transform>>,
    time: Res<Time>,
    world_map: Res<ClientWorldMap>,
    players: Query<
        (&Player, &Transform),
        (Without<CurrentPlayerMarker>, Without<CameraController>),
    >,
    mut camera: Query<(&mut Transform, &CameraController)>,
) {
    let Ok((mut transform, controller)) = camera.single_mut() else {
        return;
    };
    let wanted = match camera_state.mode {
        WatchMode::Own => None,
        WatchMode::Follow(id) => players
            .iter()
            .find(|(player, _)| player.id == id)
            .map(|(_, at)| follow_pose(&world_map.blocks, at.translation, controller)),
        WatchMode::Free(at) => Some(free_look(controller).with_translation(at)),
    };
    let Some(wanted) = wanted else {
        *glide = None;
        return;
    };
    let from = glide.unwrap_or(*transform);
    let t = 1.0 - (-GLIDE_RATE * time.delta_secs()).exp();
    let shown = match camera_state.mode {
        // the free camera answers the keys and the mouse at once
        WatchMode::Free(_) if glide.is_some() => wanted,
        _ => Transform {
            translation: from.translation.lerp(wanted.translation, t),
            rotation: from.rotation.slerp(wanted.rotation, t),
            ..wanted
        },
    };
    *glide = Some(shown);
    eye.0 = Some(*transform);
    *transform = shown;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watched(id: PlayerId) -> WatchedPlayerView {
        WatchedPlayerView {
            id,
            name: format!("P{id}"),
            color: 0xFF6A1A,
        }
    }

    #[test]
    fn the_clicks_go_through_the_eyes_each_player_and_the_free_camera() {
        let players = [watched(2), watched(3)];
        let at = Vec3::new(1.0, 70.0, 2.0);
        let mut camera = SpectatorCamera::default();
        let mut seen = Vec::new();
        for _ in 0..4 {
            camera.mode = camera.cycle(&players, true, at);
            seen.push(camera.mode);
        }
        assert_eq!(
            seen,
            [
                WatchMode::Follow(2),
                WatchMode::Follow(3),
                WatchMode::Free(at),
                WatchMode::Own
            ]
        );
        // backward, from the eyes to the free camera, which keeps where it is once there
        camera.mode = camera.cycle(&players, false, at);
        assert_eq!(camera.mode, WatchMode::Free(at));
        camera.mode = WatchMode::Free(Vec3::ZERO);
        assert_eq!(camera.cycle(&players, false, at), WatchMode::Follow(3));
        // a player no longer in play is skipped: from it, the cycle starts again
        camera.mode = WatchMode::Follow(9);
        assert_eq!(camera.cycle(&players, true, at), WatchMode::Follow(2));
    }

    #[test]
    fn a_player_who_watches_follows_the_first_in_play_then_the_next_then_its_eyes() {
        let mut app = App::new();
        app.init_resource::<Spectating>()
            .init_resource::<SpectatorCamera>()
            .add_systems(Update, follow_the_players_in_play);
        let mode = |app: &App| app.world().resource::<SpectatorCamera>().mode;
        app.update();
        assert_eq!(mode(&app), WatchMode::Own);
        app.insert_resource(Spectating(Some(vec![watched(2), watched(3)])));
        app.update();
        assert_eq!(mode(&app), WatchMode::Follow(2));
        // its choice holds while the one it follows is in play
        app.world_mut().resource_mut::<SpectatorCamera>().mode = WatchMode::Follow(3);
        app.insert_resource(Spectating(Some(vec![watched(2), watched(3), watched(4)])));
        app.update();
        assert_eq!(mode(&app), WatchMode::Follow(3));
        app.insert_resource(Spectating(Some(vec![watched(2)])));
        app.update();
        assert_eq!(mode(&app), WatchMode::Follow(2));
        // nobody left to follow: its eyes, and the free camera holds
        app.insert_resource(Spectating(Some(vec![])));
        app.update();
        assert_eq!(mode(&app), WatchMode::Own);
        app.world_mut().resource_mut::<SpectatorCamera>().mode = WatchMode::Free(Vec3::ONE);
        app.insert_resource(Spectating(Some(vec![watched(5)])));
        app.update();
        assert_eq!(mode(&app), WatchMode::Free(Vec3::ONE));
        // it plays again
        app.insert_resource(Spectating(None));
        app.update();
        assert_eq!(mode(&app), WatchMode::Own);
    }

    #[test]
    fn the_camera_that_follows_stays_out_of_the_walls_behind_the_player() {
        use shared::world::{BlockId, ChunkMap};
        let mut blocks =
            ChunkMap::with_loaded_region(IVec3::new(-32, 32, -32), IVec3::new(32, 95, 32));
        let target = Vec3::new(0.5, 70.5, 0.5);
        let controller = CameraController {
            distance: 0.0,
            angle_x: 0.0,
            angle_y: 0.3,
            ..default()
        };
        let open = follow_pose(&blocks, target, &controller);
        let aim = target + Vec3::Y * FOLLOW_AIM;
        assert!((open.translation.distance(aim) - FOLLOW_DISTANCE).abs() < 1e-3);
        assert!(open.forward().dot((aim - open.translation).normalize()) > 0.999);
        // a wall three blocks behind it
        blocks.fill_box(IVec3::new(-5, 60, 3), IVec3::new(5, 80, 3), BlockId::Stone);
        let walled = follow_pose(&blocks, target, &controller);
        assert!(walled.translation.z < 3.0, "{walled:?}");
    }
}
