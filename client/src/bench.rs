//! The bench (`docs/MINIGAMES.md`, "The bench"): a game of the official network played on this
//! computer, for its author to try. The solo server of the game runs the game's network pack
//! with a hub of its own (`server::bench`), and swaps in each `gameplay.wasm` built again
//! (`just mod-dev <game>`) with the round's state. The client opens it from its menu
//! (`ui::menus::bench`) or from the command line (`--bench <game>`), tells in a toast each mod
//! swapped in and each build that failed, and takes the places the bench hub gives (back to the
//! menu, or another game) instead of following them.
//!
//! The bench plays the worlds of the content's packs too (the Abyss): each opened is a new world
//! of a random seed with the pack's mods last built, its player in Creative at the rim of the
//! pack's place (`server::bench`, `world:<pack>`).

use std::path::{Path, PathBuf};
// the times of files, which are std's type on every target (web_time's on the desktop)
use std::time::SystemTime;
use web_time::Duration;

use bevy::prelude::*;

use crate::i18n::{tr, trf};
use crate::network::session::{end_session, SessionEnd, SessionOrigin};
use crate::network::CachedChatConversation;
use crate::network::TargetServer;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::menus::multi::join_server;
use crate::ui::menus::servers::ServerItem;
use crate::ui::menus::solo::SelectedWorld;
use crate::ui::menus::worlds::start_world;
use crate::ui::menus::MenuState;
use crate::ui::widgets::toast::{show_toast, ToastKind};
use shared::messages::FullChatMessage;
use shared::GameFolderPaths;

/// The start of the host of the places the bench hub gives (`server::bench::BENCH_HOST_PREFIX`),
/// which no server has: [`BENCH_LOBBY`] after it for the way back, a game's id for another game.
pub const BENCH_HOST_PREFIX: &str = "bench-";
/// The place of the way back from a game of the bench: its menu.
pub const BENCH_LOBBY: &str = "lobby";
/// The start of the id of a world of the bench, before the name of a pack of the content
/// (`world:abyss`), as the server knows it (`server::bench::BENCH_WORLD_PREFIX`).
pub const BENCH_WORLD_PREFIX: &str = "world:";
/// The pack of the content's base game, which is no world of the bench.
const BASE_PACK: &str = "rustcraft";
/// The file `just mod-dev` writes beside a pack's mods after each build (`tools/dev/mod-dev.sh`):
/// `ok`, or `failed` and the first error of the compiler.
pub const BUILD_STATUS_FILE: &str = "build-status.txt";
/// How often a game of the bench looks at its pack's build status.
const STATUS_EVERY: Duration = Duration::from_millis(500);
/// The longest error of a build a toast shows, in characters.
const MAX_BUILD_ERROR: usize = 300;

/// The session of the bench the game is in, and its menu: the game it plays. Taken away when the
/// menus go back to the main menu.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct BenchSession {
    pub game: String,
}

/// The bench was entered through its lobby (the network pack [`BENCH_LOBBY`]): the way back from
/// a game leads to the lobby again, not to the bench's menu. Taken away by the menu.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BenchLobby;

/// A game of the bench to open as soon as the menus open: given on the command line
/// (`--bench`), or by a restart or another game asked in the game.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct BenchAutostart(pub String);

/// Where the bench hub sends a player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BenchPlace {
    /// Back to the menu of the bench: the way back to the lobby.
    Back,
    /// Into another game of the bench, by its id.
    Game(String),
}

/// The place of the bench `address` names (`host:port`), none for an address of a server.
pub fn bench_place(address: &str) -> Option<BenchPlace> {
    let host = address.rsplit_once(':').map_or(address, |(host, _)| host);
    let rest = host.strip_prefix(BENCH_HOST_PREFIX)?;
    Some(match rest {
        BENCH_LOBBY => BenchPlace::Back,
        game => BenchPlace::Game(game.to_string()),
    })
}

