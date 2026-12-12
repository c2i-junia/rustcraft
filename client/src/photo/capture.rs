//! The shot: the left button, the camera raised, takes the screen of the frame, drawn
//! without the viewfinder (`viewfinder::hide_the_hud`). A task crops it to the frame, develops
//! it on the film, shrinks it to a print and writes it as a JPEG, which goes to the server
//! (`PhotoRequest::Print`); the full-size shot is saved as a PNG negative in the game folder.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};
use bevy_renet::RenetClient;
use shared::features::FeatureCodec;
use shared::messages::ClientToServerMessage;
use shared::paths::GameFolderPaths;
use shared::players::Inventory;
use shared::world::photos::{
    Film, PhotoRequest, PrintRefusal, MAX_PRINT_BYTES, PRINT_HEIGHT, PRINT_WIDTH,
};
use shared::world::WorldRules;

use super::film::{develop, Picture};
use super::viewfinder::{frame_rect, paper, sound, Viewfinder};
use crate::audio::PlayNamedSound;
use crate::camera::CameraController;
use crate::i18n::{tr, trf};
use crate::network::SendGameMessageExtension;

/// The folder of the negatives, in the game folder.
pub const NEGATIVES_FOLDER: &str = "photos";
/// The shortest time between two shots, in seconds: the film winds on.
const WIND_ON: f32 = 0.8;
/// The most frames a shot waits for the screen before it is given up.
const MAX_EXPOSURE_FRAMES: u32 = 30;
/// The qualities a print is written at, the first whose JPEG is light enough.
const QUALITIES: [u8; 5] = [88, 80, 70, 60, 50];

/// How a shot was taken.
#[derive(Clone, Copy, Debug)]
struct Exposure {
    film: Film,
    focal: u16,
    eye: Vec3,
    rotation: Quat,
}

/// A shot developed: its print, as a picture and as a JPEG, and where its negative went.
struct Developed {
    exposure: Exposure,
    print: Picture,
    jpeg: Option<Vec<u8>>,
    negative: Result<PathBuf, String>,
}

/// The shots on their way: the screen of the one being taken, those being developed, and the
/// prints sent to the server waiting for their ids.
#[derive(Resource, Default)]
pub struct Darkroom {
    captured: Arc<Mutex<Option<Image>>>,
    exposure: Option<Exposure>,
    developing: Vec<Task<Developed>>,
    /// The pictures of the prints sent, oldest first: each is that of the next print the server
    /// says it printed (`PhotoNews::Printed`).
    pub(super) awaiting: VecDeque<(Handle<Image>, Picture)>,
    /// Whether the player was told where the negatives go.
    told_negatives: bool,
}

/// The lang key of the words of `refusal`.
pub(super) fn refusal_key(refusal: PrintRefusal) -> &'static str {
    match refusal {
        PrintRefusal::Off => "photo.refused.off",
        PrintRefusal::NoCamera => "photo.refused.no_camera",
        PrintRefusal::NoPaper => "photo.refused.no_paper",
        PrintRefusal::TooSoon => "photo.refused.too_soon",
        PrintRefusal::Unreadable => "photo.refused.unreadable",
    }
}

/// The left button, the camera raised, takes a shot: unless the film is still winding on, or
/// the shot could not be printed, which the shutter says by staying shut.
#[allow(clippy::too_many_arguments)]
pub fn shoot(
    mouse: Res<ButtonInput<MouseButton>>,
    inventory: Res<Inventory>,
    rules: Option<Res<WorldRules>>,
    camera: Query<(&GlobalTransform, &RenderTarget), With<CameraController>>,
    time: Res<Time<Real>>,
    mut viewfinder: ResMut<Viewfinder>,
    mut darkroom: ResMut<Darkroom>,
    mut sounds: MessageWriter<PlayNamedSound>,
    mut commands: Commands,
) {
    if !viewfinder.raised() || !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let now = time.elapsed_secs();
    let winding = viewfinder.shot_at.is_some_and(|at| now - at < WIND_ON);
    if viewfinder.exposing.is_some() || winding {
        return;
    }
    let refusal = if rules.is_some_and(|rules| !rules.photography) {
        Some(PrintRefusal::Off)
    } else if !inventory.in_creative && paper(&inventory) == 0 {
        Some(PrintRefusal::NoPaper)
    } else {
        None
    };
    if let Some(refusal) = refusal {
        viewfinder.tell(tr(refusal_key(refusal)).to_string(), now);
        sounds.write(sound("camera/refused", 0.9, None));
        return;
    }
    let Ok((camera, target)) = camera.single() else {
        return;
    };
    darkroom.exposure = Some(Exposure {
        film: viewfinder.film,
        focal: viewfinder.focal,
        eye: camera.translation(),
        rotation: camera.rotation(),
    });
    viewfinder.exposing = Some(0);
    sounds.write(sound("camera/shutter", 1.0, None));
    let captured = darkroom.captured.clone();
    // What the eye's camera draws into: the window, which the HUD hidden leaves to the world
    commands
        .spawn(Screenshot(target.clone()))
        .observe(move |shot: On<ScreenshotCaptured>| {
            if let Ok(mut captured) = captured.lock() {
                *captured = Some(shot.image.clone());
            }
        });
}

