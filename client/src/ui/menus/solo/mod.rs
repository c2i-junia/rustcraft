//! The Singleplayer screen: the saved worlds as cards, last played first, and a detail pane for
//! the selected one with Play, Rename, Delete and Configure (its packs and rules, on the Content
//! & Mods screen). New world in the title bar opens the New World screen (`new_world`); Ctrl+N
//! the quick dialog.
//!
//! The cards are always built again from the disk (`list_worlds`) once a world was created or
//! deleted: the first card is the world of the main menu's Continue card.

pub mod dialogs;
pub mod new_world;

use crate::i18n::{tr, trf};

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    ecs::query::QueryFilter,
    input::{keyboard::KeyboardInput, ButtonState},
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        FocusedInput, InputFocus,
    },
    prelude::*,
    ui::Selected,
    ui_widgets::{observe, Activate},
};
use shared::GameFolderPaths;

use super::background::menu_background;
use super::packs::PacksScreenContext;
use super::worlds::{
    elapsed_since, format_size, list_worlds, played_ago, thumbnail_color, world_manifest,
    WorldSummary,
};
use super::{
    follow_focus_with_hints, list_hint_bar, neighbour, returning_card, text, ListFocus, ListHints,
    MenuState,
};
use crate::cloud::{self, CloudDone, CloudJob, CloudJobs, CloudWorlds, Conflict};
use crate::constants::SAVE_PATH;
use crate::network::prepare::{play_world, Backstage};
use crate::network::session::SessionEnd;
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::ArrowNav;
use crate::ui::widgets::hints::{Hint, HINT_BAR_HEIGHT};
use crate::ui::widgets::list::{
    cards_of, spawn_list_card, spawn_scroll_list, CardSelected, WheelStep,
};
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::ui::widgets::{raised_bevel, sunken_bevel};
use dialogs::{
    open_cloud_conflict_dialog, open_delete_world_dialog, open_rename_dialog, WorldsChanged,
    NEW_WORLD_TITLE,
};
use rustcraft_protocol::cloud::CloudWorld;
use shared::WorldManifest;
use uuid::Uuid;

/// The world the game plays, set when the player chooses one.
#[derive(Resource, Default, Debug, Clone)]
pub struct SelectedWorld {
    pub name: Option<String>,
}

/// The title of the screen.
pub const WORLDS_TITLE: &str = "worlds.title";

/// A world card, and what it shows of its world.
#[derive(Component)]
pub struct WorldCard(pub WorldSummary);

/// The root of the Singleplayer screen.
#[derive(Component)]
pub struct SoloScreen;

/// The list of the world cards: the scroll area they sit in.
#[derive(Component)]
pub struct WorldList;

/// The detail pane of the selected world, hidden while there is no world.
#[derive(Component)]
pub struct WorldDetail;

/// What the selected world shows in the detail pane, above its buttons.
#[derive(Component)]
struct WorldFacts;

/// A button of the detail pane, which acts on the selected world.
#[derive(Component, Clone, Copy)]
pub enum WorldAction {
    Play,
    Rename,
    Delete,
    /// Opens the packs and the rules of the world on the Content & Mods screen.
    Configure,
    /// Turns the cloud of the world on: shown to an admin, while it is off.
    CloudOn,
    /// Turns the cloud of the world off.
    CloudOff,
    /// Downloads a world of the cloud this device does not have.
    Download,
}

/// A card of a world of the cloud that this device does not have.
#[derive(Component, Clone, Copy)]
pub struct CloudOnly(pub Uuid);

/// What the detail pane shows of the selected card, for its buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Shown {
    /// A world of this device, its cloud on or off, and whether the player may turn it on.
    Local { cloud: bool, can_upload: bool },
    /// A world of the cloud only.
    CloudOnly,
}

impl Shown {
    /// Whether the button of `action` shows.
    fn shows(self, action: WorldAction) -> bool {
        match (self, action) {
            (Shown::CloudOnly, WorldAction::Download) => true,
            (Shown::CloudOnly, _) | (Shown::Local { .. }, WorldAction::Download) => false,
            (Shown::Local { cloud, .. }, WorldAction::CloudOff) => cloud,
            (Shown::Local { cloud, can_upload }, WorldAction::CloudOn) => !cloud && can_upload,
            (Shown::Local { .. }, _) => true,
        }
    }
}