/// A game the bench can play: a network pack of the data folder, or a world of a pack of the
/// content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchGame {
    /// The pack's name, the game's id on the network; `world:<pack>` for a world.
    pub id: String,
    /// When its `gameplay.wasm` was built, none when it is not.
    pub built: Option<SystemTime>,
}

/// The folder of the network packs of the data folder `assets` (`shared::paths::network_folder`).
pub fn network_folder(assets: &Path) -> PathBuf {
    shared::paths::network_folder(assets)
}

/// The pack of the content whose world the bench entry `id` is, none for a game of the network.
pub fn world_pack(id: &str) -> Option<&str> {
    id.strip_prefix(BENCH_WORLD_PREFIX)
}

/// The pack of the bench entry `id`, as its mods and its builds name it: the pack of a world,
/// or the game.
pub fn pack_name(id: &str) -> &str {
    world_pack(id).unwrap_or(id)
}

/// The folder of the pack of the bench entry `id` in the data folder `assets`: that of its
/// mods' `.wasm` and of their build status.
pub fn pack_folder(assets: &Path, id: &str) -> PathBuf {
    match world_pack(id) {
        Some(pack) => assets.join("content").join(pack),
        None => network_folder(assets).join(id),
    }
}

/// The entry of the bench `name` names on the command line (`--bench`): a world for a pack of
/// the content that no game of the network is named after (`--bench abyss`), else that game.
pub fn bench_id(assets: &Path, name: &str) -> String {
    let world = format!("{BENCH_WORLD_PREFIX}{name}");
    if world_pack(name).is_none()
        && !network_folder(assets).join(name).is_dir()
        && pack_folder(assets, &world).is_dir()
    {
        world
    } else {
        name.to_string()
    }
}

/// When the mods of the bench entry `id` were last built: its newest `.wasm` (a game's
/// `gameplay.wasm`, a world's `gameplay.wasm` or `worldgen.wasm`), none when none is built.
pub fn built_at(assets: &Path, id: &str) -> Option<SystemTime> {
    let folder = pack_folder(assets, id);
    let files: &[&str] = if world_pack(id).is_some() {
        &["gameplay.wasm", "worldgen.wasm"]
    } else {
        &["gameplay.wasm"]
    };
    files
        .iter()
        .filter_map(|file| std::fs::metadata(folder.join(file)).ok()?.modified().ok())
        .max()
}

/// The games of the bench of the data folder `assets`: every network pack with its sources, the
/// lobby first, then the games by id.
pub fn bench_games(assets: &Path) -> Vec<BenchGame> {
    let Ok(entries) = std::fs::read_dir(network_folder(assets)) else {
        return Vec::new();
    };
    let mut games: Vec<BenchGame> = entries
        .filter_map(|entry| bench_entry(assets, entry.ok()?.file_name().to_str()?))
        .collect();
    games.sort_by_key(|game| (game.id != BENCH_LOBBY, game.id.clone()));
    games
}

/// The worlds of the bench of the data folder `assets`: one per pack of the content but the base
/// game's, with its sources, by pack.
pub fn bench_worlds(assets: &Path) -> Vec<BenchGame> {
    let Ok(entries) = std::fs::read_dir(assets.join("content")) else {
        return Vec::new();
    };
    let mut worlds: Vec<BenchGame> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let pack = entry.file_name().to_str()?.to_string();
            if pack == BASE_PACK || !entry.path().is_dir() {
                return None;
            }
            bench_entry(assets, &format!("{BENCH_WORLD_PREFIX}{pack}"))
        })
        .collect();
    worlds.sort_by(|a, b| a.id.cmp(&b.id));
    worlds
}

/// The entry `id` of the bench, if its pack has its sources (`mod/Cargo.toml`): the build of a
/// game whose sources are gone, left in the folder (ignored by git), is no game of the bench.
fn bench_entry(assets: &Path, id: &str) -> Option<BenchGame> {
    let sources = pack_folder(assets, id).join("mod/Cargo.toml").is_file();
    sources.then(|| BenchGame {
        id: id.to_string(),
        built: built_at(assets, id),
    })
}