/// Takes the screen of the shot once captured, and sends it to be developed.
pub fn expose(
    time: Res<Time<Real>>,
    paths: Option<Res<GameFolderPaths>>,
    mut viewfinder: ResMut<Viewfinder>,
    mut darkroom: ResMut<Darkroom>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    let Some(frames) = viewfinder.exposing else {
        return;
    };
    let screen = darkroom
        .captured
        .lock()
        .ok()
        .and_then(|mut captured| captured.take());
    let Some(screen) = screen else {
        if frames >= MAX_EXPOSURE_FRAMES {
            warn!("The screen of a shot never came: the shot is lost");
            viewfinder.exposing = None;
            darkroom.exposure = None;
        } else {
            viewfinder.exposing = Some(frames + 1);
        }
        return;
    };
    viewfinder.exposing = None;
    viewfinder.shot_at = Some(time.elapsed_secs());
    let Some(exposure) = darkroom.exposure.take() else {
        return;
    };
    sounds.write(sound("camera/advance", 0.6, None));
    let rgba = match screen.try_into_dynamic() {
        Ok(picture) => picture.to_rgba8(),
        Err(err) => {
            warn!("Could not read the screen of a shot: {err}");
            return;
        }
    };
    let screen = Picture {
        width: rgba.width(),
        height: rgba.height(),
        pixels: rgba.into_raw(),
    };
    let folder = paths.map(|paths| paths.game_folder_path.join(NEGATIVES_FOLDER));
    let task =
        AsyncComputeTaskPool::get().spawn(async move { develop_shot(screen, exposure, folder) });
    darkroom.developing.push(task);
}

/// Crops `screen` to the frame of the viewfinder and develops it: the print, written as a JPEG,
/// and the negative, full size, saved into `folder`.
fn develop_shot(screen: Picture, exposure: Exposure, folder: Option<PathBuf>) -> Developed {
    let frame = frame_rect(Vec2::new(screen.width as f32, screen.height as f32));
    let x = (frame.min.x.round().max(0.0) as u32).min(screen.width.saturating_sub(1));
    let y = (frame.min.y.round().max(0.0) as u32).min(screen.height.saturating_sub(1));
    let width = (frame.width().round() as u32).clamp(1, screen.width - x);
    let height = (frame.height().round() as u32).clamp(1, screen.height - y);
    let mut shot = screen.crop(x, y, width, height);
    let mut print = shot.resized(PRINT_WIDTH, PRINT_HEIGHT);
    develop(&mut print, exposure.film);
    let jpeg = encode(&print);
    develop(&mut shot, exposure.film);
    let negative = match folder {
        Some(folder) => save_negative(&shot, &folder),
        None => Err("no game folder".to_string()),
    };
    Developed {
        exposure,
        print,
        jpeg,
        negative,
    }
}

/// `print` as a JPEG of at most `MAX_PRINT_BYTES`, at the best quality that fits.
pub(crate) fn encode(print: &Picture) -> Option<Vec<u8>> {
    let rgb = print.rgb();
    let (width, height) = (
        u16::try_from(print.width).ok()?,
        u16::try_from(print.height).ok()?,
    );
    for quality in QUALITIES {
        let mut jpeg = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut jpeg, quality);
        if let Err(err) = encoder.encode(&rgb, width, height, jpeg_encoder::ColorType::Rgb) {
            warn!("Could not write a print: {err}");
            return None;
        }
        if jpeg.len() <= MAX_PRINT_BYTES {
            return Some(jpeg);
        }
    }
    None
}