/// The line under the buttons of the detail pane saying why an action failed, hidden while it
/// is empty.
#[derive(Component)]
pub struct WorldError;

/// The New world button of the title bar.
#[derive(Component)]
pub struct NewWorldButton;

/// The hint bar of the screen.
#[derive(Component, Default)]
struct SoloHints;

const NEW_WORLD_HINT: Hint = Hint {
    keys: "Ctrl+N",
    action: "New world",
};
const BACK_HINT: Hint = Hint {
    keys: "Esc",
    action: "Back",
};

/// The key hints while a card has the focus.
pub const CARD_HINTS: [Hint; 5] = [
    Hint {
        keys: "↑↓",
        action: "Select",
    },
    Hint {
        keys: "Enter",
        action: "Play",
    },
    Hint {
        keys: "Del",
        action: "Delete",
    },
    NEW_WORLD_HINT,
    BACK_HINT,
];

/// The key hints while anything else has the focus.
pub const SCREEN_HINTS: [Hint; 4] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    NEW_WORLD_HINT,
    BACK_HINT,
];

impl ListHints for SoloHints {
    const CARDS: &'static [Hint] = &CARD_HINTS;
    const SCREEN: &'static [Hint] = &SCREEN_HINTS;
}

/// The width of the detail pane.
const DETAIL_WIDTH: f32 = 280.0;
/// The side of the thumbnail of a card.
const CARD_THUMBNAIL: f32 = 40.0;
/// The side of the thumbnail of the detail pane.
const DETAIL_THUMBNAIL: f32 = 64.0;

/// The Singleplayer screen and its dialogs.
pub fn solo_plugin(app: &mut App) {
    dialogs::plugin(app);
    new_world::plugin(app);
    app.add_systems(OnEnter(MenuState::Solo), solo_setup)
        .add_systems(
            Update,
            follow_focus_with_hints::<SoloHints>.run_if(in_state(MenuState::Solo)),
        )
        .add_observer(show_changed_worlds)
        .add_observer(play_or_delete_on_key)
        .add_observer(act_on_selected_world)
        .add_observer(tell_cloud_done)
        .add_observer(ask_cloud_conflict);
}

/// Brings the worlds whose cloud is on up to date, and lists the cloud, as the screen opens.
fn sync_cloud_on_open(paths: &GameFolderPaths, jobs: &mut CloudJobs) {
    jobs.push(CloudJob::List);
    let saves = paths.game_folder_path.join(SAVE_PATH);
    for world in list_worlds(&saves) {
        if cloud::is_enabled(&saves.join(&world.name)) {
            jobs.push(CloudJob::Sync(world.name));
        }
    }
}

/// Tells the player what a job of the cloud did, and shows the worlds as they are now.
fn tell_cloud_done(
    done: On<CloudDone>,
    lists: Query<(), With<WorldList>>,
    selected: Query<&WorldCard, With<Selected>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    if let Some(message) = done.message {
        let kind = if done.error {
            ToastKind::Error
        } else {
            ToastKind::Info
        };
        show_toast(&mut commands, tr(message), kind, assets.load(FONT_PATH));
    }
    if lists.is_empty() {
        return;
    }
    let focus = done
        .focus
        .clone()
        .or_else(|| selected.single().ok().map(|card| card.0.name.clone()));
    commands.trigger(WorldsChanged { focus, error: None });
}

/// Asks the player which copy of a world to keep, when both changed.
fn ask_cloud_conflict(
    conflict: On<Conflict>,
    focus: Res<InputFocus>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    open_cloud_conflict_dialog(&mut commands, &assets, &focus, &conflict);
}

