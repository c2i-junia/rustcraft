//! The Bench screen (`crate::bench`): in a category each, the games of the official network this
//! computer can play and the worlds of the packs of the content, each a button that opens it. A
//! game or a world whose mods are not built is built first (`tools/dev/build-mods.sh --dev`), in a
//! thread, then opened.

use std::path::Path;
use std::thread::JoinHandle;
// compared with the times of files, which are std's type on every target
use std::time::SystemTime;

use bevy::{
    input_focus::{tab_navigation::TabGroup, AutoFocus},
    prelude::*,
    ui_widgets::{observe, Activate},
};
use shared::GameFolderPaths;

use super::background::menu_background;
use super::{text, MenuState};
use crate::bench::{
    bench_games, bench_worlds, built_at, game_name, pack_name, start_bench, BenchGame, BenchSession,
};
use crate::i18n::{tr, trf};
use crate::network::session::SessionEnd;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::menus::solo::SelectedWorld;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::ArrowNav;
use crate::ui::widgets::hints::HINT_BAR_HEIGHT;
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// The title of the screen.
pub const BENCH_TITLE: &str = "bench.title";

/// The button of a game of the bench, by its id.
#[derive(Component, Clone, Debug)]
pub struct BenchGameButton(pub String);

/// The build of a game's mod the screen started, which opens the game once it went through.
#[derive(Resource)]
pub struct BenchBuild {
    game: String,
    build: Option<JoinHandle<bool>>,
}

/// The label of the button of `game`: its name, and when its mod was built, or that it is not.
pub fn game_label(game: &BenchGame, now: SystemTime) -> String {
    let name = game_name(&game.id);
    match game.built {
        Some(built) => {
            let minutes = now.duration_since(built).unwrap_or_default().as_secs() / 60;
            trf("bench.built", &[("game", &name), ("minutes", &minutes)])
        }
        None => trf("bench.not_built", &[("game", &name)]),
    }
}

/// The Bench screen.
pub fn bench_menu_plugin(app: &mut App) {
    app.add_systems(OnEnter(MenuState::Bench), bench_setup)
        .add_systems(
            Update,
            finish_build
                .run_if(in_state(MenuState::Bench))
                .run_if(resource_exists::<BenchBuild>),
        )
        .add_observer(open_game);
}

/// The categories of the screen, each its title and its entries: the games of the network (the
/// lobby first), then the worlds of the packs. A category with none is left out.
pub fn categories(assets: &Path) -> Vec<(&'static str, Vec<BenchGame>)> {
    [
        ("bench.network", bench_games(assets)),
        ("bench.worlds", bench_worlds(assets)),
    ]
    .into_iter()
    .filter(|(_, entries)| !entries.is_empty())
    .collect()
}

/// Spawns the screen: the title, what the bench does, a button per game and per world in their
/// categories, and Back.
fn bench_setup(paths: Res<GameFolderPaths>, assets: Res<AssetServer>, mut commands: Commands) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    commands.remove_resource::<SessionEnd>();
    commands.remove_resource::<crate::bench::BenchLobby>();
    let root = commands
        .spawn((
            menu_background(&assets),
            DespawnOnExit(MenuState::Bench),
            TabGroup::new(0),
        ))
        .id();
    let content = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect {
                    left: px(theme::space_xl()),
                    right: px(theme::space_xl()),
                    top: px(theme::space_xl()),
                    bottom: px(HINT_BAR_HEIGHT + theme::space_xl()),
                },
                row_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        text(tr(BENCH_TITLE), theme::font_xl(), theme::text(), &font),
        ChildOf(content),
    ));
    commands.spawn((
        text(tr("bench.intro"), theme::font_s(), theme::muted(), &font),
        ChildOf(content),
    ));
    let list = commands
        .spawn((
            ArrowNav,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                flex_grow: 1.0,
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let categories = categories(&paths.assets_folder_path);
    if categories.is_empty() {
        commands.spawn((
            text(tr("bench.none"), theme::font_m(), theme::text(), &font),
            ChildOf(list),
        ));
    }
    let now = SystemTime::now();
    for (index, (title, entries)) in categories.iter().enumerate() {
        commands.spawn((
            text(tr(title), theme::font_m(), theme::muted(), &font),
            Node {
                margin: UiRect::top(px(if index == 0 { 0.0 } else { theme::space_m() })),
                ..default()
            },
            ChildOf(list),
        ));
        let grid = commands
            .spawn((
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: px(theme::space_s()),
                    row_gap: px(theme::space_s()),
                    align_content: AlignContent::FlexStart,
                    ..default()
                },
                ChildOf(list),
            ))
            .id();
        for (at, entry) in entries.iter().enumerate() {
            let mut entity = commands.spawn((
                button(
                    &game_label(entry, now),
                    ButtonVariant::Default,
                    font.clone(),
                ),
                BenchGameButton(entry.id.clone()),
                ChildOf(grid),
            ));
            if index == 0 && at == 0 {
                entity.insert(AutoFocus);
            }
        }
    }
    commands.spawn((
        Node::default(),
        ChildOf(content),
        children![(
            button(tr("common.back"), ButtonVariant::Default, font.clone()),
            observe(
                |_: On<Activate>, mut menu_state: ResMut<NextState<MenuState>>| {
                    menu_state.set(MenuState::Main);
                }
            ),
        )],
    ));
}

