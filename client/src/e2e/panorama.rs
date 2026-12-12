//! The panoramas behind the main menu (#209, #231, `PANORAMA_PLACES`), taken from the game
//! itself, each in its folder of `assets/graphics/panorama/`:
//!
//! - the Abyss of seed 42 (`assets/content/abyss`, its mods run) at 07:12, from over its broken
//!   arch: le Doigt and its crown backlit by the low sun, its court of needles over the Veil,
//!   the strata of the walls in the morning light, the arch running into the south wall, the far
//!   wall and its falls; chosen among some sixty eyes and hours
//!   (`take_panoramas_at_the_places_of_a_file`);
//! - Le Brasier, the lobby of the official network (`games/lobby/mod/common`), opened from
//!   the bench as a player would (its `worldgen` lays the map, its `gameplay` sets the golden
//!   morning): the Heart and its meadows, the monument at its centre (the Heartcrystal, its halos
//!   and the Star of the Heart), the ring of islets and the motes of land between them, their
//!   waterfalls and vines, and the sea of clouds under them, seen from the air south of the Heart.
//!
//! The camera looks along each axis, and the blurred pictures make the faces of the cubemap of
//! `PANORAMA_FACES`. Run them again with `tools/dev/panorama.sh`; the mods of the place must be
//! built (`just build-mods abyss lobby`). `e2e::places::take_panoramas_at_the_places_of_a_file`
//! takes candidates, one from each shot of a file of places, to choose an eye.
//!
//! Each picture is taken with a field of view wider than the 90° of a face, and blurred whole:
//! the blur near an edge of a face reads beyond it. Near an edge, a face blends its picture with
//! that of its neighbour, which shows the same there (`blend`), so that the cube shows no seam.

use std::path::Path;
use web_time::Instant;

use accesskit::Role;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use image::{imageops, Rgb, RgbImage};
use shared::world::BiomeSet;

use super::harness::{Harness, Options, SCREEN, SERVER, STARTUP};
use super::locator::Locator as L;
use super::places;
use super::seed::GameFolder;
use crate::camera::{underwater_fog_system, CameraController};
use crate::i18n::tr;
use crate::mob::MobRoot;
use crate::player::PlayerBody;
use crate::scenery::labels::LabelSprite;
use crate::state::GameState;
use crate::ui::menus::bench::BENCH_TITLE;
use crate::ui::menus::panorama::PANORAMA_FACES;
use crate::world::time::ClientTime;
use crate::world::{ClientWorldMap, MeshBacklog, ShaderQuality};

/// The side of a face, in pixels: blurred, it needs no more.
const PANORAMA_FACE_SIZE: u32 = 512;
/// The side of a picture: a face and a margin around it, which the blur and the blending read.
pub(super) const CAPTURED: u32 = PANORAMA_FACE_SIZE * 5 / 4;
/// How much the faces are blurred (the standard deviation of the Gaussian, in pixels of a face).
const BLUR: f32 = 3.0;
/// Where the eye is, in the coordinates of the lobby (the crystal at x = z = 0, the top of the
/// Heart at y = 64, the islets 88 blocks around): over the south edge of the Heart, some twenty
/// blocks above its meadows, the spawn and the monument ahead to the north, the islets of the
/// ring on either side, and the clouds below.
const EYE: Vec3 = Vec3::new(6.5, 84.0, 40.5);
/// How far the client sees, in chunks: the whole map of the lobby, which ends 128 blocks from
/// its centre, from the spawn.
const RENDER_DISTANCE: u32 = 10;

/// The world of the Abyss's panorama: the seed, and the centre of its Abyss, which `/locate
/// abyss` gives (`assets/content/abyss/mod/places.txt`).
const ABYSS_SEED: u32 = 42;
const ABYSS_CENTRE: Vec3 = Vec3::new(-797.5, 0.0, 137.5);
/// Where the eye is, from the centre of the Abyss: beside the arch, 12 blocks east of its deck
/// and some 16 above it, le Doigt (15, 38) 118 blocks to the north-north-west: far and high
/// enough that the crown of its tree has sky above it and the deck's parapet stays out of the
/// view, the deck off the middle when the view looks back along it.
const ABYSS_EYE: Vec3 = Vec3::new(61.0, 74.0, 147.0);
/// The hour of the Abyss's panorama (12 noon, 0 midnight): 07:12, the sun low, just clear of le
/// Doigt's shoulder, and the Veil still lilac.
const ABYSS_HOUR: f32 = 7.2;
/// How far the client sees, in chunks: the far wall of the Abyss is 400 blocks from its lip.
const ABYSS_RENDER_DISTANCE: u32 = 28;