/// Spawns the screen, then lists the worlds, the card of a cancelled session's world focused.
fn solo_setup(
    end: Option<Res<SessionEnd>>,
    paths: Res<GameFolderPaths>,
    mut jobs: ResMut<CloudJobs>,
    mut commands: Commands,
    assets: Res<AssetServer>,
) {
    sync_cloud_on_open(&paths, &mut jobs);
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            SoloScreen,
            menu_background(&assets),
            DespawnOnExit(MenuState::Solo),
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
        Node {
            align_items: AlignItems::Center,
            ..default()
        },
        ChildOf(content),
        children![
            text(tr(WORLDS_TITLE), theme::font_xl(), theme::text(), &font),
            Node {
                flex_grow: 1.0,
                ..default()
            },
            (
                button(tr(NEW_WORLD_TITLE), ButtonVariant::Default, font.clone()),
                NewWorldButton,
                observe(
                    |_: On<Activate>, mut menu_state: ResMut<NextState<MenuState>>| {
                        menu_state.set(MenuState::NewWorld);
                    }
                ),
            ),
        ],
    ));
    let body = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                column_gap: px(theme::space_l()),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let scroll = spawn_scroll_list(&mut commands, WheelStep::Item);
    commands.entity(scroll.frame).insert(ChildOf(body));
    commands
        .entity(scroll.list)
        .insert((
            WorldList,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::ListBox)),
            AccessibleLabel::new(tr(WORLDS_TITLE)),
        ))
        .observe(show_selected_world);
    spawn_detail_pane(&mut commands, body, &font);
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
    commands.spawn((list_hint_bar::<SoloHints>(&assets), ChildOf(root)));
    commands.trigger(WorldsChanged {
        focus: returning_card(end.as_deref(), true),
        error: None,
    });
    commands.remove_resource::<SessionEnd>();
}

/// Spawns the detail pane in `body`: the facts of the selected world, Play, Rename, Delete, and
/// the line of a failure.
fn spawn_detail_pane(commands: &mut Commands, body: Entity, font: &Handle<Font>) {
    let pane = commands
        .spawn((
            WorldDetail,
            Node {
                width: px(DETAIL_WIDTH),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::all(px(theme::space_l())),
                border: UiRect::all(px(theme::bevel_width())),
                row_gap: px(theme::space_l()),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(body),
        ))
        .id();
    commands.spawn((
        WorldFacts,
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            min_width: px(0),
            ..default()
        },
        ChildOf(pane),
    ));
    let actions = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(pane),
        ))
        .id();
    let buttons = commands
        .spawn((
            ArrowNav,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(actions),
            children![(
                button(tr("worlds.play"), ButtonVariant::Primary, font.clone()),
                WorldAction::Play,
            )],
        ))
        .id();
    // side by side under Play, which leaves a long name two lines of the pane at 800x600
    let pair = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(buttons),
        ))
        .id();
    commands.spawn((
        button(tr("cloud.download"), ButtonVariant::Primary, font.clone()),
        WorldAction::Download,
        ChildOf(buttons),
    ));
    commands.spawn((
        button(tr("solo.configure"), ButtonVariant::Default, font.clone()),
        WorldAction::Configure,
        ChildOf(buttons),
    ));
    for (label, action) in [
        (tr("cloud.turn_on"), WorldAction::CloudOn),
        (tr("cloud.turn_off"), WorldAction::CloudOff),
    ] {
        commands.spawn((
            button(label, ButtonVariant::Default, font.clone()),
            action,
            ChildOf(buttons),
        ));
    }
    // red only in the confirmation: Play stays the one strong action
    for (label, action) in [
        (tr("worlds.rename"), WorldAction::Rename),
        (tr("worlds.delete"), WorldAction::Delete),
    ] {
        commands
            .spawn((
                button(label, ButtonVariant::Default, font.clone()),
                action,
                ChildOf(pair),
            ))
            .entry::<Node>()
            .and_modify(|mut node| {
                // halves of the width, whatever their labels
                node.flex_grow = 1.0;
                node.flex_basis = px(0);
            });
    }
    commands.spawn((
        WorldError,
        text("", theme::font_s(), theme::danger(), font),
        Node {
            display: Display::None,
            ..default()
        },
        ChildOf(actions),
    ));
}

/// A thumbnail of `side` pixels in the colour of the world of `seed`.
fn thumbnail(seed: Option<u32>, side: f32) -> impl Bundle {
    (
        Node {
            width: px(side),
            height: px(side),
            flex_shrink: 0.0,
            border: UiRect::all(px(theme::bevel_width())),
            ..default()
        },
        BackgroundColor(thumbnail_color(seed)),
        sunken_bevel(),
    )
}