/// Whether the bench is offered: the data folder is a checkout's, with the sources of a game or
/// of a pack of the content. A release folder has none.
pub fn bench_available(assets: &Path) -> bool {
    !bench_games(assets).is_empty() || !bench_worlds(assets).is_empty()
}

/// The name of the game `id` in the language of the game (`<id>.name`, `bench.world.<pack>` for
/// a world), else its id.
pub fn game_name(id: &str) -> String {
    let key = match world_pack(id) {
        Some(pack) => format!("bench.world.{pack}"),
        None => format!("{id}.name"),
    };
    let name = tr(&key);
    if name == key {
        id.to_string()
    } else {
        name.to_string()
    }
}

/// Opens the game `game` of the bench: a session of a world, whose server is the bench's.
pub fn start_bench(
    game: &str,
    selected: &mut SelectedWorld,
    commands: &mut Commands,
    state: &mut NextState<GameState>,
    menu: &mut NextState<MenuState>,
) {
    if !matches!(state, NextState::Unchanged) {
        return;
    }
    commands.insert_resource(BenchSession {
        game: game.to_string(),
    });
    if game == BENCH_LOBBY {
        commands.insert_resource(BenchLobby);
    }
    start_world(&game_name(game), selected, commands, state, menu);
}

/// Leaves the game for the bench's menu, or for `again`, a game the menus open at once.
pub fn leave_for(
    again: Option<String>,
    origin: &SessionOrigin,
    commands: &mut Commands,
    state: &mut NextState<GameState>,
) {
    if !matches!(state, NextState::Unchanged) {
        return;
    }
    if let Some(game) = again {
        commands.insert_resource(BenchAutostart(game));
    }
    end_session(commands, state, origin, None);
}

/// Takes the place the bench hub gave a player of the bench: its menu, or another game.
pub fn follow_bench_place(
    place: BenchPlace,
    origin: &SessionOrigin,
    commands: &mut Commands,
    state: &mut NextState<GameState>,
) {
    info!("The bench sends the player to {place:?}");
    let again = match place {
        BenchPlace::Back => None,
        BenchPlace::Game(game) => Some(game),
    };
    leave_for(again, origin, commands, state);
}

/// A server to join as soon as the menus first open, given on the command line (`--join`): the
/// bench's dedicated server, for each client of `just bench GAME N`; in a page, any server.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinAtStart(pub std::net::SocketAddr);

/// The official server to join as soon as the menus first open, given on the command line
/// (`--official`): the launcher starts its installation of the official server so.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct JoinOfficialAtStart;

/// The friend to join as soon as the menus first open, given on the command line
/// (`--join-friend`): the launcher's button to join a friend starts the game so. The join is the
/// one of the friends panel (`JoinFriend`): with no account logged in, or a friend that cannot
/// be joined, the menus stay open and a toast says why.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct JoinFriendAtStart {
    pub account: uuid::Uuid,
    /// The friend's name for the toasts, when the launcher gave it (`--join-friend-name`): the
    /// list of friends is not loaded yet when the menus first open.
    pub name: Option<String>,
}

/// Joins the friend asked for on the command line (`JoinFriendAtStart`), once, as the menus
/// first open.
pub fn join_friend_at_start(join: Option<Res<JoinFriendAtStart>>, mut commands: Commands) {
    let Some(join) = join else {
        return;
    };
    commands.remove_resource::<JoinFriendAtStart>();
    let name = join
        .name
        .clone()
        .unwrap_or_else(|| join.account.to_string());
    commands.trigger(crate::friends::join::JoinFriend {
        account: join.account,
        name,
    });
}

