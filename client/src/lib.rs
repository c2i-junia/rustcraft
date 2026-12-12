//! The game's client: menus, rendering, inputs, and the prediction of the local player. A library,
//! which the game's binary (`crates/game`) runs with the server it embeds for solo worlds
//! (`local_server`), so that the client does not depend on the `server` crate.

// Reading the `RenderDevice` resource overflows the default limit of the trait solver (benches)
#![recursion_limit = "256"]
mod account;
mod app;
mod audio;
mod bench;
#[cfg(feature = "brp")]
mod brp;
mod camera;
mod cloud;
mod constants;
mod dropped_items;
#[cfg(test)]
mod e2e;
pub mod features;
#[cfg(feature = "dev")]
mod file_watch;
mod frame_work;
mod friends;
mod game;
#[cfg(feature = "hot")]
mod hot;
mod i18n;
mod input;
mod lifecycle;
pub mod local_server;
mod mob;
mod network;
mod perf_probe;
mod perf_report;
mod photo;
pub mod platform;
mod player;
mod portal;
pub mod render_layers;
mod replay;
mod scenery;
mod shader_assets;
mod spells;
mod state;
mod storage;
mod ui;
mod vehicles;
pub mod web;
mod window_icon;
mod world;
mod world_edit;

pub use perf_report::info::{set_build, set_release};

use app::ClientSettings;
use bevy::{
    app::PluginGroupBuilder,
    audio::{AudioPlugin, GlobalVolume, Volume},
    log::{LogPlugin, DEFAULT_FILTER},
    prelude::*,
    render::{
        settings::{RenderCreation, WgpuFeatures, WgpuSettings},
        RenderPlugin,
    },
    window::PresentMode,
};
#[cfg(debug_assertions)]
use bevy_inspector_egui::{
    bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass},
    DefaultInspectorConfigPlugin,
};
use clap::Parser;
use constants::{TEXTURE_PATH_BASE, TEXTURE_PATH_CUSTOM};
use rustcraft_protocol::{check_hub_url, DEFAULT_HUB};
use shared::get_game_folder_paths;
use std::path::{Path, PathBuf};
#[cfg(debug_assertions)]
use ui::hud::debug::{debug_overlay_shown, inspector::inspector_ui};
use ui::menus;

#[derive(Parser, Debug)]
#[command(version = perf_report::info::version(), about, long_about = None)]
struct Args {
    /// Flag to use custom textures
    #[arg(long, help = "Use custom textures instead of base textures")]
    use_custom_textures: bool,

    /// The game folder to use instead of the default one: several clients on one machine each
    /// need their own, as `just client 1` and `just client 2` have
    #[arg(short, long)]
    game_folder_path: Option<String>,

    #[arg(
        short,
        long,
        help = "Allows overriding of the asset folder path, defaults to the data folder shipped with the game"
    )]
    assets_folder_path: Option<String>,

    #[arg(
        short,
        long,
        help = "Player name for this run, instead of the account's, to test servers of your own without one"
    )]
    player_name: Option<String>,

    #[arg(
        long,
        default_value = DEFAULT_HUB,
        value_parser = check_hub_url,
        help = "The hub that accounts are made on and logged in to: https://, or http:// on this computer only"
    )]
    hub: String,

    #[arg(
        long,
        value_name = "GAME",
        help = "Opens a game of the official network on the bench, without the hub: the network pack GAME (games/GAME, data/network/GAME in a release), whose mod is swapped in at each build (docs/MINIGAMES.md, \"The bench\"); or, for a pack of the content (abyss), a new world of it, in Creative at the rim of its place"
    )]
    bench: Option<String>,

    #[arg(
        long,
        value_name = "ADDRESS",
        conflicts_with = "bench",
        help = "Joins the server at ADDRESS (ip:port) at once, as `just bench GAME N` does for each of its clients"
    )]
    join: Option<std::net::SocketAddr>,

    #[arg(
        long,
        conflicts_with_all = ["bench", "join"],
        help = "Joins the official server at once, with the account logged in, as the launcher's installation of the official server does"
    )]
    official: bool,

    #[arg(
        long,
        value_name = "ACCOUNT",
        conflicts_with_all = ["bench", "join", "official"],
        help = "Joins the friend whose account id is ACCOUNT at once, as the Join button of the friends panel does, with the account logged in: the launcher's button to join a friend starts the game so"
    )]
    join_friend: Option<uuid::Uuid>,

    #[arg(
        long,
        value_name = "NAME",
        requires = "join_friend",
        help = "The name of the friend of --join-friend, for the messages of the join (its account id when not given)"
    )]
    join_friend_name: Option<String>,

    #[arg(
        long,
        help = "Plays with the fingers whatever is used: the touch controls show at once and stay, even after a key or a click"
    )]
    touch: bool,
}

