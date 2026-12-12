//! What the player sees of a replay: the camera behind the player it follows or through its
//! eyes, and its own body hidden, its double playing in its place.
//!
//! The camera is moved after the simulation placed it and given back at the start of the next
//! frame (`camera::staging::StagedEye`), as the shots of the camera are.

use bevy::prelude::*;
use shared::players::constants::EYE_HEIGHT;
use shared::players::Player;

use super::{Eyes, Replays};
use crate::camera::staging::StagedEye;
use crate::camera::{unobstructed_distance, CameraController, CAMERA_CLEARANCE};
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState};
use crate::world::ClientWorldMap;

/// How far behind the player it follows the camera is, at most, and how high above its centre.
const BEHIND: f32 = 4.5;
const ABOVE: f32 = 1.4;

pub fn view_plugin(app: &mut App) {
    app.add_systems(
        Update,
        (hide_the_local_player, aim_the_camera)
            .chain()
            .in_set(GameSet::Camera)
            .after(crate::camera::shot::play_the_shot)
            .run_if(in_state(GameState::Game)),
    )
    .add_systems(
        PostUpdate,
        hide_the_plate_of_the_eyes
            .after(crate::player::labels::player_labels_system)
            .before(bevy::ui::UiSystems::Prepare)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate)
            .run_if(in_state(GameState::Game)),
    );
}

/// Through the eyes of a player, its own plate is not over its head but at the camera: hidden.
fn hide_the_plate_of_the_eyes(
    replays: Res<Replays>,
    players: Query<(Entity, &Player), Without<CameraController>>,
    mut plates: Query<(&crate::player::labels::PlayerLabel, &mut Visibility)>,
) {
    let Some(playing) = replays.playing.as_ref().filter(|p| p.eyes == Eyes::Own) else {
        return;
    };
    let shown: Vec<u64> = players.iter().map(|(_, player)| player.id).collect();
    let followed = playing.followed(&shown);
    let Some(&id) = followed.get(playing.follow % followed.len().max(1)) else {
        return;
    };
    let Some((body, _)) = players.iter().find(|(_, player)| player.id == id) else {
        return;
    };
    for (plate, mut visibility) in &mut plates {
        if plate.entity == body {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Whether a replay plays, or the server sent one that starts at the next frame: the results of
/// a round, which come with it, wait for it rather than open under it for a frame.
pub fn replay_holds_the_results(
    replays: Option<Res<Replays>>,
    sent: Option<Res<super::ReplaySent>>,
) -> bool {
    replays.is_some_and(|replays| replays.plays()) || sent.is_some_and(|sent| sent.0.is_some())
}

/// Hides the local player while a replay plays: its double plays in its place.
fn hide_the_local_player(
    replays: Res<Replays>,
    mut hidden: Local<bool>,
    mut own: Query<&mut Visibility, With<CurrentPlayerMarker>>,
) {
    let plays = replays.plays();
    if plays == *hidden {
        return;
    }
    *hidden = plays;
    for mut visibility in &mut own {
        *visibility = if plays {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
}

/// The ids of the players drawn, those of the replay.
fn shown(players: &Query<(&Player, &Transform), Without<CameraController>>) -> Vec<u64> {
    players.iter().map(|(player, _)| player.id).collect()
}

/// Puts the camera behind the player the replay follows, or at its eyes.
fn aim_the_camera(
    mut replays: ResMut<Replays>,
    mut eye: ResMut<StagedEye>,
    world_map: Res<ClientWorldMap>,
    players: Query<(&Player, &Transform), Without<CameraController>>,
    mut camera: Query<&mut Transform, With<CameraController>>,
) {
    let Some(playing) = replays.playing.as_mut() else {
        return;
    };
    let Ok(mut transform) = camera.single_mut() else {
        return;
    };
    let followed = playing.followed(&shown(&players));
    let Some(&id) = followed.get(playing.follow % followed.len().max(1)) else {
        return;
    };
    let Some((player, body)) = players.iter().find(|(player, _)| player.id == id) else {
        return;
    };
    let look = player.camera_transform.rotation;
    let pose = match playing.eyes {
        Eyes::Own => {
            Transform::from_translation(body.translation + Vec3::Y * EYE_HEIGHT).with_rotation(look)
        }
        Eyes::Behind => {
            let aim = body.translation + Vec3::Y * 0.6;
            let forward = (look * Vec3::NEG_Z).with_y(0.0).normalize_or(Vec3::NEG_Z);
            let way = (-forward * BEHIND + Vec3::Y * ABOVE).normalize();
            let reach = (BEHIND * BEHIND + ABOVE * ABOVE).sqrt();
            let distance =
                unobstructed_distance(&world_map.blocks, aim, way, reach).max(CAMERA_CLEARANCE);
            Transform::from_translation(aim + way * distance).looking_at(aim, Vec3::Y)
        }
    };
    if eye.0.is_none() {
        eye.0 = Some(*transform);
    }
    *transform = pose;
}
