//! The main menu: the logo, a column of buttons to the other screens, beside it the model wearing
//! the chosen skin between the player's name and the Skin button, and a confirmation before
//! quitting. The Friends button is in the top-right corner, the version at the right end of the
//! key hints opens the About tab of the settings, and in the developer mode a pill in the
//! top-left corner holds the mini-game bench.

use crate::i18n::tr;
use bevy::{
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        AutoFocus, InputFocus, InputFocusVisible,
    },
    picking::hover::Hovered,
    prelude::*,
    ui_widgets::{observe, Activate, Button as UiButton},
};

use super::account::{
    name_button_label, open_account_on_activate, require_account, PlayerNameButton,
};
use super::background::panorama_background;
use super::settings::{OpenSettingsOn, SettingsTab};
use super::skins::{spawn_home_preview, HomePreview, HOME_PREVIEW_WIDTH_VH, SKINS_TITLE};
use super::MenuState;
use crate::network::leave::QuitRequested;
use crate::network::CurrentPlayerProfile;
use crate::state::KeyMap;
use crate::ui::assets::{load_font, load_title_image, MONO_FONT_PATH};
use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::corner_button::spawn_corner;
use crate::ui::widgets::dev_pill::spawn_dev_pill;
use crate::ui::widgets::dialog::{spawn_dialog, Dialog, DialogClosed};
use crate::ui::widgets::focus::{ArrowNav, FocusRing};
use crate::ui::widgets::friends_button::spawn_friends_button;
use crate::ui::widgets::hints::{hint_bar_of, Hint, HINT_BAR_HEIGHT};
use crate::web::IS_WEB;

/// The buttons of the main menu.
#[derive(Component, Clone, Copy)]
pub enum MainMenuButton {
    Singleplayer,
    Multiplayer,
    /// The bench (`crate::bench`), in the developer pill: shown in the developer mode, when the
    /// data folder holds the sources of a game.
    Bench,
    /// The packs and the official modules installed (`super::packs`).
    Content,
    /// The replays saved to the game folder (`super::replays`).
    Replays,
    Skin,
    Settings,
    /// The version at the right end of the key hints: the About tab of the settings.
    About,
    Quit,
}

/// The title of the confirmation asked before quitting.
pub const QUIT_TITLE: &str = "home.quit_title";
/// The button of the bench, in the developer pill.
pub const BENCH_LABEL: &str = "home.bench";
/// What the key of the friends does, in the key hints.
const FRIENDS_HINT: &str = "Friends";

/// The key hints of the main menu; the key of the friends, which the player may bind to another,
/// comes before the last (`main_hints`).
pub const MAIN_HINTS: [Hint; 4] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "↑↓ ←→",
        action: "Choose",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    Hint {
        keys: "Esc",
        action: "Quit",
    },
];

/// About how wide the logo is, in pixels of the UI (`fit_the_logo`).
const LOGO_WIDTH: f32 = 600.0;
/// The size of the title image in its own pixels (`tools/assetgen/generate_title.py`), known before it
/// is read, so that the menu below it does not move once it shows.
pub const TITLE_TEXELS: UVec2 = UVec2::new(190, 31);

/// The logo of the main menu, the title image: pixel art, sampled to the nearest.
#[derive(Component)]
pub struct Logo;

/// The space above the logo, in percent of the height of the window.
const LOGO_TOP_VH: f32 = 9.0;

/// The width of the column of buttons, and the space between two of its rows.
pub const BUTTON_COLUMN_WIDTH: f32 = 400.0;
fn button_gap() -> f32 {
    theme::space_s()
}
/// The least space between the column and the skin beside it.
/// The version of the game as its release is tagged: `v0.26` for 0.26.0, the patch only when
/// there is one (`v0.26.1`), and a pre-release in full (`v0.27.0-rc1`).
pub fn version_label(version: &str) -> String {
    format!("v{}", version.strip_suffix(".0").unwrap_or(version))
}

/// The text of the main menu that says the version and the build (`build_label`), on a button
/// that opens the About tab of the settings.
#[derive(Component)]
pub struct VersionLabel;

/// What this build says of itself (`build_label`), on the main menu and on the About tab.
pub fn current_build_label() -> String {
    build_label(
        crate::perf_report::info::version(),
        crate::perf_report::info::branch(),
        crate::perf_report::info::commit(),
        crate::perf_report::info::dirty(),
    )
}

