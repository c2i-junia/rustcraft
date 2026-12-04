//! The panorama behind the main menu (#209, #217), taken from the game itself: the lair at the
//! bottom of a deep world of seed `SEED` (`shared::world::lair`), a huge cavern of gloomrock
//! around a lake of lava, made a wild cave (`dress_the_lair`), with falls of lava pouring from
//! its roof, seen from above the lake. The camera looks along each axis, and the blurred
//! pictures, the lava glowing (`glow`), make the faces of the cubemap of `PANORAMA_FACES`,
//! written to `data/graphics/panorama/`. Run it again with `scripts/panorama.sh`.
//!
//! Each picture is taken with a field of view wider than the 90° of a face, and blurred whole:
//! the blur near an edge of a face reads beyond it. Near an edge, a face blends its picture with
//! that of its neighbour, which shows the same there (`blend`), so that the cube shows no seam.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use image::{imageops, Rgb, RgbImage};
use shared::players::game_mode::GameMode;
use shared::world::depths::Underground;
use shared::world::{lair, BlockData, BlockDirection, BlockId, TerrainNoises};

use super::caves::place;
use super::game::enter_world_with;
use super::harness::{Harness, Options};
use super::seed::GameFolder;
use super::shaders::hour;
use crate::camera::{underwater_fog_system, CameraController};
use crate::constants::SAVE_PATH;
use crate::mob::MobRoot;
use crate::player::PlayerBody;
use crate::ui::menus::panorama::PANORAMA_FACES;
use crate::world::time::ClientTime;
use crate::world::{ClientWorldMap, MeshBacklog, ShaderQuality};

/// The seed of the world whose lair is taken.
const SEED: u32 = 1;
/// The side of a face, in pixels: blurred, it needs no more.
const PANORAMA_FACE_SIZE: u32 = 512;
/// The side of a picture: a face and a margin around it, which the blur and the blending read.
const CAPTURED: u32 = PANORAMA_FACE_SIZE * 5 / 4;
/// How much the faces are blurred (the standard deviation of the Gaussian, in pixels of a face).
const BLUR: f32 = 3.0;
/// Where the eye is from the middle of the ground of the lair: above the lake, between the
/// island and the shore, six blocks above the lava.
const EYE: Vec3 = Vec3::new(-7.5, 6.0, -6.5);
/// The falls of lava that pour from cracks of the roof into the lake or onto its shore, by the
/// angle around the centre, in turns, how far from it, and how wide.
const FALLS: [(f32, i32, i32); 9] = [
    (0.02, 18, 2),
    (0.10, 23, 1),
    (0.21, 14, 1),
    (0.30, 21, 2),
    (0.42, 16, 1),
    (0.50, 23, 2),
    (0.73, 15, 1),
    (0.84, 20, 2),
    (0.93, 13, 1),
];

/// A deep world of `SEED` at the game time `time`, without hostile mobs, its player flying at
/// `at` in creative: it does not die while the pictures are taken.
fn folder(time: u64, at: Vec3) -> GameFolder {
    let folder = GameFolder::new()
        .with_file("video.ron", "(render_distance: 8)")
        .with_seeded_world("Panorama", SEED, time, Duration::ZERO)
        .with_player("Panorama", "Tester", move |player| {
            player.position = at;
            player.is_flying = true;
            player.game_mode = GameMode::Creative;
        });
    let meta = format!(
        "(format_version: 5, name: \"Panorama\", seed: ({SEED}), time: {time}, mobs: {{}}, \
         difficulty: Peaceful, \
         generation: (preset: Default, villages: true, dungeons: true, deep: true))"
    );
    let world = folder.path().join(SAVE_PATH).join("Panorama");
    std::fs::write(world.join("world.ron"), meta).unwrap();
    folder
}

