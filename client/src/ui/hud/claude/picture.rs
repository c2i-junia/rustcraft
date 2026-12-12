//! The pictures Claude and its agents look at (`ClaudeNews::Look`): the world drawn by a camera of
//! its own into an image, from where they ask, while the player plays on; sent back as a JPEG
//! (`ClaudeOrder::Picture`). One at a time, the others wait.
//!
//! The game keeps a smaller copy of the last pictures of each thread (`Gallery`), which its
//! transcript shows in place of the call of `look`.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};
use bevy_renet::RenetClient;
use image::RgbaImage;
use shared::claude::{ClaudeOrder, ThreadId, PICTURE_BYTES};

use crate::camera::{world_camera, CameraController, ViewSettings};
use crate::photo::capture::encode;
use crate::photo::film::Picture;
use crate::render_layers::{BODY_LAYER, PORTAL_CHUNKS_LAYER, SURFACE_LAYER, TURNED_AWAY_LAYER};
use crate::state::GameState;
use crate::world::render_scale::view_image;

/// The size of a picture, in pixels: what is seen of a building, for about 900 tokens.
const SIZE: UVec2 = UVec2::new(1024, 640);
/// How many frames the camera draws before the picture is taken: the light of its sky and the
/// smoothing of its edges settle over several.
const SETTLING: u32 = 12;
/// How many more frames the picture may take to come back from the renderer.
const LATE: u32 = 240;
/// Before the cameras of the portals, which come before the player's.
const ORDER: isize = -64;
/// The size of the copy the game keeps of a picture.
const KEPT_SIZE: UVec2 = UVec2::new(512, 320);
/// The most pictures kept of a thread, and of all of them: about 650 KB each.
const KEPT_A_THREAD: usize = 6;
const KEPT: usize = 24;

/// A picture to draw: the ticket of the request, and where it is seen from and toward.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub ticket: u32,
    pub from: Option<[f32; 3]>,
    pub at: Option<[f32; 3]>,
    pub thread: Option<ThreadId>,
}

/// The last pictures the threads looked at, oldest first, as the game keeps them to show.
#[derive(Resource, Default)]
pub struct Gallery {
    shots: VecDeque<Shot>,
    /// How many pictures each thread asked for: the number of the next.
    asked: HashMap<ThreadId, usize>,
}

/// A picture of a thread: the `number`th it asked for, from 0; none when the game could not draw
/// it.
pub struct Shot {
    pub thread: ThreadId,
    pub number: usize,
    pub image: Option<Handle<Image>>,
}

impl Gallery {
    /// Keeps the next picture of `thread`, letting the oldest go past `KEPT_A_THREAD` of the
    /// thread and `KEPT` in all.
    pub fn keep(&mut self, thread: ThreadId, image: Option<Handle<Image>>) {
        let number = self.asked.entry(thread).or_default();
        self.shots.push_back(Shot {
            thread,
            number: *number,
            image,
        });
        *number += 1;
        let of_thread = self
            .shots
            .iter()
            .filter(|shot| shot.thread == thread)
            .count();
        if of_thread > KEPT_A_THREAD {
            let oldest = self.shots.iter().position(|shot| shot.thread == thread);
            if let Some(oldest) = oldest {
                self.shots.remove(oldest);
            }
        }
        while self.shots.len() > KEPT {
            self.shots.pop_front();
        }
    }

    /// The `number`th picture `thread` asked for, if it is kept.
    pub fn get(&self, thread: ThreadId, number: usize) -> Option<&Shot> {
        let mut shots = self.shots.iter();
        shots.find(|shot| shot.thread == thread && shot.number == number)
    }

    /// How many pictures `thread` asked for.
    pub fn asked(&self, thread: ThreadId) -> usize {
        self.asked.get(&thread).copied().unwrap_or_default()
    }
}

/// The pictures on their way.
#[derive(Resource, Default)]
pub struct Pictures {
    pub asked: VecDeque<Look>,
    drawing: Option<Drawing>,
    written: Option<(u32, Option<ThreadId>, Task<Written>)>,
}

/// What a picture comes back as: the JPEG sent, and the copy kept.
type Written = (Option<Vec<u8>>, Option<RgbaImage>);