/// Opens the game of the button activated, once its mod is built: at once when it is, else
/// after a build started now. Nothing while a build runs.
#[allow(clippy::too_many_arguments)]
fn open_game(
    activate: On<Activate>,
    buttons: Query<&BenchGameButton>,
    paths: Res<GameFolderPaths>,
    building: Option<Res<BenchBuild>>,
    assets: Res<AssetServer>,
    mut selected: ResMut<SelectedWorld>,
    mut state: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Ok(BenchGameButton(game)) = buttons.get(activate.entity) else {
        return;
    };
    if building.is_some() {
        return;
    }
    if built_at(&paths.assets_folder_path, game).is_some() {
        start_bench(game, &mut selected, &mut commands, &mut state, &mut menu);
        return;
    }
    let font = assets.load(FONT_PATH);
    let name = game_name(game);
    match start_build(&paths.assets_folder_path, game) {
        Some(build) => {
            show_toast(
                &mut commands,
                &trf("bench.building", &[("game", &name)]),
                ToastKind::Info,
                font,
            );
            commands.insert_resource(BenchBuild {
                game: game.clone(),
                build: Some(build),
            });
        }
        None => {
            show_toast(
                &mut commands,
                &trf("bench.cannot_build", &[("game", &name)]),
                ToastKind::Error,
                font,
            );
        }
    }
}

/// Builds the mods of `game` (of its pack for a world) with `tools/dev/build-mods.sh --dev`, beside
/// the data folder `assets`, in a thread: whether the build went through. None without the
/// script, as in a release folder.
fn start_build(assets: &Path, game: &str) -> Option<JoinHandle<bool>> {
    let root = assets.parent()?.to_path_buf();
    let script = root.join("tools/dev/build-mods.sh");
    if !script.is_file() {
        return None;
    }
    let game = pack_name(game).to_string();
    Some(std::thread::spawn(move || {
        let status = std::process::Command::new(&script)
            .args(["--dev", &game])
            .current_dir(&root)
            .status();
        match status {
            Ok(status) => status.success(),
            Err(err) => {
                warn!("Could not run {}: {err}", script.display());
                false
            }
        }
    }))
}

/// Opens the game once its build went through; tells that it failed otherwise.
fn finish_build(
    mut build: ResMut<BenchBuild>,
    assets: Res<AssetServer>,
    mut selected: ResMut<SelectedWorld>,
    mut state: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    if !build.build.as_ref().is_some_and(JoinHandle::is_finished) {
        return;
    }
    let built = build
        .build
        .take()
        .is_some_and(|handle| handle.join().unwrap_or(false));
    commands.remove_resource::<BenchBuild>();
    if built {
        start_bench(
            &build.game,
            &mut selected,
            &mut commands,
            &mut state,
            &mut menu,
        );
    } else {
        show_toast(
            &mut commands,
            &trf(
                "bench.build_failed_menu",
                &[("game", &game_name(&build.game))],
            ),
            ToastKind::Error,
            assets.load(FONT_PATH),
        );
    }
}

/// Whether the menus go back to the Bench screen rather than to `first`, the screen a session
/// that ended would open: a session of the bench cancelled or left goes back to its screen, and
/// an error shows as for any session.
pub fn bench_menu_instead(first: MenuState, bench: Option<&BenchSession>) -> MenuState {
    match (first, bench) {
        (MenuState::Solo | MenuState::Main, Some(_)) => MenuState::Bench,
        (first, _) => first,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use web_time::Duration;

    #[test]
    fn a_game_shows_how_long_ago_its_mod_was_built() {
        let now = SystemTime::now();
        let game = BenchGame {
            id: "replica".into(),
            built: Some(now - Duration::from_secs(150)),
        };
        let label = game_label(&game, now);
        assert!(label.contains('2'), "{label}");
        let label = game_label(
            &BenchGame {
                built: None,
                ..game
            },
            now,
        );
        assert!(!label.contains('2'), "{label}");
    }

    #[test]
    fn the_games_and_the_worlds_have_a_category_each() {
        let assets = tempfile::tempdir().unwrap();
        assert!(categories(assets.path()).is_empty());
        for file in [
            "content/abyss/mod/Cargo.toml",
            "network/lobby/mod/Cargo.toml",
        ] {
            let path = assets.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let titles: Vec<(&str, Vec<String>)> = categories(assets.path())
            .into_iter()
            .map(|(title, entries)| (title, entries.into_iter().map(|e| e.id).collect()))
            .collect();
        assert_eq!(
            titles,
            [
                ("bench.network", vec!["lobby".to_string()]),
                ("bench.worlds", vec!["world:abyss".to_string()]),
            ]
        );
        std::fs::remove_dir_all(assets.path().join("network")).unwrap();
        let titles: Vec<&str> = categories(assets.path()).iter().map(|c| c.0).collect();
        assert_eq!(titles, ["bench.worlds"]);
    }

    #[test]
    fn a_session_of_the_bench_goes_back_to_its_screen() {
        let bench = BenchSession {
            game: "replica".into(),
        };
        assert_eq!(
            bench_menu_instead(MenuState::Solo, Some(&bench)),
            MenuState::Bench
        );
        assert_eq!(
            bench_menu_instead(MenuState::Main, Some(&bench)),
            MenuState::Bench
        );
        assert_eq!(bench_menu_instead(MenuState::Solo, None), MenuState::Solo);
        assert_eq!(
            bench_menu_instead(MenuState::ConnectError, Some(&bench)),
            MenuState::ConnectError
        );
    }
}
