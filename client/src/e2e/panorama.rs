//! The panorama behind the main menu (#209), taken from the game itself: from above the lake
//! between a forest and hills of the world of seed 1 (`shaders::SITE`), in the morning, the
//! camera looks along each axis, and the blurred pictures make the faces of the cubemap of
//! `PANORAMA_FACES`, written to `data/graphics/panorama/`. Run it again with
//! `scripts/panorama.sh`.
//!
//! Each picture is taken with a field of view wider than the 90° of a face, and blurred whole:
//! the blur near an edge of a face reads beyond it. Near an edge, a face blends its picture with
//! that of its neighbour, which shows the same there (`blend`), so that the cube shows no seam.

use std::path::Path;
use std::time::{Duration, Instant};

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use image::{imageops, Rgb, RgbImage};
use shared::players::game_mode::GameMode;
use shared::players::Player;
use shared::world::BlockId;

use super::game::enter_world_with;
use super::harness::Options;
use super::seed::GameFolder;
use super::shaders::{hour, surface, SEED, SITE};
use crate::camera::{underwater_fog_system, CameraController};
use crate::constants::SAVE_PATH;
use crate::network::hash_string_to_u64;
use crate::player::PlayerBody;
use crate::ui::menus::panorama::PANORAMA_FACES;
use crate::world::time::ClientTime;
use crate::world::{ClientWorldMap, ShaderQuality};

/// The side of a face, in pixels: blurred, it needs no more.
const PANORAMA_FACE_SIZE: u32 = 512;
/// The side of a picture: a face and a margin around it, which the blur and the blending read.
const CAPTURED: u32 = PANORAMA_FACE_SIZE * 5 / 4;
/// How much the faces are blurred (the standard deviation of the Gaussian, in pixels of a face).
const BLUR: f32 = 3.0;
/// The height of the eye above the lake.
const ABOVE_THE_WATER: f32 = 9.0;

/// The world of `SEED` at the game time `time`, its player flying at `SITE` in creative: it
/// does not die while the pictures are taken.
fn folder(time: u64) -> GameFolder {
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 16)")
        .with_seeded_world("Panorama", SEED, time, Duration::ZERO);
    let id = hash_string_to_u64("Tester");
    let mut player = Player::new(id, "Tester".to_string(), SITE, Transform::default());
    player.is_flying = true;
    player.game_mode = GameMode::Creative;
    let players = folder
        .path()
        .join(SAVE_PATH)
        .join("Panorama")
        .join("players");
    std::fs::create_dir_all(&players).unwrap();
    std::fs::write(
        players.join(format!("{id}.ron")),
        ron::ser::to_string(&player).unwrap(),
    )
    .unwrap();
    folder
}