/// Runs the game, with the arguments of the command line. The game's binary installs the local
/// server first (`local_server::install`).
pub fn run() {
    // Under `cargo run`, Bevy's base path is the folder of the package run (`CARGO_MANIFEST_DIR`,
    // read when the game starts): that of the game's binary, where it was the client's. The
    // client's, for the watcher of its shaders (`shader_assets::watched_path`).
    if std::env::var_os("CARGO_MANIFEST_DIR").is_some()
        && std::env::var_os("BEVY_ASSET_ROOT").is_none()
    {
        // at the start, before any other thread of the game
        std::env::set_var("BEVY_ASSET_ROOT", env!("CARGO_MANIFEST_DIR"));
    }
    // a page has no command line: its arguments come after the `#` of its address
    #[cfg(target_arch = "wasm32")]
    let args = Args::parse_from(web::args());
    // An app has no command line: those of a development launch come in `RUSTCRAFT_ARGS`
    // (`crates/android`)
    #[cfg(target_os = "android")]
    let args = {
        let line = std::env::var("RUSTCRAFT_ARGS").unwrap_or_default();
        Args::parse_from(std::iter::once("rustcraft").chain(line.split_whitespace()))
    };
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let args = Args::parse();
    let texture_path = if args.use_custom_textures {
        TEXTURE_PATH_CUSTOM
    } else {
        TEXTURE_PATH_BASE
    };
    let explicit_assets_folder = args.assets_folder_path.is_some();
    let mut game_folder_paths =
        get_game_folder_paths(args.game_folder_path, args.assets_folder_path);
    if web::IS_WEB {
        // a page reads its assets from the asset pack, and keeps its files in its storage
        game_folder_paths.assets_folder_path = web::assets_folder();
        game_folder_paths.game_folder_path = web::game_folder();
    } else if !explicit_assets_folder {
        if let Some(folder) = bundled_assets_folder(&shader_assets::asset_base_path()) {
            game_folder_paths.assets_folder_path = folder;
        }
    }

    // Bevy makes the span of a system when the system is added: the report's timing of the
    // systems (`perf_report::systems`), which telemetry sends too, is decided before any plugin
    let video = world::rendering::render_distance::load_video_settings(&game_folder_paths).3;
    let report_on = video.perf_report || video.telemetry;
    let spans_wanted = report_on || perf_report::forced() || perf_probe::enabled();
    perf_report::systems::want_spans(spans_wanted);

    // The noises of the terrain measure their spread once per process, about 70 ms the first
    // entry into a world would wait for in a frame: measured here, on a thread of their own
    // (a page has no thread: there the first entry measures them)
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(|| drop(shared::world::TerrainNoises::new(0)));

    let mut app = App::new();
    let mut plugins = engine_plugins(spans_wanted);
    if perf_probe::enabled() {
        let mut window = Window {
            title: "Rustcraft".to_string(),
            name: Some(window_icon::APP_ID.to_string()),
            ..default()
        };
        perf_probe::window(&mut window);
        plugins = plugins.set(WindowPlugin {
            primary_window: Some(window),
            close_when_requested: false,
            ..default()
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        // in a page, a pipeline the browser refuses is logged and left out (Bevy logs each
        // error it catches), not the end of the game
        app.insert_resource(bevy::render::error_handler::RenderErrorHandler(
            |_, _, _| bevy::render::error_handler::RenderErrorPolicy::Ignore,
        ));
        // before the `AssetPlugin`
        web::register_pack_source(&mut app);
    }
    // Android: the assets come from the data folder, as on the desktop (`crates/android` writes
    // it out of the APK), not from the APK's assets, which Bevy reads there by default
    #[cfg(target_os = "android")]
    app.register_asset_source(
        bevy::asset::io::AssetSourceId::Default,
        bevy::asset::io::AssetSourceBuilder::new(|| {
            Box::new(bevy::asset::io::file::FileAssetReader::new(data_folder(
                &shader_assets::asset_base_path(),
            )))
        }),
    );
    app.add_plugins(plugins);
    set_mesh_slabs(&mut app);
    app.add_plugins(window_icon::plugin);

    // Logging is set up by the engine plugins above, so these lines come after them
    info!("Using {texture_path} for textures");
    info!(
        "Starting application with game folder: {}",
        game_folder_paths.game_folder_path.display()
    );
    info!(
        "Reading the assets from: {}",
        game_folder_paths.assets_folder_path.display()
    );

    let content_folder = shared::content::folder(&game_folder_paths.assets_folder_path);
    match shared::content::start(&content_folder) {
        Ok(folder) => info!("Reading the content files of {}", folder.display()),
        Err(err) => {
            error!("The content files cannot be read: {err}");
            return;
        }
    }

    // `--bench abyss` names the world of the pack
    let bench =
        (args.bench).map(|name| bench::bench_id(&game_folder_paths.assets_folder_path, &name));

    #[cfg(debug_assertions)]
    add_debug_inspector(&mut app);
    app::add_client(
        &mut app,
        ClientSettings {
            game_folder_paths,
            texture_path: texture_path.to_string(),
            player_name: args.player_name,
            hub: args.hub,
        },
    );
    if let Some(game) = bench {
        app.insert_resource(bench::BenchAutostart(game));
    }
    if let Some(address) = args.join {
        app.insert_resource(bench::JoinAtStart(address));
    }
    if args.official {
        app.insert_resource(bench::JoinOfficialAtStart);
    }
    if let Some(account) = args.join_friend {
        app.insert_resource(bench::JoinFriendAtStart {
            account,
            name: args.join_friend_name,
        });
    }
    if args.touch {
        input::touch::force_touch(&mut app);
    }
    #[cfg(feature = "dev")]
    app.add_plugins((i18n::watch::watch_plugin, ui::theme::watch::watch_plugin));
    #[cfg(feature = "hot")]
    app.add_plugins(hot::hot_plugin);
    #[cfg(feature = "brp")]
    app.add_plugins(brp::brp_plugin);
    if perf_probe::enabled() {
        perf_probe::plugin(&mut app);
    }
    #[cfg(target_arch = "wasm32")]
    app.add_plugins(web::plugin);
    app.run();
}

/// The layers of the log: the lines the performance report keeps (`perf_report::log`), and
/// with `hot` the systems a hot patch reached.
fn log_layers(app: &mut App) -> Option<bevy::log::BoxedLayer> {
    #[allow(unused_mut)]
    let mut layers = vec![perf_report::log::layer()];
    #[cfg(feature = "hot")]
    layers.extend(hot::patched_systems_layer(app));
    let _ = app;
    // the timing of the systems outermost: the spans it refuses are refused by all
    Some(Box::new(bevy::log::tracing_subscriber::Layer::and_then(
        layers,
        perf_report::systems::SystemTimes,
    )))
}

/// The log's filter. With the systems timed (`perf_report::systems`), the spans Bevy makes for
/// them pass it whatever the level: the filter stands above every layer of the log, and a
/// `RUST_LOG` that lowers Bevy's level under info, as `...,warn` or `bevy=warn` do (`just client`),
/// left every system out of the performance report, which timed only the spans of our crates.
/// `RUST_LOG` is added after: only a directive for that very target would undo it.
fn log_filter(spans_wanted: bool) -> String {
    let mut filter = format!("{DEFAULT_FILTER},bevy_input_focus::tab_navigation=error");
    if spans_wanted {
        filter += ",bevy_ecs::system::function_system=info,wgpu_core=info,wgpu_hal=info";
    }
    filter
}

/// The folder of the assets shipped with the game, relative to Bevy's base path `base_path`:
/// `data/` next to `bin/` in a release, the source tree's assets (`shared::paths::source_assets`)
/// at the root of the repository under `cargo run`. A release has no `assets/` beside `bin/`.
fn data_folder(base_path: &Path) -> &'static str {
    const RELEASE: &str = "../data";
    const SOURCE_TREE: &str = "../assets";
    if base_path.join(SOURCE_TREE).is_dir() {
        SOURCE_TREE
    } else {
        RELEASE
    }
}

/// The assets shipped with the game, when they are there. The textures are then read from
/// the folder Bevy loads the fonts and the sounds from, wherever the game was unpacked.
fn bundled_assets_folder(base_path: &Path) -> Option<PathBuf> {
    let folder = base_path.join(data_folder(base_path));
    folder.is_dir().then_some(folder)
}

/// Bevy's default plugins, set up for a pixel-art game in a native window.
fn engine_plugins(spans_wanted: bool) -> PluginGroupBuilder {
    let plugins = DefaultPlugins
        .set(app::task_pool_plugin())
        // Ensures that pixel-art textures will remain pixelated, and not become a blurry mess
        .set(ImagePlugin::default_nearest())
        // `RUSTCRAFT_SILENT` (set by `tools/dev/headless.sh`) plays the sounds without anything
        // reaching the speakers: a game run with no window stays unheard
        .set(AudioPlugin {
            global_volume: if std::env::var_os("RUSTCRAFT_SILENT").is_some() {
                GlobalVolume::new(Volume::SILENT)
            } else {
                GlobalVolume::default()
            },
            ..default()
        })
        .set(RenderPlugin {
            render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                // Drawing wireframes, for the block debug mode. Native only: it does not
                // exist in WebGL or WebGPU.
                // Many phone GPUs (Mali, PowerVR) lack it: asked for, the game would not start
                // there. Bevy still turns it on where the adapter has it.
                features: if cfg!(target_os = "android") {
                    WgpuFeatures::empty()
                } else {
                    WgpuFeatures::POLYGON_MODE_LINE
                },
                ..default()
            })),
            ..default()
        })
        .set(AssetPlugin {
            file_path: data_folder(&shader_assets::asset_base_path()).to_string(),
            // The textures are loaded by absolute path from the assets folder, which the
            // command line can place anywhere: paths outside `file_path` must be allowed.
            unapproved_path_mode: bevy::asset::UnapprovedPathMode::Allow,
            // no `.meta` files in a page's asset pack (`web::PackAssetReader`)
            #[cfg(target_arch = "wasm32")]
            meta_check: bevy::asset::AssetMetaCheck::Never,
            ..default()
        })
        .set(LogPlugin {
            // The warnings come from screens without tab groups, see the redesign lots
            filter: log_filter(spans_wanted),
            // the lines the performance report keeps, and the systems a hot patch reached, to
            // warn of those it could not
            custom_layer: log_layers,
            ..default()
        })
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: "Rustcraft".to_string(),
                name: Some(window_icon::APP_ID.to_string()),
                present_mode: PresentMode::AutoVsync,
                // in a page: its canvas, the size of the page, and the keys and the clicks for
                // the game, not for the browser's shortcuts and menus
                #[cfg(target_arch = "wasm32")]
                canvas: Some("#rustcraft".to_string()),
                #[cfg(target_arch = "wasm32")]
                fit_canvas_to_parent: true,
                #[cfg(target_arch = "wasm32")]
                prevent_default_event_handling: true,
                ..default()
            }),
            // the close button asks to quit: a world being played is saved first
            close_when_requested: false,
            ..default()
        });
    // a page's panic hook is the page's own, which shows the panic over it (`crates/web`):
    // Bevy's would replace it
    #[cfg(target_arch = "wasm32")]
    let plugins = plugins.disable::<bevy::app::PanicHandlerPlugin>();
    plugins
}

