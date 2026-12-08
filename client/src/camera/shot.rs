//! The shots of the camera a mod plays (`ServerToClientMessage::CameraShot`): while the intro
//! card of a round shows, half a turn about its arena or a flight along its way; at its end, a
//! turn about the winners before the results. The camera leaves the player's eyes for the
//! shot's, the screen in bands like a film (`ui::hud::shot`), and glides back once it ended.
//! The jump key skips it; the results of the round wait until it ended (`shot_plays`). The body
//! stays where it is and still answers the keys; during a replay, of ghosts, the bodies of the
//! players are hidden.
//!
//! The camera is moved and given back as the one of a player who watches is
//! (`camera::staging`).

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::prelude::*;
use shared::messages::{CameraShotView, CameraSubjectView, PlayerId};
use shared::players::Player;

use crate::camera::staging::StagedEye;
use crate::camera::{unobstructed_distance, CameraController, CAMERA_CLEARANCE};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::player::ghost::Ghost;
use crate::player::PlayerBody;
use crate::state::KeyMap;
use crate::ui::hud::UIMode;
use crate::world::ClientWorldMap;

/// How long the camera takes to glide back to the player's eyes once a shot ended.
pub const RELEASE_SECONDS: f32 = 0.35;
/// How long a shot of players or ghosts waits for one of them to be seen, the ghosts of a
/// replay coming a tick after it, before it is over.
const SEEN_GRACE: f32 = 0.5;
/// How far from the players it turns about the camera is, past their spread, how high over
/// their centre it is, and how high over it it looks.
const PLAYERS_DISTANCE: f32 = 3.5;
const PLAYERS_HEIGHT: f32 = 1.0;
const PLAYERS_AIM: f32 = 0.3;

/// The shot the server sent last; `None` once it ended one.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct ShotSent(pub Option<CameraShotView>);

/// The shot that plays: what it shows, the seconds it played, and whether it is over before
/// its time, skipped or with nothing left to show.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct Shot {
    pub view: Option<CameraShotView>,
    pub elapsed: f32,
    pub over: bool,
}

impl Shot {
    /// Whether a shot plays now.
    pub fn plays(&self) -> bool {
        self.view
            .as_ref()
            .is_some_and(|view| !self.over && self.elapsed < view.seconds)
    }
}

/// Whether a shot plays: the results of a round wait meanwhile.
pub fn shot_plays(shot: Res<Shot>) -> bool {
    shot.plays()
}

/// Forgets the shot of an earlier session.
pub fn forget_the_shot(mut sent: ResMut<ShotSent>, mut shot: ResMut<Shot>) {
    sent.0 = None;
    *shot = Shot::default();
}

/// Takes the shot the server sent: a new one plays from its start. A skipped shot stays skipped
/// until the server ends it, so that a skip passes over the shots that follow it at once.
pub fn take_the_shot(sent: Res<ShotSent>, mut shot: ResMut<Shot>) {
    if !sent.is_changed() || sent.0 == shot.view {
        return;
    }
    *shot = Shot {
        view: sent.0.clone(),
        elapsed: 0.0,
        over: shot.over && sent.0.is_some(),
    };
}

/// The time of the shot runs; the jump key skips it.
pub fn run_the_shot(
    mut shot: ResMut<Shot>,
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    time: Res<Time>,
) {
    if !shot.plays() {
        return;
    }
    shot.elapsed += time.delta_secs();
    if *ui_mode == UIMode::Closed && is_action_just_pressed(GameAction::Jump, &keys, &key_map) {
        shot.over = true;
    }
}

/// `t` (0 to 1) eased in and out.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The point at `t` (0 to 1) between `b` and `c` of a Catmull-Rom spline through `a`, `b`, `c`
/// and `d`.
fn catmull_rom(a: Vec3, b: Vec3, c: Vec3, d: Vec3, t: f32) -> Vec3 {
    let (t2, t3) = (t * t, t * t * t);
    0.5 * ((2.0 * b)
        + (c - a) * t
        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
        + (3.0 * b - a - 3.0 * c + d) * t3)
}

/// The centre of the body of a player, or of a ghost, and the way it faces, as this client
/// sees it.
pub type Seen = Option<(Vec3, Vec3)>;