/// Despawns the cards and spawns one per world, in order; returns them. Shows the empty state when
/// there is none, with `error` under it: the detail pane, which shows it otherwise, is hidden.
fn show_worlds(
    commands: &mut Commands,
    list: Entity,
    worlds: &[WorldSummary],
    in_cloud: &[CloudWorld],
    error: Option<&str>,
    font: &Handle<Font>,
) -> Vec<Entity> {
    commands.entity(list).despawn_related::<Children>();
    if worlds.is_empty() && in_cloud.is_empty() {
        let empty = commands
            .spawn((
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    row_gap: px(theme::space_s()),
                    ..default()
                },
                ChildOf(list),
                children![
                    text(tr("worlds.empty"), theme::font_l(), theme::text(), font),
                    text(
                        tr("worlds.empty_hint"),
                        theme::font_s(),
                        theme::muted(),
                        font
                    ),
                ],
            ))
            .id();
        if let Some(message) = error {
            commands.spawn((
                text(tr(message), theme::font_s(), theme::danger(), font),
                ChildOf(empty),
            ));
        }
        return Vec::new();
    }
    worlds
        .iter()
        .map(|world| {
            let card = spawn_list_card(commands, list, &world.name);
            let details = match (world.day, world.seed) {
                (Some(day), Some(seed)) => text(
                    &trf("worlds.day_seed", &[("day", &day), ("seed", &seed)]),
                    theme::font_s(),
                    theme::muted(),
                    font,
                ),
                _ => text(
                    tr("worlds.unreadable"),
                    theme::font_s(),
                    theme::danger(),
                    font,
                ),
            };
            let played = text(
                &played_ago(elapsed_since(world.played)),
                theme::font_s(),
                theme::muted(),
                font,
            );
            let size = text(
                &format_size(world.size),
                theme::font_s(),
                theme::muted(),
                font,
            );
            // two lines, each with its fact on the right: the short size leaves the day and
            // the seed the width the age takes from the name
            commands.entity(card).insert((
                WorldCard(world.clone()),
                children![
                    thumbnail(world.seed, CARD_THUMBNAIL),
                    (
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            min_width: px(0),
                            row_gap: px(theme::space_xs()),
                            ..default()
                        },
                        children![
                            card_line(
                                text(&world.name, theme::font_m(), theme::text(), font),
                                played
                            ),
                            card_line(details, size),
                        ],
                    ),
                ],
            ));
            card
        })
        .collect::<Vec<_>>()
        .into_iter()
        .chain(in_cloud.iter().map(|world| {
            let summary = cloud_summary(world);
            let card = spawn_list_card(commands, list, &summary.name);
            let played = text(
                &played_ago(elapsed_since(summary.played)),
                theme::font_s(),
                theme::muted(),
                font,
            );
            let size = text(
                &format_size(summary.size),
                theme::font_s(),
                theme::muted(),
                font,
            );
            let only = text(tr("cloud.only"), theme::font_s(), theme::muted(), font);
            commands.entity(card).insert((
                WorldCard(summary.clone()),
                CloudOnly(world.id),
                children![
                    thumbnail(None, CARD_THUMBNAIL),
                    (
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            min_width: px(0),
                            row_gap: px(theme::space_xs()),
                            ..default()
                        },
                        children![
                            card_line(
                                text(&summary.name, theme::font_m(), theme::text(), font),
                                played
                            ),
                            card_line(only, size),
                        ],
                    ),
                ],
            ));
            card
        }))
        .collect()
}

/// What a card shows of a world of the cloud: its name, when it was uploaded and its size.
fn cloud_summary(world: &CloudWorld) -> WorldSummary {
    WorldSummary {
        name: world.name.clone(),
        seed: None,
        day: None,
        played: std::time::SystemTime::UNIX_EPOCH
            + std::time::Duration::from_secs(world.uploaded_at),
        size: world.size,
    }
}

/// What the detail pane shows of `card`, a world of this device in `saves` unless `cloud_only`.
fn shown(
    saves: &std::path::Path,
    card: &WorldSummary,
    cloud_only: bool,
    cloud: &CloudWorlds,
) -> Shown {
    if cloud_only {
        return Shown::CloudOnly;
    }
    Shown::Local {
        cloud: cloud::is_enabled(&saves.join(&card.name)),
        can_upload: cloud.can_upload(),
    }
}

