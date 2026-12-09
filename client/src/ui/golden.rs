//! Golden screenshots of the UI. A scene is rendered off screen, with the game's textures and
//! its UI systems, then compared with the image saved for it in `client/tests/golden/`.
//!
//! - On a mismatch, `<name>.actual.png` and `<name>.diff.png` (differing pixels in red) are
//!   written next to the golden.
//! - By default (`GoldenMode::Report`) a mismatch does not fail the test: it is reported on
//!   stderr and in `target/golden-report.tsv`, and a missing golden is written with a warning.
//!   `GOLDEN=strict` fails on both, as before.
//! - `UPDATE_GOLDEN=1 cargo test` rewrites the goldens of the tests it runs.
//! - What is not a difference of pixels (a load that times out, a screenshot never captured)
//!   always fails: it is a bug.
//!
//! Every machine renders with lavapipe, the software Vulkan driver of Mesa, as GPUs sample
//! the pixel art of the icons a bit differently: it is the `vulkan-swrast` package on Arch,
//! `mesa-vulkan-drivers` on Debian and Ubuntu.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bevy::{
    app::SubApps,
    asset::{RenderAssetUsages, UnapprovedPathMode},
    audio::AudioPlugin,
    camera::RenderTarget,
    ecs::system::{IntoSystem, RunSystemOnce},
    gilrs::GilrsPlugin,
    log::LogPlugin,
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
        settings::{InstanceFlags, RenderCreation, WgpuSettings},
        view::screenshot::{Screenshot, ScreenshotCaptured},
        RenderPlugin,
    },
    text::FontSource,
    window::ExitCondition,
    winit::WinitPlugin,
};
use image::{Rgb, RgbImage};
use shared::world::{BlockId, ItemId};
use shared::GameFolderPaths;

use crate::constants::TEXTURE_PATH_BASE;
use crate::state::{PreLoadingCompletion, TexturePath};
use crate::world::{
    chunk_material_plugin, create_all_atlases, setup_materials, AtlasHandles, MaterialResource,
    TextureAnimation,
};

/// The size of the window the goldens are drawn in.
pub const WIDTH: u32 = 1024;
pub const HEIGHT: u32 = 768;

/// A channel may differ by this much, as versions of lavapipe may blend the edges of shapes a bit
/// differently.
const CHANNEL_TOLERANCE: u8 = 16;
/// How many pixels may still differ: far fewer than a cell moved by a single pixel.
const MAX_DIFFERING_PIXELS: usize = 50;
/// The frames that capturing the screen may take.
const MAX_FRAMES: usize = 500;
/// How long loading the textures, the fonts or the images may take, on the wall clock. Not a
/// count of frames: the files load on the IO threads that every app of the test process shares,
/// so a golden that starts beside many others waits for theirs, while its own frames, with
/// nothing to draw, go by in a few milliseconds. The 500 frames of before, some 3.4 s, ran out
/// under the load of the whole suite ("the textures did not load", CI run 47257416156): alone,
/// the textures load in 4 frames and 0.1 s; with 24 goldens at once, in up to 5.3 s.
const LOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// What the waits of the tests are multiplied by: `E2E_TIMEOUT_SCALE`, read once, for a machine
/// busier or slower than usual. 1 when unset, and when not a number above 0.
static TIMEOUT_SCALE: LazyLock<f64> = LazyLock::new(|| {
    let Ok(value) = std::env::var("E2E_TIMEOUT_SCALE") else {
        return 1.0;
    };
    timeout_scale(&value).unwrap_or_else(|| {
        eprintln!("E2E_TIMEOUT_SCALE={value:?} is not a number above 0: the waits are not scaled");
        1.0
    })
});

/// The scale `value` sets, if it is a number above 0.
fn timeout_scale(value: &str) -> Option<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|scale| scale.is_finite() && *scale > 0.0)
}