/// `PANORAMA_EYE=x,y,z`, another eye to try without a build.
fn eye_to_try() -> Option<Vec3> {
    std::env::var("PANORAMA_EYE").ok().and_then(|eye| {
        let v: Vec<f32> = eye
            .split(',')
            .filter_map(|n| n.trim().parse().ok())
            .collect();
        (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
    })
}

/// The folder of a place's faces, and that of its sharp pictures, to look at.
fn folders(place: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    (
        shared::paths::source_assets()
            .join("graphics/panorama")
            .join(place),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../target/ui-snapshots/panorama")
            .join(place),
    )
}

#[test]
#[ignore = "writes the Abyss's panorama of the main menu: tools/dev/panorama.sh abyss"]
fn render_the_abyss_panorama() {
    // `PANORAMA_EYE` from the centre of the Abyss
    let eye = ABYSS_CENTRE + eye_to_try().unwrap_or(ABYSS_EYE);
    let mut h = places::enter_at(
        "Panorama",
        ABYSS_SEED,
        &["abyss".to_string()],
        BiomeSet::Classic,
        ABYSS_RENDER_DISTANCE,
        eye,
        Some(ABYSS_HOUR),
    );
    h.resize(CAPTURED, CAPTURED);
    // the chunks that came last are meshed, and lit, a while after
    places::settle_frames(&mut h, 20.);
    // the hour, which went on while the world loaded
    places::set_hour(&mut h, ABYSS_HOUR);
    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<Camera3d>>()
        .iter(world)
        .next()
        .unwrap();
    let (folder, sharp) = folders("abyss");
    take_the_faces(&mut h, camera, eye, &folder, &sharp);
}

#[test]
#[ignore = "writes the lobby's panorama of the main menu: tools/dev/panorama.sh lobby"]
fn render_the_lobby_panorama() {
    // The shaders the game draws with by default; `PANORAMA_SHADERS=off` for lavapipe
    let quality = std::env::var("PANORAMA_SHADERS")
        .ok()
        .and_then(|tag| {
            ShaderQuality::ALL
                .into_iter()
                .find(|quality| format!("{quality:?}").eq_ignore_ascii_case(&tag))
        })
        .unwrap_or_default();
    let eye = eye_to_try().unwrap_or(EYE);

    // The lobby, opened from the bench, which the developer mode shows: the first game of its
    // list, focused when it opens
    let folder = GameFolder::new()
        .with_file(
            "video.ron",
            &format!("(render_distance: {RENDER_DISTANCE})"),
        )
        .with_file("interface.ron", "(developer_mode: true)");
    let mut h = Harness::start(
        folder,
        Options {
            width: CAPTURED,
            height: CAPTURED,
            shaders: Some(quality),
            ..Options::default()
        },
    );
    h.wait_for(&L::lang("home.singleplayer"), STARTUP);
    h.click_when_ready(&L::role(
        Role::Button,
        tr(crate::ui::menus::home::BENCH_LABEL),
    ));
    h.wait_for(&L::text(tr(BENCH_TITLE)), SCREEN);
    h.frames(2);
    assert!(
        h.focus_label()
            .is_some_and(|label| label.starts_with("Lobby")),
        "the lobby is not first on the bench, or not built (just build-mods): {:?}",
        h.focus_label()
    );
    h.press(KeyCode::Enter);
    h.wait_for_game_state(GameState::Game, SERVER);

    let world = h.world_mut();
    let camera = world
        .query_filtered::<Entity, With<CameraController>>()
        .single(world)
        .unwrap();
    world.entity_mut(camera).remove::<CameraController>();
    let (folder, sharp) = folders("lobby");
    take_the_faces(&mut h, camera, eye, &folder, &sharp);
}

/// Takes a panorama from `eye` with `camera`, its controller taken off, once the chunks around
/// are loaded and meshed: the UI, the bodies of the players, the creatures and the floating
/// titles out of the pictures, the time held, the six blurred faces of `PANORAMA_FACES` written
/// to `folder`, and the sharp middles of the pictures to `sharp`, to look at.
pub(super) fn take_the_faces(
    h: &mut Harness,
    camera: Entity,
    eye: Vec3,
    folder: &Path,
    sharp: &Path,
) {
    // The hour of the world as it is now, held while the chunks settle and the faces are taken
    let tick = h.world().resource::<ClientTime>().0;
    // Taken once the chunks held did not change for three seconds, and all are meshed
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
    let start = Instant::now();
    let mut idle = 0;
    while idle < 10 && start.elapsed().as_secs() < 60 {
        h.frames(1);
        let backlog = h.world().resource::<MeshBacklog>().0;
        idle = if backlog == 0 { idle + 1 } else { 0 };
    }
    h.frames(60);

    // The UI, the bodies of the players, the creatures and the floating titles are out of the
    // pictures: the menu draws its own over them, and a title would show as a smear
    let world = h.world_mut();
    let mut nodes = world.query_filtered::<&mut Node, Without<ChildOf>>();
    for mut node in nodes.iter_mut(world) {
        node.display = Display::None;
    }
    let hidden: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<PlayerBody>, With<MobRoot>, With<LabelSprite>)>>()
        .iter(world)
        .collect();
    for entity in hidden {
        world.entity_mut(entity).insert(Visibility::Hidden);
    }
    h.hide_the_view_model();

    // Nothing moves from a face to the next, the water as the clouds, which would not meet at
    // the edges
    h.world_mut().resource_mut::<Time<Virtual>>().pause();

    // The middle `PANORAMA_FACE_SIZE` pixels of a picture span 90°
    let world = h.world_mut();
    if let Projection::Perspective(perspective) =
        world.get_mut::<Projection>(camera).unwrap().as_mut()
    {
        perspective.fov = 2. * (CAPTURED as f32 / PANORAMA_FACE_SIZE as f32).atan();
    }
    std::fs::create_dir_all(folder).unwrap();
    std::fs::create_dir_all(sharp).unwrap();
    let margin = (CAPTURED - PANORAMA_FACE_SIZE) / 2;
    let mut pictures = Vec::new();
    for (name, forward, up) in PANORAMA_FACES {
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
        pictures.push(Picture::new(imageops::blur(&shot, BLUR), forward, up));
    }
    h.world_mut().resource_mut::<Time<Virtual>>().unpause();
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