/// Opens the game of the bench asked for (`BenchAutostart`), or joins the server asked for
/// (`JoinAtStart`, `JoinOfficialAtStart`), as the menus open, after their first screen was
/// chosen.
#[allow(clippy::too_many_arguments)]
pub fn autostart(
    autostart: Option<Res<BenchAutostart>>,
    (lobby, session, end): (
        Option<Res<BenchLobby>>,
        Option<Res<BenchSession>>,
        Option<Res<SessionEnd>>,
    ),
    (join, official): (Option<Res<JoinAtStart>>, Option<Res<JoinOfficialAtStart>>),
    mut target: ResMut<TargetServer>,
    mut selected: ResMut<SelectedWorld>,
    mut state: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    if official.is_some() {
        commands.remove_resource::<JoinOfficialAtStart>();
        // through the hub, as the official card of Multiplayer does: logged in, or asked to
        commands.trigger(crate::ui::menus::multi::JoinOfficial);
        return;
    }
    if let Some(join) = join {
        commands.remove_resource::<JoinAtStart>();
        // in a page, `--join` is a help for development to any server: named by its address
        let name = if crate::web::IS_WEB {
            join.0.to_string()
        } else {
            tr("bench.title").to_string()
        };
        let server = ServerItem {
            name,
            ip: join.0.to_string(),
        };
        join_server(
            &server,
            join.0,
            &mut target,
            &mut commands,
            &mut state,
            &mut menu,
        );
        return;
    }
    // a game reached through the lobby goes back to it, unless it failed
    let back_to_lobby = lobby.is_some()
        && session.is_some_and(|session| session.game != BENCH_LOBBY)
        && end.is_none_or(|end| end.error.is_none());
    let game = match autostart {
        Some(autostart) => {
            commands.remove_resource::<BenchAutostart>();
            autostart.0.clone()
        }
        None if back_to_lobby => BENCH_LOBBY.to_string(),
        None => return,
    };
    start_bench(&game, &mut selected, &mut commands, &mut state, &mut menu);
}

/// What a line of the server tells of the mod of `game` (of its pack for a world): a toast and
/// its kind, for the lines of the reload (`Mod <pack> reloaded`, `Mod <pack> not reloaded: …`,
/// `Mod <pack>: …`).
pub fn reload_toast(game: &str, line: &FullChatMessage) -> Option<(String, ToastKind)> {
    if line.author != "Server" {
        return None;
    }
    let rest = line
        .content
        .strip_prefix(&format!("Mod {}", pack_name(game)))?;
    let name = game_name(game);
    if rest == " reloaded" {
        return Some((trf("bench.reloaded", &[("game", &name)]), ToastKind::Info));
    }
    let why = rest
        .strip_prefix(" not reloaded: ")
        .or_else(|| rest.strip_prefix(": "))?;
    let why: String = why.chars().take(MAX_BUILD_ERROR).collect();
    Some((
        trf("bench.not_reloaded", &[("game", &name), ("why", &why)]),
        ToastKind::Error,
    ))
}

/// Shows a toast for each line of the server about the mod of the game of the bench, before the
/// chat takes them.
pub fn toast_reloads(
    bench: Res<BenchSession>,
    conversation: Res<CachedChatConversation>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    for entry in &conversation.unread {
        let crate::network::ChatEntry::Said(line) = entry else {
            continue;
        };
        if let Some((text, kind)) = reload_toast(&bench.game, line) {
            show_toast(&mut commands, &text, kind, assets.load(FONT_PATH));
        }
    }
}

/// The error of a build status (`BUILD_STATUS_FILE`), none for a build that went through.
pub fn build_error(status: &str) -> Option<String> {
    let mut lines = status.lines();
    if lines.next()? != "failed" {
        return None;
    }
    let error = lines
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some(error.chars().take(MAX_BUILD_ERROR).collect())
}

/// When the build status of the game was last read, and when it was written then.
#[derive(Default)]
pub struct StatusSeen {
    next: Option<web_time::Instant>,
    written: Option<SystemTime>,
}