/// `timeout` multiplied by `E2E_TIMEOUT_SCALE`: what every wait of the goldens and of the e2e
/// tests gives up after. Never for the durations a test plays the game for.
pub fn scaled(timeout: Duration) -> Duration {
    let scale = *TIMEOUT_SCALE;
    if scale == 1.0 {
        return timeout;
    }
    Duration::try_from_secs_f64(timeout.as_secs_f64() * scale).unwrap_or(Duration::MAX)
}

/// Held while a test makes the Vulkan instance of its renderer: a golden (`UiGolden::new`) or a
/// client of the end-to-end tests (`Harness::start`). The Vulkan loader is not safe while two
/// threads make instances at once: one enumerating the instance extensions while another loads
/// a driver crashes the test process (SIGSEGV through a null pointer in `libvulkan`, which killed
/// the client's unit tests in CI with no test named, the goldens running side by side). The game
/// makes one instance per process; the tests, one per app, so they take turns.
pub(crate) static RENDERER_CREATION: Mutex<()> = Mutex::new(());

/// The textures of the pack as the first golden of the test process loaded them, for the goldens
/// after it to add to their apps rather than load the thousand files again, which took most of
/// the time of each. Helps multi-test single-process runs (`cargo test -- golden`, `just
/// test-fast`); `cargo nextest` runs one process per test and always loads once. UI goldens draw
/// with `Camera2d` only (not `ChunkMaterial`), so only block/item atlas textures are cached.
struct PackTextures {
    /// Each image once: an item without a texture of its own shows that of its block.
    images: Vec<Image>,
    /// The block textures, by their place in `images`, and their animations.
    blocks: Vec<(usize, String)>,
    animations: HashMap<String, TextureAnimation>,
    /// The item textures, by their place in `images`.
    items: Vec<(usize, String)>,
}

/// Where the first golden of the process stands with the textures of the pack.
enum PackCache {
    Empty,
    Loading,
    Ready(Arc<PackTextures>),
}

/// Never held while a golden runs frames: a golden that fails runs no destructor (Cranelift does
/// not unwind), and would leave it locked. `PACK_READY` is told once the textures are there.
static PACK: Mutex<PackCache> = Mutex::new(PackCache::Empty);
static PACK_READY: Condvar = Condvar::new();

/// Resets `PackCache::Loading` to `Empty` if the first golden unwinds before calling `share`, so
/// waiting goldens retry at once rather than waiting out `LOAD_TIMEOUT`.
struct PackLoadGuard {
    active: bool,
}

impl Drop for PackLoadGuard {
    fn drop(&mut self) {
        if self.active {
            let mut cache = PACK.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(*cache, PackCache::Loading) {
                *cache = PackCache::Empty;
            }
            PACK_READY.notify_all();
        }
    }
}