#[test]
#[ignore = "writes the panorama of the main menu: scripts/panorama.sh"]
fn render_the_panorama() {
    // The shaders the game draws with by default; `PANORAMA_SHADERS=off` for lavapipe
    let quality = std::env::var("PANORAMA_SHADERS")
        .ok()
        .and_then(|tag| {
            ShaderQuality::ALL
                .into_iter()
                .find(|quality| format!("{quality:?}").eq_ignore_ascii_case(&tag))
        })
        .unwrap_or_default();
    let tick = hour(0.68);
    let mut h = enter_world_with(
        folder(tick),
        "Panorama",
        Options {
            width: CAPTURED,
            height: CAPTURED,
            shaders: Some(quality),
            ..Options::default()
        },
    );
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    // Taken once the chunks held did not change for three seconds
    let mut last = (usize::MAX, Instant::now());
    while last.1.elapsed().as_secs_f64() < 3. {
        h.frames(1);
        let held = h
            .world()
            .resource::<ClientWorldMap>()
            .blocks
            .chunk_positions()
            .count();
        if held != last.0 {
            last = (held, Instant::now());
        }
    }
    h.frames(60);

    // The UI, the body and the arm of the player are out of the pictures
    let world = h.world_mut();
    let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
    for mut node in nodes.iter_mut(world) {
        node.display = Display::None;
    }
    let bodies: Vec<Entity> = world
        .query_filtered::<Entity, With<PlayerBody>>()
        .iter(world)
        .collect();
    for body in bodies {
        world.entity_mut(body).insert(Visibility::Hidden);
    }
    h.hide_the_view_model();

    // Above the water nearest to the site
    let map = h.world().resource::<ClientWorldMap>();
    let (cx, cz) = (SITE.x as i32, SITE.z as i32);
    let water = (-60..=60)
        .flat_map(|dz| (-60..=60).map(move |dx| (cx + dx, cz + dz)))
        .filter(|&(x, z)| surface(map, x, z).is_some_and(|(_, b)| b == BlockId::Water))
        .min_by_key(|&(x, z)| (x - cx).pow(2) + (z - cz).pow(2))
        .expect("water near the site");
    let water_y = surface(map, water.0, water.1).unwrap().0 as f32;
    let eye = Vec3::new(
        water.0 as f32 + 0.5,
        water_y + ABOVE_THE_WATER,
        water.1 as f32 + 0.5,
    );

    // Nothing moves from a face to the next, the leaves and the water as the clouds, which would
    // not meet at the edges
    h.world_mut().resource_mut::<Time<Virtual>>().pause();

    // The middle `PANORAMA_FACE_SIZE` pixels of a picture span 90°
    let world = h.world_mut();
    if let Projection::Perspective(perspective) =
        world.get_mut::<Projection>(camera).unwrap().as_mut()
    {
        perspective.fov = 2. * (CAPTURED as f32 / PANORAMA_FACE_SIZE as f32).atan();
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/graphics/panorama");
    let sharp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/ui-snapshots/panorama");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&sharp).unwrap();
    let margin = (CAPTURED - PANORAMA_FACE_SIZE) / 2;
    let mut pictures = Vec::new();
    for (name, forward, up) in PANORAMA_FACES {
        let world = h.world_mut();
        world.resource_mut::<ClientTime>().0 = tick;
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(eye).looking_to(forward, up);
        // The sky of the hour, which the fog system only gives to the camera of the player
        world.entity_mut(camera).insert(CameraController::default());
        world.run_system_once(underwater_fog_system).unwrap();
        world.entity_mut(camera).remove::<CameraController>();
        // Long enough for the effects that accumulate over frames to settle, at the same hour
        // whatever the server says meanwhile
        for _ in 0..30 {
            h.world_mut().resource_mut::<ClientTime>().0 = tick;
            h.frames(1);
        }
        let shot = h.screenshot();
        imageops::crop_imm(
            &shot,
            margin,
            margin,
            PANORAMA_FACE_SIZE,
            PANORAMA_FACE_SIZE,
        )
        .to_image()
        .save(sharp.join(format!("{name}.png")))
        .unwrap();
        pictures.push(Picture::new(imageops::blur(&shot, BLUR), forward, up));
    }
    for (name, forward, up) in PANORAMA_FACES {
        let face = Picture::new(RgbImage::new(1, 1), forward, up);
        let n = PANORAMA_FACE_SIZE as f32;
        let image = RgbImage::from_fn(PANORAMA_FACE_SIZE, PANORAMA_FACE_SIZE, |i, j| {
            let a = 2. * (i as f32 + 0.5) / n - 1.;
            let b = 2. * (j as f32 + 0.5) / n - 1.;
            blend(&pictures, face.forward + a * face.right - b * face.up)
        });
        image.save(folder.join(format!("{name}.png"))).unwrap();
    }
}

/// A picture taken by a camera that looked to `forward`, `up` up and `right` to its right, over
/// `CAPTURED_TAN` either way of its middle.
struct Picture {
    image: RgbImage,
    forward: Vec3,
    up: Vec3,
    right: Vec3,
}

/// The tangent of half the field of view of a picture.
const CAPTURED_TAN: f32 = CAPTURED as f32 / PANORAMA_FACE_SIZE as f32;

impl Picture {
    fn new(image: RgbImage, forward: Vec3, up: Vec3) -> Self {
        Self {
            image,
            forward,
            up,
            right: forward.cross(up),
        }
    }

    /// What the picture shows in the direction `d`, and how far from its edge, from 0 at the
    /// edge to 1 at the edge of the face in its middle; `None` out of it.
    fn sample(&self, d: Vec3) -> Option<(Vec3, f32)> {
        let depth = d.dot(self.forward);
        if depth <= 0. {
            return None;
        }
        let x = d.dot(self.right) / depth;
        let y = d.dot(self.up) / depth;
        let reach = x.abs().max(y.abs());
        if reach >= CAPTURED_TAN {
            return None;
        }
        let size = self.image.width() as f32;
        let u = (x / CAPTURED_TAN + 1.) / 2. * size - 0.5;
        let v = (1. - y / CAPTURED_TAN) / 2. * size - 0.5;
        let weight = ((CAPTURED_TAN - reach) / (CAPTURED_TAN - 1.)).min(1.);
        Some((bilinear(&self.image, u, v), weight))
    }
}

/// The colour in the direction `d`, of the pictures that show it, each weighted by how far it is
/// from their edge: where two faces meet, both pictures show it as much, and the one gives way to
/// the other smoothly over the margin, whatever differs between them (the shadows, the ambient
/// occlusion of the screen, the reflections, which depend on where the camera looks).
fn blend(pictures: &[Picture], d: Vec3) -> Rgb<u8> {
    let (sum, total) = pictures
        .iter()
        .filter_map(|picture| picture.sample(d))
        .fold((Vec3::ZERO, 0.), |(sum, total), (colour, weight)| {
            (sum + colour * weight, total + weight)
        });
    let colour = (sum / total).round();
    Rgb([colour.x as u8, colour.y as u8, colour.z as u8])
}

/// The colour of `image` at `(u, v)`, between the middles of its pixels.
fn bilinear(image: &RgbImage, u: f32, v: f32) -> Vec3 {
    let (w, h) = (image.width() as i32 - 1, image.height() as i32 - 1);
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let pixel = |x: f32, y: f32| {
        let p = image.get_pixel((x as i32).clamp(0, w) as u32, (y as i32).clamp(0, h) as u32);
        Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
    };
    let top = pixel(x0, y0).lerp(pixel(x0 + 1., y0), fx);
    let bottom = pixel(x0, y0 + 1.).lerp(pixel(x0 + 1., y0 + 1.), fx);
    top.lerp(bottom, fy)
}