/// The key hints of the main menu, as their keys and their action, with the key that opens the
/// friends when it has one. In a page, which cannot quit, without the last, Esc to quit.
fn main_hints(friends_key: Option<&str>) -> Vec<(&str, &str)> {
    let (last, first) = MAIN_HINTS.split_last().expect("the hints of the main menu");
    first
        .iter()
        .map(|hint| (hint.keys, hint.action))
        .chain(friends_key.map(|key| (key, FRIENDS_HINT)))
        .chain((!IS_WEB).then_some((last.keys, last.action)))
        .collect()
}

/// The longest branch name the main menu shows in full; a longer one keeps its start.
const BRANCH_LABEL_CHARS: usize = 20;

/// What the main menu says of the build (#226): its version, then `branch@hash` with a `*` when
/// the tree it was built from had uncommitted changes, e.g. `v0.26 · main@3dd695b*`. A dev build
/// (commit `dev`) says `dev`, a build that knows no branch shows the hash alone, and a long branch
/// name is cut to its first characters.
pub fn build_label(version: &str, branch: &str, commit: &str, dirty: bool) -> String {
    let version = version_label(version);
    if commit == "dev" {
        return format!("{version} · dev");
    }
    let mark = if dirty { "*" } else { "" };
    let branch = branch.trim();
    if branch.is_empty() || branch == "unknown" {
        return format!("{version} · {commit}{mark}");
    }
    let branch = if branch.chars().count() > BRANCH_LABEL_CHARS {
        let start: String = branch.chars().take(BRANCH_LABEL_CHARS - 2).collect();
        // the font has no ellipsis
        format!("{start}..")
    } else {
        branch.to_string()
    };
    format!("{version} · {branch}@{commit}{mark}")
}

pub fn side_gap() -> f32 {
    theme::space_xxl()
}
/// How far the skin, its name and its button are moved down from the middle of the row, in
/// hundredths of the window height.
pub const SKIN_SHIFT_VH: f32 = 4.0;

/// How many pixels of the screen a pixel of the logo takes, for a logo `texels` pixels wide and
/// `scale` pixels of the screen a pixel of the UI: a whole number, so that each of its pixels
/// shows as a square of the screen, all of the same size, whatever the window and the scale.
pub fn logo_zoom(texels: u32, scale: f32) -> u32 {
    ((LOGO_WIDTH * scale / texels as f32).round() as u32).max(1)
}

/// Sizes the logo to a whole number of pixels of the screen a pixel of its image (#218): the
/// size of the window and the scale of the UI would stretch it by any amount, which shows its
/// pixels unequal. The layout rounds the node to pixels of the screen, where it starts.
pub fn fit_the_logo(mut logos: Query<(&mut Node, &ComputedNode), With<Logo>>) {
    for (mut node, computed) in &mut logos {
        let to_ui = computed.inverse_scale_factor();
        let zoom = logo_zoom(TITLE_TEXELS.x, to_ui.recip());
        let size = (TITLE_TEXELS * zoom).as_vec2() * to_ui;
        let (width, height) = (px(size.x), px(size.y));
        if node.width != width || node.height != height {
            node.width = width;
            node.height = height;
        }
    }
}