impl PackTextures {
    /// The textures of the pack, once the first golden loaded them, which those that start
    /// meanwhile wait for. `None` for the first, which is to load them and `share` them, and for
    /// a golden that waited `LOAD_TIMEOUT` for them: the first failed.
    fn shared() -> (Option<Arc<Self>>, PackLoadGuard) {
        let deadline = Instant::now() + scaled(LOAD_TIMEOUT);
        let mut cache = PACK.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match &*cache {
                PackCache::Ready(textures) => {
                    return (Some(textures.clone()), PackLoadGuard { active: false });
                }
                PackCache::Empty => {
                    *cache = PackCache::Loading;
                    return (None, PackLoadGuard { active: true });
                }
                PackCache::Loading => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return (None, PackLoadGuard { active: false });
                    }
                    cache = PACK_READY
                        .wait_timeout(cache, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
            }
        }
    }

    /// Shares the textures `world` loaded with the goldens that wait for them, and those to come.
    fn share(world: &World) {
        let assets = world.resource::<Assets<Image>>();
        let mut images = Vec::new();
        let mut places = HashMap::new();
        let mut place_all = |handles: &[(Handle<Image>, String)]| {
            handles
                .iter()
                .map(|(handle, name)| {
                    let place = *places.entry(handle.id()).or_insert_with(|| {
                        images.push(assets.get(handle).expect("a loaded texture").clone());
                        images.len() - 1
                    });
                    (place, name.clone())
                })
                .collect()
        };
        let blocks_handles = world.resource::<AtlasHandles<BlockId>>();
        let blocks = place_all(&blocks_handles.handles);
        let items = place_all(&world.resource::<AtlasHandles<ItemId>>().handles);
        let textures = Self {
            images,
            blocks,
            animations: blocks_handles.animations.clone(),
            items,
        };
        *PACK.lock().unwrap_or_else(PoisonError::into_inner) = PackCache::Ready(Arc::new(textures));
        PACK_READY.notify_all();
    }

    /// Adds the textures to `world`, as `setup_materials` would have them loaded.
    fn add_to(&self, world: &mut World) {
        let mut assets = world.resource_mut::<Assets<Image>>();
        let handles: Vec<Handle<Image>> = self
            .images
            .iter()
            .map(|image| assets.add(image.clone()))
            .collect();
        let named = |textures: &[(usize, String)]| {
            textures
                .iter()
                .map(|(place, name)| (handles[*place].clone(), name.clone()))
                .collect()
        };
        let mut blocks = world.resource_mut::<AtlasHandles<BlockId>>();
        blocks.handles = named(&self.blocks);
        blocks.animations = self.animations.clone();
        world.resource_mut::<AtlasHandles<ItemId>>().handles = named(&self.items);
    }
}

/// A headless app holding the game's textures, which renders its UI to an image.
pub struct UiGolden {
    apps: SubApps,
    target: Handle<Image>,
}

impl UiGolden {
    /// An app with the item and block atlases built, and a UI camera rendering to an image of
    /// `WIDTH` by `HEIGHT`.
    pub fn new() -> Self {
        Self::with_size(WIDTH, HEIGHT)
    }

    /// An app with the item and block atlases built, and a UI camera rendering to an image of
    /// `width` by `height`.
    pub fn with_size(width: u32, height: u32) -> Self {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../data");
        let mut app = App::new();
        // The Vulkan instance of the renderer is made while the plugins are added, one test at a
        // time (`RENDERER_CREATION`)
        let creating_the_renderer = RENDERER_CREATION
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        app.add_plugins(
            DefaultPlugins
                .set(ImagePlugin::default_nearest())
                .set(AssetPlugin {
                    file_path: data.to_string_lossy().into_owned(),
                    unapproved_path_mode: UnapprovedPathMode::Allow,
                    // No file watchers for the many golden apps, even in a `dev` build
                    watch_for_changes_override: Some(false),
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                        // The software renderer, lavapipe
                        force_fallback_adapter: true,
                        // The Vulkan validation layer deadlocks the process when it exits
                        // while render threads still run
                        instance_flags: InstanceFlags::empty(),
                        ..default()
                    })),
                    // Every pipeline is ready for the first frame
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                // The test owns the update loop, and needs no sound, gamepad or log
                .disable::<WinitPlugin>()
                .disable::<AudioPlugin>()
                .disable::<GilrsPlugin>()
                .disable::<LogPlugin>(),
        );
        drop(creating_the_renderer);
        app.add_plugins(chunk_material_plugin)
            .insert_resource(MaterialResource::default())
            .insert_resource(AtlasHandles::<BlockId>::default())
            .insert_resource(AtlasHandles::<ItemId>::default())
            .insert_resource(PreLoadingCompletion {
                textures_loaded: false,
            })
            .insert_resource(TexturePath {
                path: TEXTURE_PATH_BASE.to_string(),
            })
            .insert_resource(GameFolderPaths {
                game_folder_path: data.clone(),
                assets_folder_path: data,
            });
        // The letters French needs, as in the game: without them a text takes its é from a font
        // of the system, another one on each machine
        crate::ui::fonts::plugin(&mut app);
        app.finish();
        // The texts are spelt on the test's own thread, never by a thread of another test in
        // another language (`i18n::in_language`)
        crate::i18n::on_the_test_thread(&mut app);
        app.cleanup();

