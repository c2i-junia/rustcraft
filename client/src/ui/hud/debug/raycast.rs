use bevy::prelude::*;
use shared::players::ViewMode;
use shared::world::{raycast, FaceDirectionExt};

use crate::camera::CameraController;
use crate::ui::theme;
use crate::world::ClientWorldMap;

use super::DebugOptions;
use crate::player::CurrentPlayerMarker;

pub fn raycast_debug_update_system(
    mut gizmos: Gizmos,
    world_map: Res<ClientWorldMap>,
    p_transform: Query<&Transform, With<CurrentPlayerMarker>>,
    camera_query: Query<&Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    view_mode: Res<ViewMode>,
    debug_options: Res<DebugOptions>,
) {
    if !debug_options.is_raycast_debug_mode_enabled {
        return;
    }

    let Ok(camera_transform) = camera_query.single() else {
        return;
    };
    let Ok(player_transform) = p_transform.single() else {
        return;
    };
    let player_translation = &player_transform.translation;

    let maybe_block = raycast::raycast(
        &world_map.blocks,
        &view_mode.look(camera_transform),
        player_translation,
        *view_mode,
    );

    if let Some(raycast_response) = maybe_block {
        let normal = raycast_response.face.to_ivec3().as_vec3();
        let start = raycast_response.position.as_vec3();
        let end = start + normal;

        gizmos.line(start, end, theme::danger());
    }
}