/// The picture being drawn.
struct Drawing {
    ticket: u32,
    thread: Option<ThreadId>,
    camera: Entity,
    image: Handle<Image>,
    frames: u32,
    captured: Arc<Mutex<Option<Image>>>,
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Pictures>()
        .init_resource::<Gallery>()
        .add_systems(
            Update,
            (start, draw, send)
                .chain()
                .run_if(in_state(GameState::Game)),
        )
        // its camera goes with the game (`DespawnOnExit`)
        .add_systems(OnExit(GameState::Game), |mut commands: Commands| {
            commands.insert_resource(Pictures::default());
            commands.insert_resource(Gallery::default());
        });
}

/// Where the camera of `look` stands, the player's eye being at `eye`; none when it looks
/// nowhere.
fn view_of(look: &Look, eye: &Transform) -> Option<Transform> {
    let from = look.from.map_or(eye.translation, Vec3::from);
    let Some(at) = look.at.map(Vec3::from) else {
        return Some(Transform {
            translation: from,
            ..*eye
        });
    };
    let way = (at - from).try_normalize().filter(|_| from.is_finite())?;
    // from straight above, the north is up
    let up = match way.y.abs() > 0.999 {
        true => Vec3::NEG_Z,
        false => Vec3::Y,
    };
    Some(Transform::from_translation(from).looking_to(way, up))
}

/// Starts the next picture asked, once the one before is taken.
fn start(
    mut pictures: ResMut<Pictures>,
    player: Query<(&Transform, Option<&DistanceFog>, &Camera), With<CameraController>>,
    settings: Res<ViewSettings>,
    mut images: ResMut<Assets<Image>>,
    mut client: Option<ResMut<RenetClient>>,
    mut gallery: ResMut<Gallery>,
    mut commands: Commands,
) {
    if pictures.drawing.is_some() || pictures.written.is_some() {
        return;
    }
    let Some(look) = pictures.asked.pop_front() else {
        return;
    };
    let view = player.single().ok().and_then(|(eye, fog, camera)| {
        let view = view_of(&look, eye)?;
        Some((view, fog.cloned(), camera.clear_color))
    });
    let Some((view, fog, sky)) = view else {
        if let Some(thread) = look.thread {
            gallery.keep(thread, None);
        }
        let picture = ClaudeOrder::Picture {
            ticket: look.ticket,
            jpeg: None,
        };
        super::send_order(client.as_deref_mut(), &picture);
        return;
    };
    let image = images.add(view_image(SIZE));
    // all that a camera that is not the player's eye sees: the player too, and the faces and the
    // chunks the eye does not draw. From the eye itself, not the body it is in
    let mut layers = vec![0, SURFACE_LAYER, PORTAL_CHUNKS_LAYER, TURNED_AWAY_LAYER];
    if look.from.is_some() {
        layers.push(BODY_LAYER);
    }
    let camera = commands
        .spawn((
            world_camera(&settings, ORDER),
            view,
            RenderTarget::Image(image.clone().into()),
            DespawnOnExit(GameState::Game),
        ))
        .insert((RenderLayers::from_layers(&layers), fog.unwrap_or_default()))
        .entry::<Camera>()
        .and_modify(move |mut camera| camera.clear_color = sky)
        .entity()
        .id();
    pictures.drawing = Some(Drawing {
        ticket: look.ticket,
        thread: look.thread,
        camera,
        image,
        frames: 0,
        captured: Arc::default(),
    });
}

/// Takes the picture once its camera drew a few frames, and has it written as a JPEG.
fn draw(mut pictures: ResMut<Pictures>, mut commands: Commands) {
    let Some(drawing) = pictures.drawing.as_mut() else {
        return;
    };
    drawing.frames += 1;
    if drawing.frames == SETTLING {
        let captured = drawing.captured.clone();
        commands
            .spawn(Screenshot::image(drawing.image.clone()))
            .observe(move |shot: On<ScreenshotCaptured>| {
                if let Ok(mut captured) = captured.lock() {
                    *captured = Some(shot.image.clone());
                }
            });
    }
    let shot = drawing
        .captured
        .lock()
        .ok()
        .and_then(|mut shot| shot.take());
    if shot.is_none() && drawing.frames < SETTLING + LATE {
        return;
    }
    let (ticket, thread, camera) = (drawing.ticket, drawing.thread, drawing.camera);
    commands.entity(camera).despawn();
    pictures.drawing = None;
    let writing = async move { shot.map_or((None, None), written) };
    pictures.written = Some((ticket, thread, AsyncComputeTaskPool::get().spawn(writing)));
}