/// Shows a toast when a build of the game's mod fails (`just mod-dev`): the mod that runs stays.
/// The status written before the game opened is not told.
pub fn toast_failed_builds(
    bench: Res<BenchSession>,
    paths: Res<GameFolderPaths>,
    assets: Res<AssetServer>,
    mut seen: Local<StatusSeen>,
    mut commands: Commands,
) {
    let now = web_time::Instant::now();
    let first = seen.next.is_none();
    if seen.next.is_some_and(|next| now < next) {
        return;
    }
    seen.next = Some(now + STATUS_EVERY);
    let file = pack_folder(&paths.assets_folder_path, &bench.game).join(BUILD_STATUS_FILE);
    let written = std::fs::metadata(&file)
        .and_then(|meta| meta.modified())
        .ok();
    if written == seen.written {
        return;
    }
    seen.written = written;
    if first {
        return;
    }
    let Some(error) = std::fs::read_to_string(&file)
        .ok()
        .and_then(|status| build_error(&status))
    else {
        return;
    };
    let text = trf(
        "bench.build_failed",
        &[("game", &game_name(&bench.game)), ("error", &error)],
    );
    show_toast(
        &mut commands,
        &text,
        ToastKind::Error,
        assets.load(FONT_PATH),
    );
}

/// Forgets the session of the bench once the menus are back at the main menu.
fn forget_the_bench(mut commands: Commands) {
    commands.remove_resource::<BenchSession>();
    commands.remove_resource::<BenchLobby>();
}