        let mut golden = Self {
            apps: std::mem::take(app.sub_apps_mut()),
            target: Handle::default(),
        };
        let (textures, mut load_guard) = PackTextures::shared();
        match &textures {
            Some(textures) => textures.add_to(golden.world_mut()),
            None => golden.run_system(setup_materials),
        }
        golden.update_until("the textures", |world| {
            world.run_system_once(create_all_atlases).unwrap();
            world.resource::<PreLoadingCompletion>().textures_loaded
        });
        if textures.is_none() {
            PackTextures::share(golden.world_mut());
            load_guard.active = false;
        }
        golden.update_until("the accents font", |world| {
            crate::ui::fonts::accents_registered(world)
        });

        let size = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let mut target = Image::new_fill(
            size,
            TextureDimension::D2,
            &[0, 0, 0, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        target.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
        golden.target = golden
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(target);
        let target = RenderTarget::Image(golden.target.clone().into());
        golden
            .world_mut()
            .spawn((Camera2d, target, IsDefaultUiCamera));
        golden
    }

    pub fn world_mut(&mut self) -> &mut World {
        self.apps.main.world_mut()
    }

    pub fn run_system<M>(&mut self, system: impl IntoSystem<(), (), M>) {
        self.world_mut().run_system_once(system).unwrap();
    }

    fn update(&mut self) {
        self.apps.update();
    }

    /// Runs frames until `loaded`, and fails saying that `what` did not load if it takes longer
    /// than `LOAD_TIMEOUT`, scaled.
    fn update_until(&mut self, what: &str, mut loaded: impl FnMut(&mut World) -> bool) {
        let timeout = scaled(LOAD_TIMEOUT);
        let start = Instant::now();
        while !loaded(self.world_mut()) {
            assert!(
                start.elapsed() < timeout,
                "{what} did not load in {timeout:?}"
            );
            self.update();
        }
    }

    /// Runs `n` frames: one lays the UI out.
    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.update();
        }
    }

    /// Lays the UI out, draws it once its fonts and its images are loaded, and checks it against
    /// the golden `name`.
    pub fn assert_matches(&mut self, name: &str) {
        self.wait_for_fonts();
        self.wait_for_images();
        let shot = self.screenshot();
        assert_image_matches(name, &shot);
    }

    /// Runs frames until the image of every `ImageNode` is loaded, such as the sprites of the
    /// furnace: an image is not drawn before. The atlases, made at runtime, are already there.
    pub fn wait_for_images(&mut self) {
        self.update_until("the images", |world| {
            let mut nodes = world.query::<&ImageNode>();
            let images = world.resource::<Assets<Image>>();
            nodes.iter(world).all(|node| images.contains(&node.image))
        });
    }

    /// Runs frames until the font of every `TextFont` is loaded: a text is not drawn before.
    pub fn wait_for_fonts(&mut self) {
        self.update_until("the fonts", |world| {
            let mut texts = world.query::<&TextFont>();
            let fonts = world.resource::<Assets<Font>>();
            texts.iter(world).all(|text| match &text.font {
                FontSource::Handle(handle) => fonts.contains(handle),
                _ => true,
            })
        });
    }

    /// The image drawn by the next frames.
    fn screenshot(&mut self) -> RgbImage {
        // A first frame lays the UI out, the next ones draw it
        self.update();
        let shot = Arc::new(Mutex::new(None));
        let captured = shot.clone();
        let target = self.target.clone();
        self.world_mut().spawn(Screenshot::image(target)).observe(
            move |screenshot: On<ScreenshotCaptured>| {
                *captured.lock().unwrap() = Some(screenshot.image.clone());
            },
        );
        for _ in 0..MAX_FRAMES {
            self.update();
            if let Some(image) = shot.lock().unwrap().take() {
                return image.try_into_dynamic().unwrap().to_rgb8();
            }
        }
        panic!("the screenshot was never captured");
    }
}

