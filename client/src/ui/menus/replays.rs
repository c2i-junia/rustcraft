//! The Replays screen: the replays saved to the game folder (`replay::file`), the newest first,
//! each a button that watches it (`replay::offline`). A file the game cannot read (of another
//! version) is listed, greyed, and says so.

use bevy::{
    input_focus::{tab_navigation::TabGroup, AutoFocus},
    prelude::*,
    ui_widgets::{observe, Activate},
};
use shared::GameFolderPaths;

use super::background::menu_background;
use super::{text, MenuState};
use crate::i18n::{tr, tr_lang, trf};
use crate::network::session::SessionEnd;
use crate::replay::file::{list, FileError, SavedReplay};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::menus::solo::SelectedWorld;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::ArrowNav;
use crate::ui::widgets::hints::HINT_BAR_HEIGHT;
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// The title of the screen.
pub const REPLAYS_TITLE: &str = "replays.title";

/// The button of a saved replay, by its file.
#[derive(Component, Clone, Debug)]
pub struct ReplayFileButton(pub std::path::PathBuf);

pub fn replays_menu_plugin(app: &mut App) {
    app.add_systems(OnEnter(MenuState::Replays), replays_setup)
        .add_observer(watch_a_replay);
}

/// The label of a replay: its caption or its date, how long it lasts, and its players.
pub fn replay_label(replay: &SavedReplay) -> String {
    let date = chrono::DateTime::from_timestamp(replay.saved_at as i64, 0)
        .map(|at| {
            at.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    let caption = tr_lang(&replay.view.caption);
    let players: Vec<String> = replay
        .reel
        .opening
        .players
        .values()
        .filter_map(|player| player.spawn.as_ref().map(|spawn| spawn.name.clone()))
        .collect();
    let seconds = format!("{:.0}", replay.seconds());
    let mut label = trf("replays.entry", &[("date", &date), ("seconds", &seconds)]);
    if !caption.is_empty() {
        label = format!("{caption} · {label}");
    }
    if !players.is_empty() {
        label = format!("{label} · {}", players.join(", "));
    }
    label
}

fn replays_setup(paths: Res<GameFolderPaths>, assets: Res<AssetServer>, mut commands: Commands) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    commands.remove_resource::<SessionEnd>();
    let root = commands
        .spawn((
            menu_background(&assets),
            DespawnOnExit(MenuState::Replays),
            TabGroup::new(0),
            Name::new("Replays"),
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
        text(tr(REPLAYS_TITLE), theme::font_xl(), theme::text(), &font),
        ChildOf(content),
    ));
    commands.spawn((
        text(tr("replays.intro"), theme::font_s(), theme::muted(), &font),
        ChildOf(content),
    ));
    let list_node = commands
        .spawn((
            ArrowNav,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                flex_grow: 1.0,
                overflow: Overflow::scroll_y(),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let replays = list(&paths.game_folder_path);
    if replays.is_empty() {
        commands.spawn((
            text(tr("replays.none"), theme::font_m(), theme::text(), &font),
            ChildOf(list_node),
        ));
    }
    let mut first = true;
    for listed in replays {
        match &listed.replay {
            Ok(replay) => {
                let mut entity = commands.spawn((
                    button(&replay_label(replay), ButtonVariant::Default, font.clone()),
                    ReplayFileButton(listed.path.clone()),
                    ChildOf(list_node),
                ));
                if first {
                    entity.insert(AutoFocus);
                    first = false;
                }
            }
            Err(why) => {
                let name = listed
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default();
                let reason = match why {
                    FileError::Version(_) => tr("replays.other_version").to_string(),
                    other => other.to_string(),
                };
                commands.spawn((
                    text(
                        &format!("{name} · {reason}"),
                        theme::font_s(),
                        theme::muted(),
                        &font,
                    ),
                    ChildOf(list_node),
                ));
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

/// Watches the replay of the button activated: read again from its file, which may have gone.
#[allow(clippy::too_many_arguments)]
fn watch_a_replay(
    activate: On<Activate>,
    buttons: Query<&ReplayFileButton>,
    paths: Res<GameFolderPaths>,
    assets: Res<AssetServer>,
    mut selected: ResMut<SelectedWorld>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Ok(ReplayFileButton(path)) = buttons.get(activate.entity) else {
        return;
    };
    let read = std::fs::File::open(path)
        .map_err(FileError::from)
        .and_then(|file| crate::replay::file::read(std::io::BufReader::new(file)));
    let opened = read.map_err(|why| why.to_string()).and_then(|replay| {
        crate::replay::offline::watch(
            replay,
            &paths,
            &mut selected,
            &mut commands,
            &mut game,
            &mut menu,
        )
        .map_err(|why| why.to_string())
    });
    if let Err(why) = opened {
        warn!("Could not watch the replay {}: {why}", path.display());
        show_toast(
            &mut commands,
            tr("replays.cannot_watch"),
            ToastKind::Error,
            assets.load(FONT_PATH),
        );
    }
}