/// Where the camera of `view` is `elapsed` seconds into it, and what it looks at. `player`
/// and `ghost` give a player and the ghost of a playback, when this client sees them; the
/// camera that turns about them stays out of the walls of `blocks`. None when the shot shows
/// players or ghosts and none of them is seen.
pub fn shot_pose(
    view: &CameraShotView,
    elapsed: f32,
    blocks: &shared::world::ChunkMap,
    player: impl Fn(PlayerId) -> Seen,
    ghost: impl Fn(u64) -> Seen,
) -> Option<Transform> {
    let u = ease(elapsed / view.seconds.max(f32::EPSILON));
    let (at, look_at) = match &view.subject {
        CameraSubjectView::Orbit {
            centre,
            radius,
            height,
        } => {
            let angle = PI * u;
            let way = Vec3::new(angle.sin(), 0.0, angle.cos());
            (*centre + way * *radius + Vec3::Y * *height, *centre)
        }
        CameraSubjectView::Path(keys) => match keys.len() {
            0 => return None,
            1 => keys[0],
            count => {
                let along = u * (count - 1) as f32;
                let index = (along.floor() as usize).min(count - 2);
                let t = along - index as f32;
                let key = |i: isize| keys[i.clamp(0, count as isize - 1) as usize];
                let i = index as isize;
                let [a, b, c, d] = [key(i - 1), key(i), key(i + 1), key(i + 2)];
                (
                    catmull_rom(a.0, b.0, c.0, d.0, t),
                    catmull_rom(a.1, b.1, c.1, d.1, t),
                )
            }
        },
        CameraSubjectView::Players(ids) => about(
            &ids.iter().filter_map(|&id| player(id)).collect::<Vec<_>>(),
            u,
            blocks,
        )?,
        CameraSubjectView::Ghosts(ids) => about(
            &ids.iter().filter_map(|&id| ghost(id)).collect::<Vec<_>>(),
            u,
            blocks,
        )?,
    };
    let up = if (look_at - at).normalize_or_zero().y.abs() > 0.999 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    Some(Transform::from_translation(at).looking_at(look_at, up))
}

/// Where the camera that turns about `seen` is at `u` (0 to 1, eased) of the shot, and what it
/// looks at: from in front of the first, a quarter of a turn about them all, out of the walls
/// of `blocks`. None when none is seen.
fn about(seen: &[(Vec3, Vec3)], u: f32, blocks: &shared::world::ChunkMap) -> Option<(Vec3, Vec3)> {
    let (_, facing) = *seen.first()?;
    let centre = seen.iter().map(|(at, _)| *at).sum::<Vec3>() / seen.len() as f32;
    let spread = seen
        .iter()
        .map(|(at, _)| at.distance(centre))
        .fold(0.0, f32::max);
    let front = Vec3::new(facing.x, 0.0, facing.z)
        .try_normalize()
        .unwrap_or(Vec3::Z);
    let angle = front.x.atan2(front.z) + FRAC_PI_2 * u;
    let aim = centre + Vec3::Y * PLAYERS_AIM;
    let way = (Vec3::new(angle.sin(), 0.0, angle.cos()) * (PLAYERS_DISTANCE + spread)
        + Vec3::Y * PLAYERS_HEIGHT)
        .normalize();
    let reach = (PLAYERS_DISTANCE + spread).hypot(PLAYERS_HEIGHT);
    let distance = unobstructed_distance(blocks, aim, way, reach).max(CAMERA_CLEARANCE);
    Some((aim + way * distance, aim))
}