/// What a golden that differs does, read from `GOLDEN`: a report by default, a failure with
/// `GOLDEN=strict`. A golden pins pixels, which a change of the content or of a font moves without
/// any bug: the CI reports them and lets a person look, rather than failing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoldenMode {
    /// A difference writes `.actual.png` and `.diff.png`, warns on stderr and adds a line to
    /// `target/golden-report.tsv`; the test goes on. A missing golden is written, with a warning.
    Report,
    /// A difference, or a missing golden, fails the test.
    Strict,
}

impl GoldenMode {
    /// The mode `GOLDEN` asks for: `strict`, or the report for anything else and when unset.
    pub fn from_env() -> Self {
        Self::parse(std::env::var("GOLDEN").ok().as_deref())
    }

    fn parse(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("strict") => Self::Strict,
            _ => Self::Report,
        }
    }
}

/// Checks `shot` against the golden `name`, and writes the golden when asked to or when it is
/// missing. A difference fails the test with `GOLDEN=strict` only (`GoldenMode`).
pub fn assert_image_matches(name: &str, shot: &RgbImage) {
    let update = std::env::var_os("UPDATE_GOLDEN").is_some_and(|value| value == "1");
    let places = GoldenPlaces {
        dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden"),
        report: Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/golden-report.tsv"),
    };
    if let Err(failure) = check_image(name, shot, GoldenMode::from_env(), update, &places) {
        panic!("{failure}");
    }
}

/// Where the goldens are, and the report of those that differ.
struct GoldenPlaces {
    dir: PathBuf,
    report: PathBuf,
}

impl GoldenPlaces {
    fn path(&self, name: &str, suffix: &str) -> PathBuf {
        self.dir.join(format!("{name}{suffix}.png"))
    }

    /// Adds `name` and its count of differing pixels to the report, made if missing. One write
    /// per line: the goldens of a process run side by side.
    fn report(&self, name: &str, differing: usize) {
        use std::io::Write;
        if let Some(parent) = self.report.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let line = format!("{name}\t{differing}\n");
        let written = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.report)
            .and_then(|mut file| file.write_all(line.as_bytes()));
        if let Err(error) = written {
            eprintln!(
                "golden {name}: could not add to {}: {error}",
                self.report.display()
            );
        }
    }
}

/// What `assert_image_matches` does, with its places and its mode given: `Err` with the message
/// of the failure.
fn check_image(
    name: &str,
    shot: &RgbImage,
    mode: GoldenMode,
    update: bool,
    places: &GoldenPlaces,
) -> Result<(), String> {
    let golden = places.path(name, "");
    if update || !golden.exists() {
        shot.save(&golden).unwrap();
        if update {
            return Ok(());
        }
        let missing = format!(
            "no golden for {name}: wrote {}, check it and commit it",
            golden.display()
        );
        return match mode {
            GoldenMode::Strict => Err(missing),
            GoldenMode::Report => {
                eprintln!("golden {name}: {missing} (report only)");
                Ok(())
            }
        };
    }

    let expected = image::open(&golden).unwrap().to_rgb8();
    let (actual, diff) = (places.path(name, ".actual"), places.path(name, ".diff"));
    let (diff_image, differing, rect) = compare(&expected, shot);
    if differing <= MAX_DIFFERING_PIXELS {
        // Those of an earlier failure
        let _ = std::fs::remove_file(&actual);
        let _ = std::fs::remove_file(&diff);
        return Ok(());
    }
    shot.save(&actual).unwrap();
    diff_image.save(&diff).unwrap();
    match mode {
        GoldenMode::Strict => Err(format!(
            "{name}: {differing} pixels differ in {rect} from {}, see {} and {}",
            golden.display(),
            actual.display(),
            diff.display()
        )),
        GoldenMode::Report => {
            eprintln!(
                "golden {name}: {differing} pixels differ (report only), in {rect}, see {} and {}",
                actual.display(),
                diff.display()
            );
            places.report(name, differing);
            Ok(())
        }
    }
}

