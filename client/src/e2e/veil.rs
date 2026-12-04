//! The seas of clouds of the veils (`world::clouds::veil`), drawn in a game.

use std::sync::Arc;

use bevy::prelude::*;
use shared::world::{SkyWell, Veil, SKY_WELL_STEP};

use super::game::enter_world;
use super::seed::GameFolder;
use super::shaders::looking;
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::world::rendering::climate::WorldSkyWells;

/// A sea laid over the ground around the player is drawn with the shaders off, whose camera
/// smooths the edges with four samples a pixel: the pass copies a multisampled depth then
/// (`veil_render.rs`), which a texture that no pass can draw into cannot hold, and the game
/// stopped on the error. Seen from above, the clouds hide the grass.
#[test]
fn a_sea_is_drawn_over_a_multisampled_view() {
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 4)")
        .with_world("Veil");
    let mut h = enter_world(folder, "Veil");
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    let player = world
        .query_filtered::<&Transform, With<CurrentPlayerMarker>>()
        .single(world)
        .unwrap()
        .translation;
    // A well of 32 by 32 cells around the player, all lowered under a veil over the ground
    let cells = 32;
    let ground = player.y as i16;
    world.insert_resource(WorldSkyWells(Arc::from(vec![SkyWell {
        min: player.xz().as_ivec2() - IVec2::splat(cells / 2 * SKY_WELL_STEP),
        size: IVec2::splat(cells),
        surfaces: vec![-200; (cells * cells) as usize],
        veil: Some(Veil {
            top: ground + 30,
            bottom: ground + 5,
            flock: 0,
        }),
    }])));
    let eye = player + Vec3::Y * 90.;
    *world.get_mut::<Transform>(camera).unwrap() = Transform::from_translation(eye)
        .with_rotation(looking(eye, player + Vec3::new(0., 0., 30.)));
    h.frames(30);

    assert!(!h.has_exited(), "the game stopped while drawing the sea");
    let world = h.world_mut();
    let samples = world
        .query_filtered::<&Msaa, With<Camera3d>>()
        .iter(world)
        .next()
        .copied();
    assert_eq!(samples, Some(Msaa::Sample4), "the view is multisampled");
    let shot = h.screenshot();
    let (w, height) = shot.dimensions();
    let [r, g, b] = shot.get_pixel(w / 2, height / 2).0.map(i32::from);
    assert!(
        r.min(g).min(b) > 150 && r.max(g).max(b) - r.min(g).min(b) < 50,
        "the middle of the view is the white of the clouds, not {r},{g},{b}"
    );
}