/// Draws the camera from the shot that plays, then glides it back to the player's eyes once
/// it ended. A shot of players or ghosts none of whom this client sees is over, past
/// `SEEN_GRACE`.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn play_the_shot(
    mut shot: ResMut<Shot>,
    mut eye: ResMut<StagedEye>,
    mut release: Local<Option<(Transform, f32)>>,
    time: Res<Time>,
    world_map: Res<ClientWorldMap>,
    players: Query<(&Player, &Transform), Without<CameraController>>,
    ghosts: Query<&Ghost>,
    mut camera: Query<&mut Transform, With<CameraController>>,
) {
    let Ok(mut transform) = camera.single_mut() else {
        return;
    };
    let pose = match &shot.view {
        Some(view) if shot.plays() => shot_pose(
            view,
            shot.elapsed,
            &world_map.blocks,
            |id| {
                players
                    .iter()
                    .find(|(player, _)| player.id == id)
                    .map(|(player, at)| (at.translation, player.camera_transform.forward().into()))
            },
            |id| {
                let ghost = ghosts.iter().find(|ghost| ghost.id == id && ghost.seen())?;
                let frame = ghost.shown();
                Some((
                    frame.position,
                    Vec3::new(-frame.yaw.sin(), 0.0, -frame.yaw.cos()),
                ))
            },
        ),
        _ => None,
    };
    if pose.is_none() && shot.plays() && shot.elapsed > SEEN_GRACE {
        shot.over = true;
    }
    let shown = match pose {
        Some(pose) => {
            *release = Some((pose, 0.0));
            pose
        }
        None => {
            let Some((last, since)) = release.as_mut() else {
                return;
            };
            *since += time.delta_secs();
            if *since >= RELEASE_SECONDS {
                *release = None;
                return;
            }
            let k = ease(*since / RELEASE_SECONDS);
            Transform {
                translation: last.translation.lerp(transform.translation, k),
                rotation: last.rotation.slerp(transform.rotation, k),
                ..*transform
            }
        }
    };
    if eye.0.is_none() {
        eye.0 = Some(*transform);
    }
    *transform = shown;
}

