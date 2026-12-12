//! Review snapshots: with `RUSTCRAFT_LAUNCHER_SNAPSHOTS=<folder>`, the launcher shows each
//! screen and window in turn, saves a picture of each in that folder, and quits. For a person
//! or an agent to look at the interface (`tools/dev/headless.sh`); no test compares them.

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use super::{dialogs, App, Dialog, Download, Job, Screen};
use crate::install::{Progress, Stage};

pub const VARIABLE: &str = "RUSTCRAFT_LAUNCHER_SNAPSHOTS";

const STEPS: &[&str] = &[
    "play",
    "download",
    "download-elsewhere",
    "installations",
    "edit",
    "versions",
    "news",
    "settings",
    "worlds",
    "crash",
];

pub struct Snapshots {
    folder: PathBuf,
    step: usize,
    since: Instant,
    asked: bool,
    saved: Arc<AtomicBool>,
}

impl Snapshots {
    pub fn from_env() -> Option<Self> {
        let folder = PathBuf::from(std::env::var_os(VARIABLE)?);
        std::fs::create_dir_all(&folder).ok()?;
        Some(Self {
            folder,
            step: 0,
            since: Instant::now(),
            asked: false,
            saved: Arc::new(AtomicBool::new(false)),
        })
    }
}

/// Moves to the next step once the picture of this one is saved.
pub fn run(app: &mut App, ctx: &egui::Context) {
    let Some(mut snapshots) = app.snapshots.take() else {
        return;
    };
    ctx.request_repaint_after(Duration::from_millis(100));
    if snapshots.saved.swap(false, Ordering::Relaxed) {
        snapshots.step += 1;
        snapshots.asked = false;
        snapshots.since = Instant::now();
        app.dialog = None;
        for download in &app.downloads {
            download.progress.cancel.store(true, Ordering::Relaxed);
        }
        let Some(step) = STEPS.get(snapshots.step) else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        enter(app, ctx, step);
    }
    // Time for the pictures, the index and the notes to arrive
    if !snapshots.asked && snapshots.since.elapsed() > Duration::from_secs(4) {
        snapshots.asked = true;
        let path = snapshots.folder.join(format!(
            "{:02}-{}.png",
            snapshots.step, STEPS[snapshots.step]
        ));
        let saved = snapshots.saved.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
            egui::ScreenshotCallback::new(move |image| {
                let [w, h] = image.resolution();
                let saving = image::save_buffer(
                    &path,
                    image.as_raw(),
                    w as u32,
                    h as u32,
                    image::ExtendedColorType::Rgba8,
                );
                if let Err(e) = saving {
                    eprintln!("snapshot {}: {e}", path.display());
                }
                saved.store(true, Ordering::Relaxed);
            }),
        ));
    }
    app.snapshots = Some(snapshots);
}

/// A download that only pretends, at a steady pace from a third of the way: the pictures show a
/// chunk half built whatever the network does.
fn simulate_download(app: &mut App, ctx: &egui::Context, version: &str, installation: &str) {
    const TOTAL: u64 = 212_000_000;
    let progress = Arc::new(Progress::default());
    progress.total.store(TOTAL, Ordering::Relaxed);
    progress.done.store(TOTAL / 3, Ordering::Relaxed);
    progress.set(Stage::Downloading);
    let shared = progress.clone();
    let job = Job::spawn(ctx, move || {
        while !shared.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            let done = shared.done.load(Ordering::Relaxed);
            shared
                .done
                .store((done + 850_000).min(TOTAL - 1), Ordering::Relaxed);
        }
        shared.set(Stage::Cancelled);
        Err("cancelled".to_string())
    });
    app.downloads.push(Download {
        version: version.to_string(),
        installation: Some(installation.to_string()),
        progress,
        job,
        launch: false,
        samples: Default::default(),
    });
}

fn enter(app: &mut App, ctx: &egui::Context, step: &str) {
    let nightly = app
        .index
        .as_ref()
        .and_then(|i| i.latest(crate::index::Channel::Nightly))
        .map(|b| b.version.clone())
        .unwrap_or_default();
    match step {
        "play" => app.screen = Screen::Play,
        "download" => {
            app.screen = Screen::Play;
            app.config.selected = Some("nightly".into());
            simulate_download(app, ctx, &nightly, "nightly");
        }
        // The same download, seen from another screen: the small chunk in the corner
        "download-elsewhere" => {
            app.screen = Screen::Versions;
            app.config.selected = Some("nightly".into());
            simulate_download(app, ctx, &nightly, "nightly");
        }
        "installations" => app.screen = Screen::Installations,
        "edit" => app.dialog = Some(Dialog::Edit(dialogs::Draft::new(app))),
        "versions" => app.screen = Screen::Versions,
        "news" => app.screen = Screen::News,
        "settings" => app.screen = Screen::Settings,
        // Sample worlds and a sample crash, to see the windows
        "worlds" => {
            app.screen = Screen::Play;
            let sample = |name: &str, format| crate::worlds::World {
                name: name.into(),
                path: PathBuf::new(),
                format: Some(format),
                size: 48_000_000,
            };
            app.dialog = Some(Dialog::Worlds(dialogs::WorldsCheck::new(
                "nightly",
                &nightly,
                vec![
                    sample("Home", 8),
                    sample("Abyss run", 8),
                    sample("Creative", 7),
                ],
            )));
        }
        "crash" => {
            app.dialog = Some(Dialog::Crash(dialogs::Crash {
                installation: "nightly".into(),
                version: nightly.clone(),
                exit: crate::launch::Exit {
                    success: false,
                    code: Some(101),
                    log: app.layout.logs().join("nightly-sample.log"),
                    seconds: 720,
                },
                tail: vec![
                    "18:02:13 INFO client::world entering chunk (12, -3, 40)".into(),
                    "18:02:14 WARN client::audio sound not found: space/air_hiss".into(),
                    "thread 'Compute Task Pool (3)' panicked at client/src/world/rendering/meshing.rs:412:17:".into(),
                    "index out of bounds: the len is 4096 but the index is 4096".into(),
                    "18:02:14 ERROR rustcraft the game stopped: exit code 101".into(),
                ],
                previous: Some("0.27.0-nightly.20261210".into()),
            }));
        }
        _ => {}
    }
}