/// The pixels of `actual` that differ from `expected`, in red over a faded `actual`, their count,
/// and the rectangle that holds them. Images of different sizes differ everywhere.
fn compare(expected: &RgbImage, actual: &RgbImage) -> (RgbImage, usize, DiffRect) {
    if expected.dimensions() != actual.dimensions() {
        let mut everywhere = DiffRect::default();
        everywhere.add(0, 0);
        everywhere.add(
            actual.width().saturating_sub(1),
            actual.height().saturating_sub(1),
        );
        return (actual.clone(), usize::MAX, everywhere);
    }
    let mut diff = RgbImage::new(actual.width(), actual.height());
    let mut differing = 0;
    let mut rect = DiffRect::default();
    for (x, y, pixel) in actual.enumerate_pixels() {
        let alike = pixel
            .0
            .iter()
            .zip(expected.get_pixel(x, y).0)
            .all(|(a, e)| a.abs_diff(e) <= CHANNEL_TOLERANCE);
        let faded = Rgb(pixel.0.map(|channel| channel / 4));
        diff.put_pixel(x, y, if alike { faded } else { Rgb([255, 0, 0]) });
        if !alike {
            differing += 1;
            rect.add(x, y);
        }
    }
    (diff, differing, rect)
}

/// The smallest rectangle holding the pixels added to it, its ends excluded: empty when none
/// were. Shown as `x 1080..1139, y 12..23 (59×11)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DiffRect {
    x: (u32, u32),
    y: (u32, u32),
}

impl Default for DiffRect {
    fn default() -> Self {
        Self {
            x: (u32::MAX, 0),
            y: (u32::MAX, 0),
        }
    }
}

impl DiffRect {
    fn add(&mut self, x: u32, y: u32) {
        self.x = (self.x.0.min(x), self.x.1.max(x + 1));
        self.y = (self.y.0.min(y), self.y.1.max(y + 1));
    }

    fn is_empty(&self) -> bool {
        self.x.0 >= self.x.1
    }

    /// Its width and height.
    fn size(&self) -> (u32, u32) {
        if self.is_empty() {
            return (0, 0);
        }
        (self.x.1 - self.x.0, self.y.1 - self.y.0)
    }
}

