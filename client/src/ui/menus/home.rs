//! The main menu: the logo, a column of buttons to the other screens, beside it the model wearing
//! the chosen skin between the player's name and the Skin button, and a confirmation before
//! quitting.

use crate::i18n::tr;
use bevy::{
    input::keyboard::KeyboardInput,
    input_focus::{
        tab_navigation::TabGroup, AutoFocus, FocusCause, FocusedInput, InputFocus,
        InputFocusVisible,
    },
    prelude::*,
    ui_widgets::{observe, Activate},
};

use super::account::open_account_on_activate;
use super::background::panorama_background;
use super::player_name::PlayerNameButton;
use super::skins::{spawn_home_preview, HomePreview, HOME_PREVIEW_WIDTH_VH, SKINS_TITLE};
use super::MenuState;
use crate::network::leave::QuitRequested;
use crate::network::CurrentPlayerProfile;
use crate::ui::assets::{load_font, load_title_image, MONO_FONT_PATH};
use crate::ui::credits::{spawn_credits, Credits};
use crate::ui::hud::progress::PlayerProgress;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::dialog::{spawn_dialog, Dialog, DialogClosed};
use crate::ui::widgets::focus::{keep_focus_inside, ArrowNav};
use crate::ui::widgets::hints::{hint_bar, Hint, HINT_BAR_HEIGHT};

/// The buttons of the main menu.
#[derive(Component, Clone, Copy)]
pub enum MainMenuButton {
    Singleplayer,
    Multiplayer,
    /// The friends of the account, with how many are online and how many requests wait.
    Friends,
    /// The bench (`crate::bench`), shown when the data folder holds the sources of a game.
    Bench,
    /// The packs and the official modules installed (`super::packs`).
    Content,
    Skin,
    Settings,
    Credits,
    Quit,
}

/// The title of the confirmation asked before quitting.
pub const QUIT_TITLE: &str = "home.quit_title";
/// The button of the credits.
pub const CREDITS_LABEL: &str = "home.credits";

/// The key hints of the main menu.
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
/// The size of the title image in its own pixels (`scripts/generate_title.py`), known before it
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

/// The text of the main menu that says the version and the build (`build_label`).
#[derive(Component)]
pub struct VersionLabel;

/// The longest branch name the main menu shows in full; a longer one keeps its start.
const BRANCH_LABEL_CHARS: usize = 20;

/// What the main menu says of the build (#226): its version, then `branch@hash` with a `*` when
/// the tree it was built from had uncommitted changes, e.g. `v0.26 · main@3dd695b9*`. A dev build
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
/// (#202), balanced by as much empty room on the left.
pub fn home_setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    profile: Res<CurrentPlayerProfile>,
    paths: Res<shared::GameFolderPaths>,
    mut preview: HomePreview,
) {
    let font = load_font(&asset_server);
    let glyph_font = asset_server.load(MONO_FONT_PATH);

    let root = commands
        .spawn((
            panorama_background(),
            DespawnOnExit(MenuState::Main),
            TabGroup::new(0),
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
            ArrowNav,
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
    let singleplayer = wide(
        &mut commands,
        tr("home.singleplayer"),
        MainMenuButton::Singleplayer,
    );
    commands.entity(singleplayer).insert(AutoFocus);
    wide(
        &mut commands,
        tr("home.multiplayer"),
        MainMenuButton::Multiplayer,
    );
    let friends = wide(&mut commands, tr("home.friends"), MainMenuButton::Friends);
    commands.spawn((super::friends::friends_badge(), ChildOf(friends)));
    if crate::bench::bench_available(&paths.assets_folder_path) {
        wide(&mut commands, tr("home.bench"), MainMenuButton::Bench);
    }
    wide(&mut commands, tr("home.content"), MainMenuButton::Content);
    wide(
        &mut commands,
        crate::i18n::tr(CREDITS_LABEL),
        MainMenuButton::Credits,
    );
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
    for (label, action) in [
        (tr("home.settings"), MainMenuButton::Settings),
        (tr("home.quit"), MainMenuButton::Quit),
    ] {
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
        button(&profile.name, ButtonVariant::Ghost, font.clone()),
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
    commands.spawn((
        hint_bar(&MAIN_HINTS, font.clone(), glyph_font),
        ChildOf(root),
    ));
    // the version and the build, at the right end of the bar of the key hints
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::space_l()),
            bottom: px(0),
            height: px(HINT_BAR_HEIGHT),
            align_items: AlignItems::Center,
            ..default()
        },
        Pickable::IGNORE,
        ChildOf(root),
        children![(
            VersionLabel,
            Text(build_label(
                env!("CARGO_PKG_VERSION"),
                crate::perf_report::info::branch(),
                crate::perf_report::info::commit(),
                crate::perf_report::info::dirty(),
            )),
            TextFont {
                font: font.into(),
                font_size: px(theme::font_s()).into(),
                ..default()
            },
            TextColor(theme::muted()),
        )],
    ));
}