/// Spawns the main menu, the focus on Singleplayer: the logo at the top, under it a column of
/// wide buttons in the middle of the window, and the skin in the middle of the room on its right
/// (#202), balanced by as much empty room on the left. Then, in the order Tab takes them after
/// those: the Friends button in the top-right corner, the developer pill in the top-left one,
/// and the version at the right end of the key hints.
pub fn home_setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    (profile, account, explicit): (
        Res<CurrentPlayerProfile>,
        Option<Res<crate::account::Account>>,
        Option<Res<crate::account::ExplicitPlayerName>>,
    ),
    paths: Res<shared::GameFolderPaths>,
    (interface, key_map): (Res<InterfaceSettings>, Res<KeyMap>),
    mut preview: HomePreview,
) {
    let font = load_font(&asset_server);
    let glyph_font = asset_server.load(MONO_FONT_PATH);

    let root = commands
        .spawn((
            panorama_background(),
            DespawnOnExit(MenuState::Main),
            TabGroup::new(0),
            // the arrows go from the column to the skin, and to the buttons of the corners
            ArrowNav,
        ))
        .id();
    let content = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect {
                    top: vh(LOGO_TOP_VH),
                    bottom: px(HINT_BAR_HEIGHT),
                    ..default()
                },
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        Logo,
        ImageNode::new(load_title_image(&asset_server)),
        Node {
            width: px(TITLE_TEXELS.x * logo_zoom(TITLE_TEXELS.x, 1.)),
            height: px(TITLE_TEXELS.y * logo_zoom(TITLE_TEXELS.x, 1.)),
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(content),
    ));
    // the buttons and the skin, in the middle of the room under the logo, a little above it
    let room = commands
        .spawn((
            Node {
                width: percent(100),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                padding: UiRect::bottom(vh(10)),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let row = commands
        .spawn((
            Node {
                width: percent(100),
                column_gap: px(side_gap()),
                align_items: AlignItems::Center,
                ..default()
            },
            ChildOf(room),
        ))
        .id();
    // the room on either side of the column, as wide on the left as on the right, so that the
    // column stays in the middle of the window
    let side = || Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: vh(HOME_PREVIEW_WIDTH_VH),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    };
    commands.spawn((side(), ChildOf(row)));
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(button_gap()),
                width: px(BUTTON_COLUMN_WIDTH),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let wide = |commands: &mut Commands, label: &str, action: MainMenuButton| {
        commands
            .spawn((
                button(label, ButtonVariant::Default, font.clone()),
                action,
                ChildOf(column),
            ))
            .id()
    };
    // a page plays on servers only: no solo world, no bench, nothing to quit
    if !IS_WEB {
        let singleplayer = wide(
            &mut commands,
            tr("home.singleplayer"),
            MainMenuButton::Singleplayer,
        );
        commands.entity(singleplayer).insert(AutoFocus);
    }
    let multiplayer = wide(
        &mut commands,
        tr("home.multiplayer"),
        MainMenuButton::Multiplayer,
    );
    if IS_WEB {
        commands.entity(multiplayer).insert(AutoFocus);
    }
    wide(&mut commands, tr("home.content"), MainMenuButton::Content);
    // Settings and Quit, half as wide each, a little apart from the rows above
    let pair = commands
        .spawn((
            Node {
                column_gap: px(button_gap()),
                margin: UiRect::top(px(theme::space_s())),
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    let pair_buttons = [
        (tr("home.replays"), MainMenuButton::Replays),
        (tr("home.settings"), MainMenuButton::Settings),
        (tr("home.quit"), MainMenuButton::Quit),
    ];
    for (label, action) in pair_buttons
        .into_iter()
        // a page saves no replay, and quits nothing
        .filter(|(_, action)| {
            !(IS_WEB && matches!(action, MainMenuButton::Quit | MainMenuButton::Replays))
        })
    {
        commands
            .spawn((
                button(label, ButtonVariant::Default, font.clone()),
                action,
                ChildOf(pair),
            ))
            .entry::<Node>()
            .and_modify(|mut node| {
                node.flex_grow = 1.0;
                node.flex_basis = px(0);
            });
    }
    // the player's name over the model, as a name tag, and the Skin button under it, the whole
    // in the middle of the room right of the column, a little below the middle of the row
    let right = commands.spawn((side(), ChildOf(row))).id();
    let skin = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_s()),
                flex_shrink: 0.0,
                top: vh(SKIN_SHIFT_VH),
                ..default()
            },
            ChildOf(right),
        ))
        .id();
    commands.spawn((
        button(
            &name_button_label(account.as_deref(), explicit.is_some(), &profile),
            ButtonVariant::Ghost,
            font.clone(),
        ),
        PlayerNameButton,
        observe(open_account_on_activate),
        ChildOf(skin),
    ));
    spawn_home_preview(&mut commands, skin, &asset_server, &mut preview);
    commands
        .spawn((
            button(tr(SKINS_TITLE), ButtonVariant::Default, font.clone()),
            MainMenuButton::Skin,
            ChildOf(skin),
        ))
        .entry::<Node>()
        .and_modify(|mut node| node.align_self = AlignSelf::Stretch);
    let corner = spawn_corner(&mut commands, root);
    spawn_friends_button(&mut commands, corner, font.clone());
    // a page has no bench: it runs no server
    if !IS_WEB
        && interface.developer_mode
        && crate::bench::bench_available(&paths.assets_folder_path)
    {
        for bench in spawn_dev_pill(&mut commands, root, &[tr(BENCH_LABEL)], font.clone()) {
            commands.entity(bench).insert(MainMenuButton::Bench);
        }
    }
    let friends_key = crate::friends::friends_key(&key_map);
    commands.spawn((
        hint_bar_of(
            &main_hints(friends_key.as_deref()),
            font.clone(),
            glyph_font,
        ),
        ChildOf(root),
    ));
    // the version and the build, at the right end of the bar of the key hints
    let version = current_build_label();
    commands.spawn((
        UiButton,
        AccessibleLabel::new(version.clone()),
        TabIndex(0),
        Hovered::default(),
        FocusRing,
        MainMenuButton::About,
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::space_l()),
            bottom: px(0),
            height: px(HINT_BAR_HEIGHT),
            align_items: AlignItems::Center,
            ..default()
        },
        ChildOf(root),
        children![(
            VersionLabel,
            Text(version),
            TextFont {
                font: font.into(),
                font_size: px(theme::font_s()).into(),
                ..default()
            },
            TextColor(theme::muted()),
        )],
    ));
}