/// Saves `negative` as a PNG into `folder`, named by the local time: its path.
fn save_negative(negative: &Picture, folder: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|err| err.to_string())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H.%M.%S").to_string();
    let path = (0..100)
        .map(|n| match n {
            0 => folder.join(format!("{stamp}.png")),
            n => folder.join(format!("{stamp}_{n}.png")),
        })
        .find(|path| !path.exists())
        .ok_or_else(|| "too many shots in one second".to_string())?;
    image::save_buffer(
        &path,
        &negative.rgb(),
        negative.width,
        negative.height,
        image::ColorType::Rgb8,
    )
    .map_err(|err| err.to_string())?;
    Ok(path)
}

/// The picture of a print, for the UI and the world.
pub(super) fn print_image(print: &Picture) -> Image {
    Image::new(
        bevy::render::render_resource::Extent3d {
            width: print.width,
            height: print.height,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        print.pixels.clone(),
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

/// Sends the shots developed to the server to be printed, and shows each in the viewfinder.
pub fn collect_developed(
    time: Res<Time<Real>>,
    mut darkroom: ResMut<Darkroom>,
    mut viewfinder: ResMut<Viewfinder>,
    mut images: ResMut<Assets<Image>>,
    mut client: Option<ResMut<RenetClient>>,
) {
    if darkroom.developing.is_empty() {
        return;
    }
    let mut developed = Vec::new();
    darkroom
        .developing
        .retain_mut(|task| match check_ready(task) {
            Some(shot) => {
                developed.push(shot);
                false
            }
            None => true,
        });
    let now = time.elapsed_secs();
    for shot in developed {
        match &shot.negative {
            Ok(path) if !darkroom.told_negatives => {
                darkroom.told_negatives = true;
                let folder = path.parent().unwrap_or(path).display().to_string();
                viewfinder.tell(trf("photo.saved", &[("path", &folder)]), now);
            }
            Ok(_) => {}
            Err(err) => warn!("Could not save the negative of a shot: {err}"),
        }
        let Some(jpeg) = shot.jpeg else {
            viewfinder.tell(tr(refusal_key(PrintRefusal::Unreadable)).to_string(), now);
            continue;
        };
        let Exposure {
            film,
            focal,
            eye,
            rotation,
        } = shot.exposure;
        let request = PhotoRequest::Print {
            jpeg,
            film,
            focal,
            eye,
            rotation,
        };
        match (request.encode(), client.as_deref_mut()) {
            (Ok(msg), Some(client)) => {
                client.send_game_message(ClientToServerMessage::Feature(msg))
            }
            (Err(err), _) => error!("{err}"),
            (_, None) => {}
        }
        let picture = images.add(print_image(&shot.print));
        darkroom.awaiting.push_back((picture.clone(), shot.print));
        viewfinder.preview = Some((picture, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::photos::jpeg_size;

    #[test]
    fn a_shot_is_cropped_to_the_frame_and_printed_as_a_jpeg_the_server_takes() {
        // A wide screen, its middle white and its sides black: the frame keeps the middle
        let (width, height) = (320u32, 120u32);
        let frame = frame_rect(Vec2::new(width as f32, height as f32));
        let pixels = (0..width * height)
            .flat_map(|index| {
                let x = (index % width) as f32 + 0.5;
                let c = if x > frame.min.x && x < frame.max.x {
                    230
                } else {
                    0
                };
                [c, c, c, 255]
            })
            .collect();
        let screen = Picture {
            width,
            height,
            pixels,
        };
        let exposure = Exposure {
            film: Film::Colour,
            focal: 35,
            eye: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        };
        let folder = tempfile::tempdir().unwrap();
        let developed = develop_shot(screen, exposure, Some(folder.path().to_path_buf()));
        let jpeg = developed.jpeg.expect("the print is written");
        assert!(jpeg.len() <= MAX_PRINT_BYTES);
        assert_eq!(jpeg_size(&jpeg), Some((PRINT_WIDTH, PRINT_HEIGHT)));
        // no black of the sides came into the print: its middle column is bright at both ends
        let column = |x: u32| {
            let at = ((PRINT_HEIGHT / 2 * PRINT_WIDTH + x) * 4) as usize;
            developed.print.pixels[at]
        };
        assert!(column(2) > 100 && column(PRINT_WIDTH - 3) > 100);
        // the negative is the whole frame, saved
        let negative = developed.negative.expect("the negative is saved");
        let saved = image::open(&negative).unwrap();
        assert_eq!(saved.height(), height);
        assert!((saved.width() as f32 - frame.width()).abs() <= 1.0);
    }
}