pub fn bench_plugin(app: &mut App) {
    app.add_systems(OnEnter(MenuState::Main), forget_the_bench)
        .add_systems(
            Update,
            (
                toast_reloads.before(crate::ui::hud::chat::display_chat_messages_system),
                toast_failed_builds,
            )
                .run_if(in_state(GameState::Game))
                .run_if(resource_exists::<BenchSession>),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server_line(content: &str) -> FullChatMessage {
        FullChatMessage {
            content: content.to_string(),
            author: "Server".to_string(),
            timestamp: 0,
        }
    }

    /// The friend given on the command line is joined as the friends panel joins one, once:
    /// not again each time the menus open.
    #[test]
    fn the_friend_of_the_command_line_is_joined_once() {
        use crate::friends::join::JoinFriend;
        use bevy::ecs::system::RunSystemOnce;

        #[derive(Resource, Default)]
        struct Joined(Vec<(uuid::Uuid, String)>);

        let mut app = App::new();
        app.init_resource::<Joined>().add_observer(
            |join: On<JoinFriend>, mut joined: ResMut<Joined>| {
                joined.0.push((join.account, join.name.clone()));
            },
        );
        let (named, unnamed) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
        app.insert_resource(JoinFriendAtStart {
            account: named,
            name: Some("Alex".into()),
        });
        for _ in 0..2 {
            app.world_mut()
                .run_system_once(join_friend_at_start)
                .unwrap();
        }
        assert_eq!(app.world().resource::<Joined>().0, [(named, "Alex".into())]);
        assert!(!app.world().contains_resource::<JoinFriendAtStart>());

        // with no name given, the toasts name the friend by its account
        app.insert_resource(JoinFriendAtStart {
            account: unnamed,
            name: None,
        });
        app.world_mut()
            .run_system_once(join_friend_at_start)
            .unwrap();
        let joined = &app.world().resource::<Joined>().0;
        assert_eq!(joined.last(), Some(&(unnamed, unnamed.to_string())));
    }

    #[test]
    fn the_places_of_the_bench_hub_are_told_from_servers() {
        assert_eq!(bench_place("bench-lobby:0"), Some(BenchPlace::Back));
        assert_eq!(
            bench_place("bench-wall:0"),
            Some(BenchPlace::Game("wall".into()))
        );
        assert_eq!(bench_place("play.rustcraft.dev:25001"), None);
        assert_eq!(bench_place("127.0.0.1:8000"), None);
    }

    #[test]
    fn the_lines_of_a_reload_of_the_game_make_toasts() {
        let (_, kind) = reload_toast("replica", &server_line("Mod replica reloaded")).unwrap();
        assert!(matches!(kind, ToastKind::Info));
        let (text, kind) = reload_toast(
            "replica",
            &server_line("Mod replica not reloaded: init failed"),
        )
        .unwrap();
        assert!(matches!(kind, ToastKind::Error));
        assert!(text.contains("init failed"), "{text}");
        assert!(reload_toast("replica", &server_line("Mod wall reloaded")).is_none());
        assert!(reload_toast("replica", &server_line("Mod replicas reloaded")).is_none());
        let mut said = server_line("Mod replica reloaded");
        said.author = "Someone".into();
        assert!(reload_toast("replica", &said).is_none());
    }

    #[test]
    fn a_failed_build_tells_the_first_error() {
        assert_eq!(build_error("ok\n812 ms\n"), None);
        assert_eq!(
            build_error(
                "failed\nerror[E0308]: mismatched types\n  --> gameplay/src/lib.rs:142:18\n"
            )
            .as_deref(),
            Some("error[E0308]: mismatched types --> gameplay/src/lib.rs:142:18")
        );
    }

    #[test]
    fn the_games_of_the_bench_are_the_network_packs_the_lobby_first() {
        let assets = tempfile::tempdir().unwrap();
        let network = network_folder(assets.path());
        for (pack, file) in [
            ("replica", "gameplay.wasm"),
            ("replica", "mod/Cargo.toml"),
            ("wall", "mod/Cargo.toml"),
            ("lobby", "mod/Cargo.toml"),
            ("empty", "README"),
            // the build of a game whose sources are gone
            ("rail", "gameplay.wasm"),
        ] {
            let path = network.join(pack).join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let games = bench_games(assets.path());
        let ids: Vec<&str> = games.iter().map(|game| game.id.as_str()).collect();
        assert_eq!(ids, ["lobby", "replica", "wall"]);
        assert!(games[1].built.is_some());
        assert!(games[2].built.is_none());
        assert!(bench_available(assets.path()));
    }

    #[test]
    fn the_worlds_of_the_bench_are_the_packs_of_the_content_but_the_base_game() {
        let assets = tempfile::tempdir().unwrap();
        for (pack, file) in [
            ("rustcraft", "blocks.ron"),
            ("abyss", "mod/Cargo.toml"),
            ("shaft", "worldgen.wasm"),
            ("shaft", "mod/Cargo.toml"),
            ("plain", "plain.ron"),
            ("gone", "worldgen.wasm"),
        ] {
            let path = assets.path().join("content").join(pack).join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let worlds = bench_worlds(assets.path());
        let ids: Vec<&str> = worlds.iter().map(|world| world.id.as_str()).collect();
        assert_eq!(ids, ["world:abyss", "world:shaft"]);
        assert!(worlds[0].built.is_none());
        assert!(worlds[1].built.is_some());
        // a pack of the content alone offers the bench
        assert!(bench_available(assets.path()));
        assert_eq!(world_pack("world:abyss"), Some("abyss"));
        assert_eq!(pack_name("world:abyss"), "abyss");
        assert_eq!(pack_name("replica"), "replica");
        assert_eq!(
            pack_folder(assets.path(), "world:abyss"),
            assets.path().join("content/abyss")
        );
        assert_eq!(game_name("world:abyss"), "The Abyss");
    }

    #[test]
    fn the_command_line_names_a_world_by_its_pack() {
        let assets = tempfile::tempdir().unwrap();
        for folder in [
            "content/abyss",
            "network/replica",
            "network/both",
            "content/both",
        ] {
            std::fs::create_dir_all(assets.path().join(folder)).unwrap();
        }
        assert_eq!(bench_id(assets.path(), "abyss"), "world:abyss");
        assert_eq!(bench_id(assets.path(), "world:abyss"), "world:abyss");
        assert_eq!(bench_id(assets.path(), "replica"), "replica");
        // a game of the network wins over a pack of the same name
        assert_eq!(bench_id(assets.path(), "both"), "both");
        assert_eq!(bench_id(assets.path(), "none"), "none");
    }

    #[test]
    fn the_lines_of_a_reload_of_a_world_name_its_pack() {
        let (text, kind) = reload_toast("world:abyss", &server_line("Mod abyss reloaded")).unwrap();
        assert!(matches!(kind, ToastKind::Info));
        assert!(text.contains("The Abyss"), "{text}");
    }
}