/// Carries out the button of the main menu that was activated.
pub fn activate_main_menu_button(
    event: On<Activate>,
    buttons: Query<&MainMenuButton>,
    mut menu_state: ResMut<NextState<MenuState>>,
    asset_server: Res<AssetServer>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let Ok(action) = buttons.get(event.entity) else {
        return;
    };
    match action {
        MainMenuButton::Singleplayer => menu_state.set(MenuState::Solo),
        MainMenuButton::Multiplayer => menu_state.set(MenuState::Multi),
        MainMenuButton::Friends => menu_state.set(MenuState::Friends),
        MainMenuButton::Bench => menu_state.set(MenuState::Bench),
        MainMenuButton::Content => {
            commands.insert_resource(super::packs::PacksScreenContext::Global);
            menu_state.set(MenuState::Packs);
        }
        MainMenuButton::Skin => menu_state.set(MenuState::Skins),
        MainMenuButton::Settings => menu_state.set(MenuState::Settings),
        MainMenuButton::Credits => {
            open_credits(&mut commands, &asset_server, &mut focus, event.entity);
        }
        MainMenuButton::Quit => open_quit_dialog(&mut commands, &asset_server, &focus),
    }
}

/// Opens the credits over the main menu. They hold the focus, so that no key reaches the buttons
/// under them, and give it back to `button` once they are gone.
fn open_credits(
    commands: &mut Commands,
    asset_server: &AssetServer,
    focus: &mut InputFocus,
    button: Entity,
) {
    // No game, no statistics
    let root = spawn_credits(commands, asset_server, &PlayerProgress::default());
    commands
        .entity(root)
        .insert(DespawnOnExit(MenuState::Main))
        .observe(|mut event: On<FocusedInput<KeyboardInput>>| event.propagate(false))
        .observe(
            move |_: On<Remove, Credits>,
                  buttons: Query<(), With<MainMenuButton>>,
                  mut focus: ResMut<InputFocus>| {
                if buttons.contains(button) {
                    focus.set(button, FocusCause::Navigated);
                }
            },
        );
    keep_focus_inside(commands, root, Some(root));
    focus.set(root, FocusCause::Navigated);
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
            build_label("0.26.0", "main", "3dd695b9", false),
            "v0.26 · main@3dd695b9"
        );
        // uncommitted changes
        assert_eq!(
            build_label("0.26.0", "agent-3", "3dd695b9", true),
            "v0.26 · agent-3@3dd695b9*"
        );
        // a release built from its tag
        assert_eq!(
            build_label("0.26.1", "v0.26.1", "3dd695b9", false),
            "v0.26.1 · v0.26.1@3dd695b9"
        );
        assert_eq!(
            build_label("0.26.0", "detached", "3dd695b9", false),
            "v0.26 · detached@3dd695b9"
        );
        // no git and nothing in the environment
        assert_eq!(
            build_label("0.26.0", "unknown", "unknown", false),
            "v0.26 · unknown"
        );
        assert_eq!(
            build_label("0.26.0", "unknown", "3dd695b9", true),
            "v0.26 · 3dd695b9*"
        );
        // a dev build reads nothing of git
        assert_eq!(build_label("0.26.0", "dev", "dev", false), "v0.26 · dev");
        // a long branch keeps its start
        assert_eq!(
            build_label(
                "0.26.0",
                "feature/a-very-long-branch-name",
                "3dd695b9",
                false
            ),
            "v0.26 · feature/a-very-lon..@3dd695b9"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_image_is_as_large_as_said() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../data/graphics/title.png");
        let (width, height) = image::image_dimensions(path).unwrap();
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