/// The version lightens under the cursor: it is a button.
pub fn light_the_version(
    buttons: Query<(&Hovered, &Children), (With<MainMenuButton>, Changed<Hovered>)>,
    mut versions: Query<&mut TextColor, With<VersionLabel>>,
) {
    for (hovered, children) in &buttons {
        for child in children {
            if let Ok(mut color) = versions.get_mut(*child) {
                color.0 = if hovered.0 {
                    theme::text()
                } else {
                    theme::muted()
                };
            }
        }
    }
}

/// Carries out the button of the main menu that was activated.
pub fn activate_main_menu_button(
    event: On<Activate>,
    buttons: Query<&MainMenuButton>,
    (account, explicit): (
        Option<Res<crate::account::Account>>,
        Option<Res<crate::account::ExplicitPlayerName>>,
    ),
    mut menu_state: ResMut<NextState<MenuState>>,
    asset_server: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    let Ok(action) = buttons.get(event.entity) else {
        return;
    };
    match action {
        MainMenuButton::Singleplayer => menu_state.set(MenuState::Solo),
        MainMenuButton::Multiplayer => menu_state.set(MenuState::Multi),
        MainMenuButton::Bench => menu_state.set(MenuState::Bench),
        MainMenuButton::Replays => menu_state.set(MenuState::Replays),
        MainMenuButton::Content => {
            commands.insert_resource(super::packs::PacksScreenContext::Global);
            menu_state.set(MenuState::Packs);
        }
        // the skin is the account's: a player without one is asked to log in first
        MainMenuButton::Skin => {
            let gate = (account.as_deref(), explicit.is_some());
            if require_account(&mut commands, gate, |world: &mut World| {
                world
                    .resource_mut::<NextState<MenuState>>()
                    .set(MenuState::Skins);
            }) {
                menu_state.set(MenuState::Skins);
            }
        }
        MainMenuButton::Settings => menu_state.set(MenuState::Settings),
        MainMenuButton::About => {
            commands.insert_resource(OpenSettingsOn(SettingsTab::About));
            menu_state.set(MenuState::Settings);
        }
        MainMenuButton::Quit => open_quit_dialog(&mut commands, &asset_server, &focus),
    }
}

/// Asks "Quit Rustcraft?" when Escape is pressed on the main menu with no dialog open. Opened
/// from the keyboard, the dialog shows the focus ring on Cancel, where Enter goes.
pub fn open_quit_dialog_on_escape(
    keys: Res<ButtonInput<KeyCode>>,
    asset_server: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
    mut commands: Commands,
) {
    if keys.just_pressed(KeyCode::Escape) {
        open_quit_dialog(&mut commands, &asset_server, &focus);
        focus_visible.0 = true;
    }
}

