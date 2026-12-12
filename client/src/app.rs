//! The client app, built in one place for the game and for the end-to-end tests.

use bevy::app::{TaskPoolOptions, TaskPoolThreadAssignmentPolicy};
use bevy::prelude::*;
use shared::GameFolderPaths;

use crate::account::{account_plugin, Account, ExplicitPlayerName, HubUrl};
use crate::audio::{self, settings::load_audio_settings};
use crate::camera::load_view_settings;
use crate::game;
use crate::input::keyboard::get_bindings;
use crate::network;
use crate::player::skin::ChosenSkin;
use crate::state::{GameState, PlayerNameSupplied, TexturePath};
use crate::ui::menus::player_name::{load_player_name, AskPlayerName, DEFAULT_PLAYER_NAME};
use crate::ui::menus::{self, solo::SelectedWorld};
use crate::ui::quit::quit_plugin;
use crate::ui::rebuild::rebuild_plugin;
use crate::ui::settings::load_interface_settings;
use crate::ui::widgets::widgets_plugin;
use crate::world::load_video_settings;
use crate::world::ClientWorldMap;

/// How much the threads of the async compute pool give way to the others (their nice value on
/// Linux): the meshing of a flight keeps them all busy, and the main thread and the render
/// thread, which make each frame, are to run first when they are ready.
#[cfg(target_os = "linux")]
const ASYNC_COMPUTE_NICE: i32 = 4;

/// The threads of the task pools. The chunks are meshed on the async compute pool, which
/// also compiles the pipelines in the background: Bevy gives it at most 4 threads, where
/// meshing the chunks of a world that opens keeps many more busy. Its threads give way to the
/// frame's (`ASYNC_COMPUTE_NICE`).
pub fn task_pool_plugin() -> TaskPoolPlugin {
    let mut options = TaskPoolOptions::default();
    options.async_compute = TaskPoolThreadAssignmentPolicy {
        max_threads: 8,
        percent: 0.25,
        on_thread_spawn: lower_priority(),
        ..options.async_compute
    };
    TaskPoolPlugin {
        task_pool_options: options,
    }
}

/// What each thread of the async compute pool runs as it starts: on Linux, it lowers its own
/// priority to `ASYNC_COMPUTE_NICE`. Not in the tests, which wait for the meshes and have no
/// frame to give way to.
fn lower_priority() -> Option<std::sync::Arc<dyn Fn() + Send + Sync + 'static>> {
    #[cfg(target_os = "linux")]
    if !cfg!(test) {
        return Some(std::sync::Arc::new(|| {
            // this thread only: on Linux, a thread is a process of its own to setpriority
            let thread = rustix::thread::gettid();
            if let Err(err) = rustix::process::setpriority_process(Some(thread), ASYNC_COMPUTE_NICE)
            {
                debug!("Could not lower the priority of a meshing thread: {err}");
            }
        }));
    }
    None
}

/// What distinguishes one run of the client from another.
pub struct ClientSettings {
    pub game_folder_paths: GameFolderPaths,
    pub texture_path: String,
    /// Overrides the saved name; with neither, the main menu asks for one.
    pub player_name: Option<String>,
    /// The hub accounts are made on and logged in to.
    pub hub: String,
}

/// Adds the game to an app that already has the engine plugins: the netcode, the resources, and
/// the plugins of the widgets, the menus, the game and the sounds.
pub fn add_client(app: &mut App, settings: ClientSettings) {
    let ClientSettings {
        game_folder_paths,
        texture_path,
        player_name,
        hub,
    } = settings;
    let account = Account::load(&game_folder_paths);
    // The name given on the command line, then the account's, then the saved one
    let explicit_name = player_name.is_some();
    let mut account_id = None;
    let supplied = match player_name {
        Some(name) => Some(name),
        None => match account.profile() {
            Some((name, id)) => {
                account_id = Some(id);
                Some(name)
            }
            None => load_player_name(&game_folder_paths),
        },
    };
    if explicit_name {
        app.insert_resource(ExplicitPlayerName);
    }
    let player_name = match supplied {
        Some(name) => name,
        None => {
            app.insert_resource(AskPlayerName);
            DEFAULT_PLAYER_NAME.to_string()
        }
    };
    network::add_base_netcode(app);
    let (render_distance, clouds, biome_blend, graphics) = load_video_settings(&game_folder_paths);
    let interface = load_interface_settings(&game_folder_paths);
    crate::i18n::load(&game_folder_paths.assets_folder_path);
    // the tests' assets folder may be a copy without the guides: they read the source tree's
    if !cfg!(test) {
        codex::set_data_dir(game_folder_paths.assets_folder_path.clone());
    }
    crate::ui::theme::load(&game_folder_paths.assets_folder_path);
    crate::i18n::set_language(interface.language());
    crate::input::key_names::load(&game_folder_paths);
    app.insert_resource(get_bindings(&game_folder_paths))
        .insert_resource(load_audio_settings(&game_folder_paths))
        .insert_resource(interface)
        .insert_resource(load_view_settings(&game_folder_paths))
        .insert_resource(ChosenSkin::load(&game_folder_paths))
        // What the player chose, and what is drawn: the same until the target frame rate lowers
        // what is drawn (`adaptive_quality`)
        .insert_resource(crate::world::VideoCeiling::new(
            graphics,
            render_distance,
            clouds,
        ))
        .insert_resource(render_distance)
        .insert_resource(clouds)
        .insert_resource(biome_blend)
        .insert_resource(graphics)
        .insert_resource(SelectedWorld::default())
        .insert_resource(ClientWorldMap { ..default() })
        .insert_resource(TexturePath { path: texture_path })
        .insert_resource(game_folder_paths)
        .insert_resource(PlayerNameSupplied {
            name: player_name,
            account_id,
        })
        .insert_resource(account)
        .insert_resource(HubUrl(hub))
        // The game starts in the default state, the menu
        .init_state::<GameState>()
        .add_plugins((
            widgets_plugin,
            menus::menu_plugin,
            game::game_plugin,
            audio::audio_plugin,
            quit_plugin,
            account_plugin,
            crate::cloud::cloud_plugin,
            rebuild_plugin,
            crate::perf_report::plugin,
            crate::friends::plugin,
        ));
    run_serial_schedules_on_one_thread(app);
}

/// Runs `First`, `PreUpdate`, `Update` and `Last` on the main thread, one system after another.
/// Their systems are short and mostly chained or ordered one after the other: the multi-threaded
/// executor spent more time handing each one to a thread, and waking the threads, than it won
/// running a few side by side. `PostUpdate` keeps it, where the layout of the UI, the transforms,
/// the visibility and the animations are long enough to overlap.
fn run_serial_schedules_on_one_thread(app: &mut App) {
    use bevy::ecs::schedule::{InternedScheduleLabel, ScheduleLabel, SingleThreadedExecutor};
    let labels: [InternedScheduleLabel; 4] = [
        First.intern(),
        PreUpdate.intern(),
        Update.intern(),
        Last.intern(),
    ];
    for label in labels {
        app.edit_schedule(label, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }
}