/// Shows the buttons of the detail pane that act on what it shows, the others out of the tab
/// order.
fn show_actions(
    actions: &mut Query<(&WorldAction, &mut TabIndex, &mut Node), Without<WorldDetail>>,
    shown: Option<Shown>,
) {
    for (action, mut tab_index, mut node) in actions.iter_mut() {
        let visible = shown.is_some_and(|shown| shown.shows(*action));
        tab_index.set_if_neq(TabIndex(if visible { 0 } else { -1 }));
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

/// A line of a card: `left`, which wraps, and `right`, which keeps its width, at the end.
fn card_line(left: impl Bundle, right: impl Bundle) -> impl Bundle {
    (
        Node {
            column_gap: px(theme::space_m()),
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            // in a box of its own: a text that shrinks itself adds its height at the narrowest,
            // a letter a line, to the content size of the list, which then shows its scrollbar
            (
                Node {
                    flex_grow: 1.0,
                    min_width: px(0),
                    ..default()
                },
                children![left],
            ),
            (
                right,
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
            ),
        ],
    )
}

/// Shows `world` in the detail pane, in place of what it showed.
fn show_detail(
    commands: &mut Commands,
    facts: Entity,
    world: &WorldSummary,
    shown: Shown,
    font: &Handle<Font>,
) {
    commands.entity(facts).despawn_related::<Children>();
    commands
        .spawn((thumbnail(world.seed, DETAIL_THUMBNAIL), ChildOf(facts)))
        .entry::<Node>()
        .and_modify(|mut node| node.margin = UiRect::bottom(px(theme::space_s())));
    let mut line = |content: &str, size: f32, color: Color| {
        commands.spawn((text(content, size, color, font), ChildOf(facts)));
    };
    line(&world.name, theme::font_l(), theme::text());
    if shown == Shown::CloudOnly {
        line(tr("cloud.only"), theme::font_m(), theme::text());
        line(
            &played_ago(elapsed_since(world.played)),
            theme::font_s(),
            theme::muted(),
        );
        line(&format_size(world.size), theme::font_s(), theme::muted());
        return;
    }
    if let Shown::Local { cloud: true, .. } = shown {
        line(tr("cloud.on"), theme::font_s(), theme::muted());
    }
    match (world.day, world.seed) {
        (Some(day), Some(seed)) => {
            line(
                &trf("worlds.day", &[("day", &day)]),
                theme::font_m(),
                theme::text(),
            );
            line(
                &trf("worlds.seed", &[("seed", &seed)]),
                theme::font_s(),
                theme::muted(),
            );
        }
        _ => line(tr("worlds.unreadable"), theme::font_s(), theme::danger()),
    }
    line(
        &played_ago(elapsed_since(world.played)),
        theme::font_s(),
        theme::muted(),
    );
    line(
        &trf("worlds.on_disk", &[("size", &format_size(world.size))]),
        theme::font_s(),
        theme::muted(),
    );
}

/// Shows `message` under the buttons of the detail pane, or hides the line for `None`.
fn show_world_error<F: QueryFilter>(
    errors: &mut Query<(&mut Text, &mut Node), F>,
    message: Option<String>,
) {
    for (mut text, mut node) in errors.iter_mut() {
        node.display = if message.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        text.0 = message.as_deref().map(tr).unwrap_or_default().to_string();
    }
}

/// The names of the world cards, from the top of the list.
fn card_names(
    lists: &Query<Entity, With<WorldList>>,
    children: &Query<&Children>,
    cards: &Query<&WorldCard>,
) -> Vec<String> {
    lists
        .iter()
        .flat_map(|list| cards_of(list, children))
        .filter_map(|card| cards.get(card).ok())
        .map(|card| card.0.name.clone())
        .collect()
}

/// Lists the worlds of the disk again, and selects and focuses the card of `focus`, else the
/// first card, and shows `error` under the buttons of the detail pane. Without a world, the
/// detail pane hides, its buttons leave the tab order and New world takes the focus. A dialog
/// still open (not closing) keeps the focus.
#[allow(clippy::too_many_arguments)]
fn show_changed_worlds(
    changed: On<WorldsChanged>,
    lists: Query<Entity, With<WorldList>>,
    mut panes: Query<&mut Node, With<WorldDetail>>,
    mut actions: Query<(&WorldAction, &mut TabIndex, &mut Node), Without<WorldDetail>>,
    facts: Query<Entity, With<WorldFacts>>,
    new_world: Query<Entity, With<NewWorldButton>>,
    mut errors: Query<
        (&mut Text, &mut Node),
        (With<WorldError>, Without<WorldDetail>, Without<WorldAction>),
    >,
    mut list_focus: ListFocus,
    paths: Res<GameFolderPaths>,
    cloud: Res<CloudWorlds>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Ok(list) = lists.single() else {
        return;
    };
    let font: Handle<Font> = assets.load(FONT_PATH);
    let saves = paths.game_folder_path.join(SAVE_PATH);
    let worlds = list_worlds(&saves);
    let in_cloud = cloud.missing_from(&saves);
    let cards = show_worlds(
        &mut commands,
        list,
        &worlds,
        &in_cloud,
        changed.error,
        &font,
    );
    let summaries: Vec<(WorldSummary, bool)> = worlds
        .iter()
        .map(|world| (world.clone(), false))
        .chain(in_cloud.iter().map(|world| (cloud_summary(world), true)))
        .collect();
    let chosen = changed
        .focus
        .as_ref()
        .and_then(|name| summaries.iter().position(|(world, _)| &world.name == name))
        .unwrap_or(0);
    let mut pane = None;
    let shown = match (cards.get(chosen), facts.single()) {
        // the list sends no `CardSelected` for a card selected here: the pane is filled now
        (Some(&card), Ok(facts)) => {
            commands.entity(card).insert((Selected, TabIndex(0)));
            list_focus.set(card, true);
            let (world, cloud_only) = &summaries[chosen];
            let what = shown(&saves, world, *cloud_only, &cloud);
            pane = Some(what);
            show_detail(&mut commands, facts, world, what, &font);
            true
        }
        _ => {
            if let Ok(button) = new_world.single() {
                list_focus.set(button, false);
            }
            false
        }
    };
    for mut pane in &mut panes {
        pane.display = if shown { Display::Flex } else { Display::None };
    }
    // a hidden button would still take Tab
    show_actions(&mut actions, pane);
    show_world_error(&mut errors, changed.error.map(str::to_string));
}

/// Shows the world of the card just selected in the detail pane.
#[allow(clippy::too_many_arguments)]
fn show_selected_world(
    selected: On<CardSelected>,
    cards: Query<(&WorldCard, Has<CloudOnly>)>,
    facts: Query<Entity, With<WorldFacts>>,
    mut actions: Query<(&WorldAction, &mut TabIndex, &mut Node), Without<WorldDetail>>,
    mut errors: Query<
        (&mut Text, &mut Node),
        (With<WorldError>, Without<WorldDetail>, Without<WorldAction>),
    >,
    paths: Res<GameFolderPaths>,
    cloud: Res<CloudWorlds>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let (Ok((card, cloud_only)), Ok(facts)) = (cards.get(selected.card), facts.single()) else {
        return;
    };
    let saves = paths.game_folder_path.join(SAVE_PATH);
    let what = shown(&saves, &card.0, cloud_only, &cloud);
    show_detail(&mut commands, facts, &card.0, what, &assets.load(FONT_PATH));
    show_actions(&mut actions, Some(what));
    show_world_error(&mut errors, None);
}

/// Enter on a focused card plays its world, unless Control is held; Delete asks to delete it.
#[allow(clippy::too_many_arguments)]
fn play_or_delete_on_key(
    mut event: On<FocusedInput<KeyboardInput>>,
    cards: Query<&WorldCard>,
    cloud_only: Query<&CloudOnly>,
    mut jobs: ResMut<CloudJobs>,
    lists: Query<Entity, With<WorldList>>,
    children: Query<&Children>,
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    assets: Res<AssetServer>,
    (backstage, state): (Option<Res<Backstage>>, Res<State<GameState>>),
    mut selected: ResMut<SelectedWorld>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    // the event bubbles: only the step on the card itself is handled
    let Ok(card) = cards.get(event.focused_entity) else {
        return;
    };
    let input = &event.input;
    if input.state != ButtonState::Pressed || input.repeat {
        return;
    }
    let control = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    // a world of the cloud only: Enter downloads it, and nothing else acts on it
    if let Ok(CloudOnly(id)) = cloud_only.get(event.focused_entity) {
        if matches!(input.key_code, KeyCode::Enter | KeyCode::NumpadEnter) && !control {
            jobs.push(CloudJob::Download(*id));
            event.propagate(false);
        }
        return;
    }
    match input.key_code {
        KeyCode::Enter | KeyCode::NumpadEnter if !control => {
            play_world(
                &card.0.name,
                backstage.as_deref(),
                state.get(),
                &mut selected,
                &mut commands,
                &mut game,
                &mut menu,
            );
        }
        KeyCode::Delete => {
            let next = neighbour(&card_names(&lists, &children, &cards), &card.0.name);
            open_delete_world_dialog(&mut commands, &assets, &focus, &card.0, next);
        }
        _ => return,
    }
    event.propagate(false);
}

/// Carries out the button of the detail pane that was activated, on the selected world.
#[allow(clippy::too_many_arguments)]
fn act_on_selected_world(
    activate: On<Activate>,
    actions: Query<&WorldAction>,
    selected_cards: Query<(&WorldCard, Option<&CloudOnly>), With<Selected>>,
    mut jobs: ResMut<CloudJobs>,
    lists: Query<Entity, With<WorldList>>,
    children: Query<&Children>,
    cards: Query<&WorldCard>,
    focus: Res<InputFocus>,
    assets: Res<AssetServer>,
    paths: Res<GameFolderPaths>,
    (backstage, state): (Option<Res<Backstage>>, Res<State<GameState>>),
    mut selected: ResMut<SelectedWorld>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let (Ok(action), Ok((card, cloud_only))) =
        (actions.get(activate.entity), selected_cards.single())
    else {
        return;
    };
    let saves = paths.game_folder_path.join(SAVE_PATH);
    match (action, cloud_only) {
        (WorldAction::Download, Some(CloudOnly(id))) => {
            jobs.push(CloudJob::Download(*id));
            return;
        }
        // a world of the cloud only is downloaded first
        (_, Some(_)) | (WorldAction::Download, None) => return,
        (WorldAction::CloudOn | WorldAction::CloudOff, None) => {
            let on = matches!(action, WorldAction::CloudOn);
            let folder = saves.join(&card.0.name);
            let error = match cloud::set_enabled(&folder, on) {
                Ok(()) => {
                    if on {
                        jobs.push(CloudJob::Sync(card.0.name.clone()));
                    }
                    None
                }
                Err(e) => {
                    error!("Could not change the cloud of {:?}: {e}", card.0.name);
                    Some("cloud.failed")
                }
            };
            commands.trigger(WorldsChanged {
                focus: Some(card.0.name.clone()),
                error,
            });
            return;
        }
        _ => {}
    }
    match action {
        WorldAction::Play => play_world(
            &card.0.name,
            backstage.as_deref(),
            state.get(),
            &mut selected,
            &mut commands,
            &mut game,
            &mut menu,
        ),
        WorldAction::Rename => {
            let others = cards
                .iter()
                .map(|other| other.0.name.clone())
                .filter(|name| name != &card.0.name)
                .collect();
            open_rename_dialog(&mut commands, &assets, &focus, &card.0.name, others);
        }
        WorldAction::Delete => {
            let next = neighbour(&card_names(&lists, &children, &cards), &card.0.name);
            open_delete_world_dialog(&mut commands, &assets, &focus, &card.0, next);
        }
        WorldAction::CloudOn | WorldAction::CloudOff | WorldAction::Download => {}
        WorldAction::Configure => {
            let world_path = saves.join(&card.0.name);
            // a world made before the manifests has everything on
            let manifest = world_manifest(&world_path).unwrap_or_else(WorldManifest::all_default);
            commands.insert_resource(PacksScreenContext::ExistingWorld {
                world_path,
                world_name: card.0.name.clone(),
                manifest,
            });
            menu.set(MenuState::Packs);
        }
    }
}