/// Makes a cave of the lair around `centre`, as no player built it: its ground of slate, gravel
/// and obsidian is basalt, strewn with glowing magma, and its braziers are gone. Then pours the
/// falls of lava of `FALLS` from its roof down to the ground, with a pool where each lands. Only
/// what differs from the world the client holds is set, so that it can be done again whenever
/// the server sends a chunk of the lair anew.
fn dress_the_lair(h: &mut Harness, centre: IVec3) {
    let map = h.world().resource::<ClientWorldMap>();
    let id_at = |p: IVec3| map.blocks.get_block(p).map(|b| b.id);
    let rock = |p: IVec3| id_at(p).is_some_and(|id| id != BlockId::Lava);
    let block = |id| Some(BlockData::new(id, BlockDirection::Front));
    let mut blocks = Vec::new();
    let reach = lair::REACH + 1;
    for x in -reach..=reach {
        for z in -reach..=reach {
            for y in -6..=lair::ROOF + 2 {
                let p = centre + IVec3::new(x, y, z);
                // the same roll for a cell whatever the order
                let roll = (x * 73 + y * 151 + z * 37).rem_euclid(100);
                let new = match id_at(p) {
                    Some(BlockId::Slate | BlockId::Cobblestone) => BlockId::Basalt,
                    Some(BlockId::Gravel) if roll < 45 => BlockId::Magma,
                    Some(BlockId::Gravel) => BlockId::Basalt,
                    Some(BlockId::Obsidian) if roll < 30 => BlockId::Magma,
                    Some(BlockId::Obsidian) => BlockId::Basalt,
                    Some(BlockId::HewnStone | BlockId::Campfire) => {
                        blocks.push((p, None));
                        continue;
                    }
                    _ => continue,
                };
                blocks.push((p, block(new)));
            }
        }
    }
    let mut lava = Vec::new();
    for (turn, r, width) in FALLS {
        let angle = turn * std::f32::consts::TAU;
        let (dir, side) = (
            Vec2::new(angle.cos(), angle.sin()),
            Vec2::new(-angle.sin(), angle.cos()),
        );
        for w in 0..width {
            let at = (dir * r as f32 + side * w as f32).round().as_ivec2();
            let column = IVec3::new(centre.x + at.x, 0, centre.z + at.y);
            for y in centre.y + 1.. {
                if rock(column.with_y(y)) {
                    break;
                }
                lava.push(column.with_y(y));
            }
            // a pool where it lands
            for dx in -2i32..=2 {
                for dz in -2i32..=2 {
                    let p = column.with_y(centre.y) + IVec3::new(dx, 0, dz);
                    if dx.abs() + dz.abs() <= 2 && rock(p) && !rock(p + IVec3::Y) {
                        lava.push(p);
                    }
                }
            }
        }
    }
    // the lava over what the ground became
    let mut cells: HashMap<IVec3, Option<BlockData>> = blocks.into_iter().collect();
    cells.extend(lava.into_iter().map(|p| (p, block(BlockId::Lava))));
    cells.retain(|&p, new| map.blocks.get_block(p).map(|b| b.id) != new.map(|b| b.id));
    let blocks: Vec<_> = cells.into_iter().collect();
    if !blocks.is_empty() {
        place(h, blocks);
        // until its chunks are meshed again
        let start = Instant::now();
        let mut idle = 0;
        while idle < 10 && start.elapsed().as_secs() < 60 {
            h.frames(1);
            let backlog = h.world().resource::<MeshBacklog>().0;
            idle = if backlog == 0 { idle + 1 } else { 0 };
        }
    }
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
    let centre = lair::centre(SEED, &TerrainNoises::new(SEED), Underground::Deep);
    // `PANORAMA_EYE=x,y,z` tries another eye, from the centre, without a build
    let eye_from_centre = std::env::var("PANORAMA_EYE")
        .ok()
        .and_then(|eye| {
            let v: Vec<f32> = eye
                .split(',')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
        })
        .unwrap_or(EYE);
    let eye = centre.as_vec3() + eye_from_centre;
    let tick = hour(0.68);
    let mut h = enter_world_with(
        folder(tick, eye),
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
    dress_the_lair(&mut h, centre);

    // The UI, the body and the arm of the player, and the Ember Mother asleep on her island,
    // are out of the pictures
    let world = h.world_mut();
    let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
    for mut node in nodes.iter_mut(world) {
        node.display = Display::None;
    }
    let hidden: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<PlayerBody>, With<MobRoot>)>>()
        .iter(world)
        .collect();
    for entity in hidden {
        world.entity_mut(entity).insert(Visibility::Hidden);
    }
    h.hide_the_view_model();

    // Nothing moves from a face to the next, the lava as the flames, which would not meet at
    // the edges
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
        dress_the_lair(&mut h, centre);
        let world = h.world_mut();
        world.resource_mut::<ClientTime>().0 = tick;
        *world.get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(eye).looking_to(forward, up);
        // The fog of the place, which the fog system only gives to the camera of the player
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
        pictures.push(Picture::new(
            imageops::blur(&glow(&shot), BLUR),
            forward,
            up,
        ));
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

/// How far the glow of the lava spreads (the standard deviation of the Gaussian, in pixels of a
/// face), and how strong it is.
const GLOW_SPREAD: f32 = 16.0;
const GLOW: f32 = 1.2;

/// `shot` with the glow of its lava around it, as the eye sees a bright light in the dark: the
/// bright pixels, blurred wide, added to it. The margin of a picture holds the glow of what lies
/// just beyond its face.
fn glow(shot: &RgbImage) -> RgbImage {
    let bright = RgbImage::from_fn(shot.width(), shot.height(), |x, y| {
        let [r, g, b] = shot.get_pixel(x, y).0.map(f32::from);
        let level = ((r.max(g).max(b) - 120.) / 80.).clamp(0., 1.);
        Rgb([r, g, b].map(|c| (c * level) as u8))
    });
    let halo = imageops::blur(&bright, GLOW_SPREAD);
    RgbImage::from_fn(shot.width(), shot.height(), |x, y| {
        let (a, b) = (shot.get_pixel(x, y).0, halo.get_pixel(x, y).0);
        Rgb([0, 1, 2].map(|i| (a[i] as f32 + GLOW * b[i] as f32).min(255.) as u8))
    })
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
