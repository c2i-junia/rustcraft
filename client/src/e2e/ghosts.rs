//! The ghost of a race: a player's model, see-through and tinted, its name over it, which the
//! server moves frame by frame.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use shared::messages::{GhostFrame, GhostView};
use shared::players::Player;

use super::game::enter_world;
use super::harness::{Harness, SCREEN, SERVER};
use super::seed::GameFolder;
use crate::player::ghost::{Ghost, GhostLabel, GhostUpdate, GHOST_ALPHA};
use crate::player::model::BodyPart;
use crate::player::{CurrentPlayerMarker, PlayerLabel};

fn player(w: &World) -> Player {
    let mut players = w
        .try_query_filtered::<&Player, With<CurrentPlayerMarker>>()
        .unwrap();
    players.single(w).unwrap().clone()
}

fn send(h: &mut Harness, update: GhostUpdate) {
    h.world_mut().write_message(update);
}

/// The mean colour of the pixels in a square of `size` about the centre of `shot`.
fn centre_color(shot: &image::RgbImage, size: u32) -> Vec3 {
    let (cx, cy) = (shot.width() / 2, shot.height() / 2);
    let mut sum = Vec3::ZERO;
    for y in cy - size / 2..cy + size / 2 {
        for x in cx - size / 2..cx + size / 2 {
            sum += Vec3::from_array(shot.get_pixel(x, y).0.map(f32::from));
        }
    }
    sum / (size * size) as f32
}

#[test]
#[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
fn a_ghost_shows_see_through_with_its_name_and_goes_when_stopped() {
    let mut h = enter_world(GameFolder::new().with_world("Ghosts"), "Ghosts");
    h.wait_until("the player on the ground", SERVER, |w| player(w).on_ground);
    h.hide_the_view_model();
    let empty = h.screenshot();

    // Three blocks ahead, at the player's height, facing it
    let here = player(h.world());
    let world = h.world_mut();
    let camera = *world
        .query_filtered::<&GlobalTransform, With<Camera3d>>()
        .iter(world)
        .next()
        .unwrap();
    let ahead = camera.forward().with_y(0.0).normalize() * 3.0;
    let facing = ahead.x.atan2(ahead.z);
    let frame = |x: f32| GhostFrame {
        id: 7,
        position: here.position + ahead + camera.right() * x,
        yaw: facing,
        pitch: 0.0,
        pose: GhostFrame::ON_GROUND,
        ..Default::default()
    };
    send(
        &mut h,
        GhostUpdate::Start(GhostView {
            id: 7,
            name: "Alice".into(),
            color: 0x5FE1FF,
            ..default()
        }),
    );
    h.frames(2);
    send(&mut h, GhostUpdate::Frames(vec![frame(0.0)]));
    h.wait_until("the ghost shown", SCREEN, |w| {
        let mut ghosts = w.try_query::<(&Ghost, &Visibility)>().unwrap();
        ghosts
            .iter(w)
            .any(|(ghost, shown)| ghost.id == 7 && *shown == Visibility::Inherited)
    });
    h.frames(10);

    // Its body is see-through, casts no shadow, and has its name over it, in first person too
    let w = h.world_mut();
    let parts: Vec<Entity> = w
        .query_filtered::<Entity, With<BodyPart>>()
        .iter(w)
        .collect();
    let mut see_through = 0;
    for part in parts {
        let mut children = w.query::<&Children>();
        let meshes: Vec<Entity> = children
            .query(w)
            .iter_descendants(part)
            .chain([part])
            .collect();
        for mesh in meshes {
            let Some(material) = w.get::<MeshMaterial3d<StandardMaterial>>(mesh) else {
                continue;
            };
            let material = w
                .resource::<Assets<StandardMaterial>>()
                .get(&material.0)
                .unwrap();
            if material.alpha_mode == AlphaMode::Blend
                && (material.base_color.alpha() - GHOST_ALPHA).abs() < 1e-6
            {
                assert!(w.get::<NotShadowCaster>(mesh).is_some(), "a ghost's shadow");
                see_through += 1;
            }
        }
    }
    assert!(see_through >= 6, "the ghost's meshes: {see_through}");
    let mut labels = w.query_filtered::<(&PlayerLabel, &Visibility), With<GhostLabel>>();
    let (label, shown) = labels.single(w).unwrap();
    assert_eq!(label.name, "Ghost: Alice");
    assert_eq!(*shown, Visibility::Visible);

    // It is in the middle of the picture, and what is behind it shows through
    let with_ghost = h.screenshot();
    h.snapshot("ghost");
    let difference = (centre_color(&with_ghost, 8) - centre_color(&empty, 8)).length();
    assert!(difference > 10.0, "no ghost in the middle: {difference}");

    // It eases to its next frame, and goes when stopped
    send(&mut h, GhostUpdate::Frames(vec![frame(1.0)]));
    h.wait_until("the ghost moved", SCREEN, |w| {
        let mut ghosts = w.try_query::<(&Ghost, &Transform)>().unwrap();
        ghosts
            .iter(w)
            .any(|(_, at)| at.translation.distance(frame(1.0).position) < 0.01)
    });
    send(&mut h, GhostUpdate::Stop(7));
    h.wait_until("the ghost gone", SCREEN, |w| {
        w.try_query::<&Ghost>().unwrap().iter(w).next().is_none()
            && w.try_query::<&GhostLabel>()
                .unwrap()
                .iter(w)
                .next()
                .is_none()
    });
}