/// While a shot of ghosts plays, or a killcam (`player::killcam`), the players' bodies are
/// hidden: the replay shows where they were, not where they stand now.
pub fn hide_the_players_in_a_replay(
    shot: Res<Shot>,
    mut hidden: Local<bool>,
    mut bodies: Query<&mut Visibility, With<PlayerBody>>,
) {
    let replay = shot.plays()
        && (matches!(
            shot.view.as_ref().map(|view| &view.subject),
            Some(CameraSubjectView::Ghosts(_))
        ) || crate::player::killcam::is_killcam(&shot));
    // each frame while it plays, for a player who comes meanwhile
    if !replay && !*hidden {
        return;
    }
    *hidden = replay;
    for mut visibility in &mut bodies {
        visibility.set_if_neq(if replay {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::messages::LangText;
    use shared::world::{BlockId, ChunkMap};

    fn shot(subject: CameraSubjectView, seconds: f32) -> CameraShotView {
        CameraShotView {
            subject,
            seconds,
            caption: LangText {
                key: String::new(),
                args: Vec::new(),
            },
        }
    }

    fn open() -> ChunkMap {
        ChunkMap::with_loaded_region(IVec3::new(-32, 32, -32), IVec3::new(32, 95, 32))
    }

    #[test]
    fn an_orbit_turns_half_about_its_centre_looking_at_it() {
        let centre = Vec3::new(0.5, 65.0, 0.5);
        let view = shot(
            CameraSubjectView::Orbit {
                centre,
                radius: 10.0,
                height: 5.0,
            },
            4.0,
        );
        let pose = |at| shot_pose(&view, at, &open(), |_| None, |_| None).unwrap();
        let start = pose(0.0);
        assert!(
            start
                .translation
                .distance(centre + Vec3::new(0.0, 5.0, 10.0))
                < 1e-3
        );
        let end = pose(4.0);
        assert!(
            end.translation
                .distance(centre + Vec3::new(0.0, 5.0, -10.0))
                < 1e-3
        );
        // halfway, at the side, still looking at the centre
        let middle = pose(2.0);
        assert!(
            middle
                .translation
                .distance(centre + Vec3::new(10.0, 5.0, 0.0))
                < 1e-3
        );
        let towards = (centre - middle.translation).normalize();
        assert!(middle.forward().dot(towards) > 0.999);
    }

    #[test]
    fn a_path_goes_through_its_keys_and_one_key_holds_the_camera() {
        let keys = vec![
            (Vec3::new(0.0, 70.0, 0.0), Vec3::new(10.0, 64.0, 0.0)),
            (Vec3::new(20.0, 70.0, 0.0), Vec3::new(30.0, 64.0, 0.0)),
            (Vec3::new(40.0, 75.0, 0.0), Vec3::new(50.0, 64.0, 0.0)),
        ];
        let view = shot(CameraSubjectView::Path(keys.clone()), 2.0);
        let pose = |at| {
            shot_pose(&view, at, &open(), |_| None, |_| None)
                .unwrap()
                .translation
        };
        assert!(pose(0.0).distance(keys[0].0) < 1e-3);
        assert!(pose(1.0).distance(keys[1].0) < 1e-3);
        assert!(pose(2.0).distance(keys[2].0) < 1e-3);
        // on its way, between the keys
        let between = pose(0.5);
        assert!(between.x > 0.0 && between.x < 20.0, "{between}");
        let still = shot(CameraSubjectView::Path(keys[..1].to_vec()), 2.0);
        let held = shot_pose(&still, 1.3, &open(), |_| None, |_| None).unwrap();
        assert_eq!(held.translation, keys[0].0);
        let none = shot(CameraSubjectView::Path(Vec::new()), 2.0);
        assert_eq!(shot_pose(&none, 1.0, &open(), |_| None, |_| None), None);
    }

    #[test]
    fn the_camera_turns_about_the_winner_from_in_front_of_it_out_of_the_walls() {
        let winner = Vec3::new(0.5, 65.9, 0.5);
        // it faces +x: the camera starts on that side, looking back at it
        let seen = |id| (id == 7).then_some((winner, Vec3::X));
        let view = shot(CameraSubjectView::Players(vec![9, 7]), 3.0);
        let start = shot_pose(&view, 0.0, &open(), seen, |_| None).unwrap();
        assert!(start.translation.x > winner.x + 3.0, "{start:?}");
        assert!((start.translation.z - winner.z).abs() < 1e-3);
        let aim = winner + Vec3::Y * PLAYERS_AIM;
        assert!(start.forward().dot((aim - start.translation).normalize()) > 0.999);
        // a quarter of a turn on
        let end = shot_pose(&view, 3.0, &open(), seen, |_| None).unwrap();
        assert!(end.translation.z < winner.z - 3.0, "{end:?}");
        // a wall in front of it: the camera stays on this side
        let mut walled = open();
        walled.fill_box(IVec3::new(2, 60, -5), IVec3::new(2, 80, 5), BlockId::Stone);
        let near = shot_pose(&view, 0.0, &walled, seen, |_| None).unwrap();
        assert!(near.translation.x < 2.0, "{near:?}");
        // nobody seen: nothing to show
        assert_eq!(shot_pose(&view, 0.0, &open(), |_| None, |_| None), None);
        // the ghosts of playbacks likewise
        let ghosts = shot(CameraSubjectView::Ghosts(vec![3]), 3.0);
        let replay = shot_pose(&ghosts, 0.0, &open(), |_| None, |id| seen(id + 4)).unwrap();
        assert_eq!(replay, start);
    }

    #[test]
    fn a_skip_holds_until_the_server_ends_the_shots() {
        let mut app = App::new();
        app.init_resource::<ShotSent>()
            .init_resource::<Shot>()
            .add_systems(Update, take_the_shot);
        let orbit = |radius| {
            shot(
                CameraSubjectView::Orbit {
                    centre: Vec3::ZERO,
                    radius,
                    height: 1.0,
                },
                3.0,
            )
        };
        app.insert_resource(ShotSent(Some(orbit(5.0))));
        app.update();
        assert!(app.world().resource::<Shot>().plays());
        app.world_mut().resource_mut::<Shot>().over = true;
        // the next shot at once is skipped too
        app.insert_resource(ShotSent(Some(orbit(6.0))));
        app.update();
        assert!(!app.world().resource::<Shot>().plays());
        // ended by the server, the next one plays
        app.insert_resource(ShotSent(None));
        app.update();
        app.insert_resource(ShotSent(Some(orbit(7.0))));
        app.update();
        let shot = app.world().resource::<Shot>();
        assert!(shot.plays());
        assert_eq!(shot.elapsed, 0.0);
    }
}