/// Opens the quit confirmation, Cancel focused; its Quit asks to quit, as the window's close
/// button does: a world still saving is waited for.
fn open_quit_dialog(commands: &mut Commands, asset_server: &Res<AssetServer>, focus: &InputFocus) {
    let dialog = Dialog {
        title: crate::i18n::tr(QUIT_TITLE),
        body: "",
        actions: &[
            (tr("common.cancel"), ButtonVariant::Default),
            (tr("home.quit_confirm"), ButtonVariant::Danger),
        ],
        focused: 0,
    };
    let root = spawn_dialog(commands, &dialog, load_font(asset_server), focus);
    commands
        .entity(root)
        .observe(|closed: On<DialogClosed>, mut commands: Commands| {
            if closed.action == Some(1) {
                commands.trigger(QuitRequested);
            }
        });
}

#[cfg(test)]
mod version_tests {
    use super::{build_label, version_label};

    #[test]
    fn the_version_reads_as_the_tag_of_its_release() {
        assert_eq!(version_label("0.26.0"), "v0.26");
        assert_eq!(version_label("0.10.0"), "v0.10");
        assert_eq!(version_label("1.0.0"), "v1.0");
        assert_eq!(version_label("0.26.1"), "v0.26.1");
        assert_eq!(version_label("0.27.0-rc1"), "v0.27.0-rc1");
    }

    #[test]
    fn the_build_reads_as_its_branch_and_commit() {
        assert_eq!(
            build_label("0.26.0", "main", "3dd695b", false),
            "v0.26 · main@3dd695b"
        );
        // uncommitted changes
        assert_eq!(
            build_label("0.26.0", "agent-3", "3dd695b", true),
            "v0.26 · agent-3@3dd695b*"
        );
        // a release built from its tag
        assert_eq!(
            build_label("0.26.1", "v0.26.1", "3dd695b", false),
            "v0.26.1 · v0.26.1@3dd695b"
        );
        assert_eq!(
            build_label("0.26.0", "detached", "3dd695b", false),
            "v0.26 · detached@3dd695b"
        );
        // no git and nothing in the environment
        assert_eq!(
            build_label("0.26.0", "unknown", "unknown", false),
            "v0.26 · unknown"
        );
        assert_eq!(
            build_label("0.26.0", "unknown", "3dd695b", true),
            "v0.26 · 3dd695b*"
        );
        // a dev build reads nothing of git
        assert_eq!(build_label("0.26.0", "dev", "dev", false), "v0.26 · dev");
        // a long branch keeps its start
        assert_eq!(
            build_label(
                "0.26.0",
                "feature/a-very-long-branch-name",
                "3dd695b",
                false
            ),
            "v0.26 · feature/a-very-lon..@3dd695b"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_of_the_friends_is_hinted_before_the_last_when_it_has_one() {
        let without = main_hints(None);
        assert_eq!(without.len(), MAIN_HINTS.len());
        let with = main_hints(Some("F2"));
        assert_eq!(with.len(), MAIN_HINTS.len() + 1);
        assert_eq!(with[with.len() - 2], ("F2", FRIENDS_HINT));
        assert_eq!(with.last(), without.last());
    }

    #[test]
    fn the_title_image_is_as_large_as_said() {
        let path = shared::paths::source_assets().join("graphics/title.png");
        let (width, height) = image::image_dimensions(&path).unwrap();
        assert_eq!(UVec2::new(width, height), TITLE_TEXELS);
    }

    #[test]
    fn the_logo_is_zoomed_by_a_whole_number_near_its_width() {
        // 191 pixels of logo: 3 screen pixels a pixel at the scale 1, 4 at 1.25, 5 at 1.5
        assert_eq!(logo_zoom(191, 1.0), 3);
        assert_eq!(logo_zoom(191, 1.25), 4);
        assert_eq!(logo_zoom(191, 1.5), 5);
        assert_eq!(logo_zoom(191, 2.0), 6);
        assert_eq!(logo_zoom(191, 3.0), 9);
        // never less than a pixel a pixel
        assert_eq!(logo_zoom(4000, 1.0), 1);
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            let width = (191 * logo_zoom(191, scale)) as f32 / scale;
            assert!(
                (width - LOGO_WIDTH).abs() <= 191. / 2. / scale + 0.01,
                "{scale}"
            );
        }
    }
}