impl std::fmt::Display for DiffRect {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.is_empty() {
            return write!(f, "no rectangle");
        }
        let (width, height) = self.size();
        write!(
            f,
            "x {}..{}, y {}..{} ({width}×{height})",
            self.x.0, self.x.1, self.y.0, self.y.1
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alike_images_differ_in_an_empty_rectangle() {
        let image = RgbImage::from_pixel(8, 6, Rgb([10, 20, 30]));
        let mut close = image.clone();
        close.put_pixel(3, 2, Rgb([10 + CHANNEL_TOLERANCE, 20, 30]));
        let (_, differing, rect) = compare(&image, &close);
        assert_eq!(differing, 0);
        assert!(rect.is_empty());
        assert_eq!(rect.size(), (0, 0));
        assert_eq!(rect.to_string(), "no rectangle");
    }

    #[test]
    fn the_rectangle_holds_every_differing_pixel() {
        let expected = RgbImage::from_pixel(8, 6, Rgb([0, 0, 0]));
        let mut actual = expected.clone();
        for (x, y) in [(2, 4), (5, 1), (3, 3)] {
            actual.put_pixel(x, y, Rgb([255, 255, 255]));
        }
        let (_, differing, rect) = compare(&expected, &actual);
        assert_eq!(differing, 3);
        assert_eq!(rect.size(), (4, 4));
        assert_eq!(rect.to_string(), "x 2..6, y 1..5 (4×4)");

        let mut single = DiffRect::default();
        single.add(7, 0);
        assert_eq!(single.to_string(), "x 7..8, y 0..1 (1×1)");
    }

    #[test]
    fn the_timeout_scale_is_a_number_above_0() {
        assert_eq!(timeout_scale("2"), Some(2.0));
        assert_eq!(timeout_scale(" 1.5 "), Some(1.5));
        assert_eq!(timeout_scale("0.5"), Some(0.5));
        assert_eq!(timeout_scale("1"), Some(1.0));
        for invalid in ["", "fast", "0", "-2", "NaN", "inf", "1,5"] {
            assert_eq!(timeout_scale(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn golden_is_strict_only_when_asked() {
        assert_eq!(GoldenMode::parse(None), GoldenMode::Report);
        assert_eq!(GoldenMode::parse(Some("")), GoldenMode::Report);
        assert_eq!(GoldenMode::parse(Some("report")), GoldenMode::Report);
        assert_eq!(GoldenMode::parse(Some("strict")), GoldenMode::Strict);
        assert_eq!(GoldenMode::parse(Some(" STRICT ")), GoldenMode::Strict);
    }

    #[test]
    fn a_differing_golden_is_reported_and_fails_only_when_strict() {
        let dir = tempfile::tempdir().unwrap();
        let places = GoldenPlaces {
            dir: dir.path().to_path_buf(),
            report: dir.path().join("out/golden-report.tsv"),
        };
        let expected = RgbImage::from_pixel(20, 10, Rgb([0, 0, 0]));
        let mut actual = expected.clone();
        for x in 0..20 {
            for y in 0..4 {
                actual.put_pixel(x, y, Rgb([255, 255, 255]));
            }
        }

        // Missing: written, a failure only when strict
        let missing = check_image("shot", &expected, GoldenMode::Strict, false, &places);
        assert!(missing.unwrap_err().contains("no golden for shot"));
        std::fs::remove_file(places.path("shot", "")).unwrap();
        check_image("shot", &expected, GoldenMode::Report, false, &places).unwrap();
        assert!(places.path("shot", "").exists());

        // Alike: nothing reported
        check_image("shot", &expected, GoldenMode::Report, false, &places).unwrap();
        assert!(!places.report.exists());

        // 80 pixels differ: reported, with the pictures, not failed
        check_image("shot", &actual, GoldenMode::Report, false, &places).unwrap();
        assert!(places.path("shot", ".actual").exists());
        assert!(places.path("shot", ".diff").exists());
        check_image("other", &actual, GoldenMode::Report, true, &places).unwrap();
        check_image("other", &expected, GoldenMode::Report, false, &places).unwrap();
        let report = std::fs::read_to_string(&places.report).unwrap();
        assert_eq!(report, "shot\t80\nother\t80\n");

        // Strict: failed, the golden kept
        let failure = check_image("shot", &actual, GoldenMode::Strict, false, &places);
        assert!(failure.unwrap_err().contains("80 pixels differ"));
        let golden = image::open(places.path("shot", "")).unwrap().to_rgb8();
        assert_eq!(golden, expected);

        // Rewritten when asked, whatever the mode
        check_image("shot", &actual, GoldenMode::Strict, true, &places).unwrap();
        check_image("shot", &actual, GoldenMode::Strict, false, &places).unwrap();
    }

    #[test]
    fn images_of_different_sizes_differ_everywhere() {
        let (_, differing, rect) = compare(&RgbImage::new(4, 4), &RgbImage::new(5, 3));
        assert_eq!(differing, usize::MAX);
        assert_eq!(rect.to_string(), "x 0..5, y 0..3 (5×3)");
    }
}