/// How large the GPU buffers Bevy packs the meshes into (its slabs) are: 32 MiB each, from the
/// start and for good. Bevy's slabs start at 1 MiB and grow by half each time they are full,
/// up to 512 MiB, and each growth copies the whole slab into a new buffer: in a flight at a
/// large render distance, the frames that grew the slab of the chunks' vertices took up to
/// 41 ms. A full slab of 32 MiB is left as it is and another is made beside it. A group's mesh
/// is far smaller (tens of KiB), and a mesh as large as a slab gets one of its own.
const MESH_SLAB_SIZE: u64 = 32 << 20;

/// Sets the size of the slabs of the meshes (`MESH_SLAB_SIZE`), once the render plugins are
/// added, before the allocator is made from it (`MeshAllocatorPlugin::finish`).
fn set_mesh_slabs(app: &mut App) {
    use bevy::render::{
        mesh::allocator::MeshAllocatorSettings, slab_allocator::SlabAllocatorSettings, RenderApp,
    };
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app.insert_resource(MeshAllocatorSettings {
        slab_allocator_settings: SlabAllocatorSettings {
            min_slab_size: MESH_SLAB_SIZE,
            max_slab_size: MESH_SLAB_SIZE,
            ..default()
        },
        ..default()
    });
}

/// The egui window listing the entities and the resources of the app. It follows the debug
/// overlay (F3) and is left out of release builds.
#[cfg(debug_assertions)]
fn add_debug_inspector(app: &mut App) {
    // The menu and game cameras carry `PrimaryEguiContext` themselves: the automatic context
    // would stay on the first camera ever created, which is the menu one.
    app.insert_resource(EguiGlobalSettings {
        auto_create_primary_context: false,
        ..default()
    })
    .add_plugins(EguiPlugin::default())
    .add_plugins(DefaultInspectorConfigPlugin)
    .add_systems(
        EguiPrimaryContextPass,
        inspector_ui.run_if(debug_overlay_shown),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_official_server_is_joined_alone_never_with_another_start() {
        let parse = |args: &[&str]| {
            Args::try_parse_from(std::iter::once("rustcraft").chain(args.iter().copied()))
        };
        assert!(parse(&["--official"]).unwrap().official);
        assert!(parse(&["--official", "--join", "127.0.0.1:8000"]).is_err());
        assert!(parse(&["--official", "--bench", "arena"]).is_err());
    }

    #[test]
    fn a_friend_is_joined_by_account_id_alone_never_with_another_start() {
        let parse = |args: &[&str]| {
            Args::try_parse_from(std::iter::once("rustcraft").chain(args.iter().copied()))
        };
        let account = uuid::Uuid::new_v4().to_string();
        let args = parse(&["--join-friend", &account]).unwrap();
        assert_eq!(
            args.join_friend.map(|id| id.to_string()),
            Some(account.clone())
        );
        assert_eq!(args.join_friend_name, None);
        let named = parse(&["--join-friend", &account, "--join-friend-name", "Alex"]).unwrap();
        assert_eq!(named.join_friend_name.as_deref(), Some("Alex"));
        // a name alone, or an id that is not one, joins nobody
        assert!(parse(&["--join-friend-name", "Alex"]).is_err());
        assert!(parse(&["--join-friend", "not-an-account"]).is_err());
        for other in [
            &["--official"][..],
            &["--join", "127.0.0.1:8000"],
            &["--bench", "arena"],
        ] {
            let mut args = vec!["--join-friend", account.as_str()];
            args.extend_from_slice(other);
            assert!(parse(&args).is_err(), "--join-friend with {other:?}");
        }
    }

    #[test]
    fn the_data_folder_next_to_the_binaries_is_used() {
        let release = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(release.path().join("bin")).unwrap();
        std::fs::create_dir_all(release.path().join("data")).unwrap();

        let folder = bundled_assets_folder(&release.path().join("bin")).unwrap();
        assert_eq!(
            folder.canonicalize().unwrap(),
            release.path().join("data").canonicalize().unwrap()
        );
    }

    #[test]
    fn the_assets_of_a_source_tree_are_used_under_cargo_run() {
        let tree = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tree.path().join("client")).unwrap();
        std::fs::create_dir_all(tree.path().join("assets")).unwrap();

        let folder = bundled_assets_folder(&tree.path().join("client")).unwrap();
        assert_eq!(
            folder.canonicalize().unwrap(),
            tree.path().join("assets").canonicalize().unwrap()
        );
    }

    #[test]
    fn without_a_data_folder_nothing_is_bundled() {
        let release = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(release.path().join("bin")).unwrap();

        assert_eq!(bundled_assets_folder(&release.path().join("bin")), None);
    }

    /// A `RUST_LOG` that lowers Bevy's level under info leaves the spans of the systems to the
    /// report, as LogPlugin builds its filter: our filter, then the variable's directives.
    #[test]
    fn the_spans_of_the_systems_pass_a_log_filter_that_lowers_bevy() {
        use bevy::log::tracing;
        use bevy::log::tracing_subscriber::{layer::SubscriberExt, EnvFilter, Registry};
        for (rust_log, wanted, made) in [
            ("client=debug,server=debug,shared=debug,warn", true, true),
            ("info,bevy=warn", true, true),
            ("", true, true),
            ("client=debug,warn", false, false),
        ] {
            let mut filter =
                EnvFilter::builder().parse_lossy(format!("info,{}", log_filter(wanted)));
            for directive in rust_log.split(',').filter(|d| !d.is_empty()) {
                filter = filter.add_directive(directive.parse().unwrap());
            }
            let subscriber = Registry::default()
                .with(perf_report::systems::SystemTimes)
                .with(filter);
            tracing::subscriber::with_default(subscriber, || {
                perf_report::systems::want_spans(true);
                let span = tracing::info_span!(
                    target: "bevy_ecs::system::function_system",
                    "system",
                    name = "a_system"
                );
                assert_eq!(!span.is_disabled(), made, "RUST_LOG={rust_log:?}");
            });
        }
    }
}
