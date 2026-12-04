//! A player eating (`Player::eat_ms`, `hunger::EAT_MS`): the food is brought to the mouth, where
//! it bobs at each bite, and each bite throws crumbs of it. The munching is heard in
//! `audio::cues`.

use std::collections::HashMap;
use std::f32::consts::PI;

use bevy::prelude::*;
use rand::Rng;
use shared::messages::PlayerId;
use shared::players::hunger::{bites, BITE_MS, FIRST_BITE_MS};
use shared::players::{Player, ViewMode};
use shared::world::ItemId;

use super::hand::{HandOffset, HeldItem, ViewModel, VIEW_MODEL_SCALE};
use super::CurrentPlayerMarker;
use crate::portal::particles::spawn_particle;
use crate::ui::hud::minimap::colors::mean_color;
use crate::world::MaterialResource;
use shared::players::constants::EYE_HEIGHT;

/// Seconds for the food to come up to the mouth.
const RAISE_MS: f32 = 150.0;

/// Where the hand goes `eat_ms` into eating: up to the middle of the view, below the eye, the
/// food turned towards the mouth, and bobbing down at each bite (every `BITE_MS`).
pub fn eating(eat_ms: u32) -> HandOffset {
    if eat_ms == 0 {
        return HandOffset::NONE;
    }
    let raised = (eat_ms as f32 / RAISE_MS).min(1.0);
    let raised = raised * raised * (3.0 - 2.0 * raised);
    let chewed = eat_ms.saturating_sub(FIRST_BITE_MS) as f32 / BITE_MS as f32;
    let bob = (chewed * PI).cos().abs() * 0.12 * raised;
    HandOffset {
        translation: Vec3::new(-0.8, 0.45 - bob, 0.6) * raised,
        rotation: Quat::from_rotation_y(0.7 * raised) * Quat::from_rotation_x(-0.25 * raised),
    }
}

/// Brings the food the local player eats to its mouth, after `hand::move_the_hand` placed the
/// view model: its move is added to the hand's.
pub fn bring_the_food_to_the_mouth(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    view_mode: Res<ViewMode>,
    mut roots: Query<&mut Transform, With<ViewModel>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    if player.eat_ms == 0 || !view_mode.is_first_person() {
        return;
    }
    let offset = eating(player.eat_ms);
    for mut transform in &mut roots {
        transform.translation += offset.translation * VIEW_MODEL_SCALE;
        transform.rotation *= offset.rotation;
    }
}

/// The crumbs of each food: its mesh, and a material of the mean colour of its picture.
#[derive(Resource, Default)]
pub struct Crumbs {
    mesh: Option<Handle<Mesh>>,
    materials: HashMap<ItemId, Handle<StandardMaterial>>,
}

/// The crumbs a bite throws.
const CRUMBS: usize = 5;
/// The colour of the crumbs of a food whose picture is not known.
const CRUMB: [u8; 3] = [150, 110, 70];

/// Throws crumbs from the mouth of every player at each of its bites, of the colour of what it
/// eats: in front of the local player's eye, and of the others' heads.
#[allow(clippy::type_complexity)]
pub fn throw_crumbs(
    mut commands: Commands,
    players: Query<(
        &Player,
        &Transform,
        Option<&HeldItem>,
        Has<CurrentPlayerMarker>,
    )>,
    camera: Query<&GlobalTransform, With<crate::camera::CameraController>>,
    view_mode: Res<ViewMode>,
    mut seen: Local<HashMap<PlayerId, u32>>,
    mut crumbs: ResMut<Crumbs>,
    (meshes, materials, images, textures): (
        Option<ResMut<Assets<Mesh>>>,
        Option<ResMut<Assets<StandardMaterial>>>,
        Option<Res<Assets<Image>>>,
        Option<Res<MaterialResource>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let mut rng = rand::thread_rng();
    seen.retain(|id, _| players.iter().any(|(player, ..)| player.id == *id));
    for (player, drawn, held, local) in &players {
        let now = bites(player.eat_ms);
        let before = seen.insert(player.id, now).unwrap_or(0);
        if now <= before {
            continue;
        }
        let food = if local {
            player.inventory.in_hand(player.hotbar_slot).map(|h| h.item)
        } else {
            held.and_then(|held| held.item())
        };
        let Some(food) = food else {
            continue;
        };
        // In front of the mouth, and the way the player looks
        let (mouth, forward) = match (local && view_mode.is_first_person(), camera.single()) {
            (true, Ok(eye)) => (
                eye.translation() + eye.forward() * 0.45 - eye.up() * 0.2,
                eye.forward().as_vec3(),
            ),
            _ => {
                let forward = player.camera_transform.forward().as_vec3();
                // Where the head is drawn, a little behind the server's for the others
                let head = drawn.translation + drawn.rotation * Vec3::Y * (EYE_HEIGHT - 0.15);
                (head + forward * 0.35, forward)
            }
        };
        let mesh = crumbs
            .mesh
            .get_or_insert_with(|| meshes.add(Cuboid::from_length(1.0)))
            .clone();
        let material = crumbs
            .materials
            .entry(food)
            .or_insert_with(|| {
                let color = crumb_color(food, textures.as_deref(), images.as_deref());
                materials.add(StandardMaterial {
                    base_color: Color::srgb_u8(color[0], color[1], color[2]),
                    perceptual_roughness: 1.0,
                    ..default()
                })
            })
            .clone();
        for _ in 0..CRUMBS {
            let spread = Vec3::new(
                rng.gen_range(-0.6..0.6),
                rng.gen_range(-0.2..0.5),
                rng.gen_range(-0.6..0.6),
            );
            commands.queue(spawn_particle(
                mesh.clone(),
                material.clone(),
                mouth + spread * 0.05,
                rng.gen_range(0.3..0.6),
                rng.gen_range(0.025..0.045),
                (forward * 0.8 + spread - Vec3::Y * 0.6) * 1.2,
            ));
        }
    }
}

/// The mean colour of the picture of `food`, or `CRUMB`.
fn crumb_color(
    food: ItemId,
    textures: Option<&MaterialResource>,
    images: Option<&Assets<Image>>,
) -> [u8; 3] {
    let picture = textures
        .and_then(|textures| textures.items.as_ref())
        .and_then(|atlas| atlas.handles.get(&format!("{food:?}")))
        .zip(images)
        .and_then(|(handle, images)| images.get(handle));
    picture
        .and_then(|image| mean_color(image, [1.0; 4]))
        .unwrap_or(CRUMB)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::hunger::EAT_MS;

    #[test]
    fn the_food_comes_up_to_the_mouth_and_bobs_at_each_bite() {
        assert_eq!(eating(0), HandOffset::NONE);
        // Up and towards the middle of the view, nearer to the eye
        let up = eating(RAISE_MS as u32);
        assert!(up.translation.x < -0.5 && up.translation.y > 0.2 && up.translation.z > 0.3);
        // Lowest at each bite, highest between two
        let bite = eating(FIRST_BITE_MS + BITE_MS);
        let between = eating(FIRST_BITE_MS + BITE_MS / 2);
        assert!(bite.translation.y < between.translation.y);
        for ms in (0..EAT_MS).step_by(10) {
            assert!(eating(ms).translation.is_finite());
        }
    }
}