/// `shot` as a JPEG, and the smaller copy the game keeps.
fn written(shot: Image) -> Written {
    let rgba = match shot.try_into_dynamic() {
        Ok(picture) => picture.to_rgba8(),
        Err(err) => {
            warn!("Could not read a picture for Claude: {err}");
            return (None, None);
        }
    };
    let kept = image::imageops::resize(
        &rgba,
        KEPT_SIZE.x,
        KEPT_SIZE.y,
        image::imageops::FilterType::Triangle,
    );
    let jpeg = encode(&Picture {
        width: rgba.width(),
        height: rgba.height(),
        pixels: rgba.into_raw(),
    })
    .filter(|jpeg| jpeg.len() <= PICTURE_BYTES);
    (jpeg, Some(kept))
}

/// The copy of a picture as an image the UI draws.
fn image_of(kept: RgbaImage) -> Image {
    let size = Extent3d {
        width: kept.width(),
        height: kept.height(),
        depth_or_array_layers: 1,
    };
    Image::new(
        size,
        TextureDimension::D2,
        kept.into_raw(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Sends the picture once written, and keeps its copy.
fn send(
    mut pictures: ResMut<Pictures>,
    mut client: Option<ResMut<RenetClient>>,
    mut gallery: ResMut<Gallery>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some((ticket, thread, writing)) = pictures.written.as_mut() else {
        return;
    };
    let (ticket, thread) = (*ticket, *thread);
    let Some((jpeg, kept)) = check_ready(writing) else {
        return;
    };
    pictures.written = None;
    if let Some(thread) = thread {
        let image = kept.map(|kept| images.add(image_of(kept)));
        gallery.keep(thread, image);
    }
    let picture = ClaudeOrder::Picture { ticket, jpeg };
    super::send_order(client.as_deref_mut(), &picture);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(from: Option<[f32; 3]>, at: Option<[f32; 3]>) -> Look {
        Look {
            ticket: 1,
            from,
            at,
            thread: None,
        }
    }

    #[test]
    fn the_gallery_keeps_the_last_pictures_of_each_thread_and_finds_them_by_number() {
        let mut gallery = Gallery::default();
        for _ in 0..KEPT_A_THREAD + 2 {
            gallery.keep(1, None);
        }
        gallery.keep(2, None);
        assert_eq!(gallery.asked(1), KEPT_A_THREAD + 2);
        assert!(gallery.get(1, 0).is_none(), "the oldest went");
        assert!(gallery.get(1, KEPT_A_THREAD + 1).is_some());
        assert!(gallery.get(2, 0).is_some(), "another thread keeps its own");
        for thread in 10..10 + KEPT as ThreadId {
            gallery.keep(thread, None);
        }
        assert!(gallery.shots.len() <= KEPT);
        assert!(gallery.get(2, 0).is_none(), "the oldest of all went");
    }

    #[test]
    fn a_look_goes_from_its_point_toward_the_other_even_straight_down() {
        let eye = Transform::from_xyz(1.0, 70.0, 2.0).looking_to(Vec3::X, Vec3::Y);
        let ways = [
            (Some([0.0, 80.0, 0.0]), [10.0, 64.0, -4.0]),
            (Some([0.0, 120.0, 0.0]), [0.0, 64.0, 0.0]),
            (None, [5.0, 64.0, 5.0]),
        ];
        for (from, at) in ways {
            let view = view_of(&look(from, Some(at)), &eye).unwrap();
            let stands = from.map_or(eye.translation, Vec3::from);
            assert_eq!(view.translation, stands);
            let way = (Vec3::from(at) - stands).normalize();
            assert!(view.forward().dot(way) > 0.999, "{view:?}");
            assert!(view.rotation.is_finite());
        }
    }

    #[test]
    fn a_look_at_nothing_is_what_the_player_sees_and_one_at_its_own_place_is_refused() {
        let eye = Transform::from_xyz(1.0, 70.0, 2.0).looking_to(Vec3::X, Vec3::Y);
        assert_eq!(view_of(&look(None, None), &eye), Some(eye));
        let at = eye.translation.to_array();
        assert_eq!(view_of(&look(None, Some(at)), &eye), None);
        assert_eq!(view_of(&look(Some([f32::NAN; 3]), Some(at)), &eye), None);
    }
}
