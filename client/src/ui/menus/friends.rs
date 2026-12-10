//! The friends' drawer: a panel that slides in from the right edge, over the main menu as over
//! the game, the screen behind it still showing under a veil. It holds the tabs Friends,
//! Requests and Blocked, the field that sends a friend request, and the friends as rows with
//! their dot, where they are, and what is done most on the row itself (join, invite, accept...);
//! the selected row unfolds with the rest (decline, remove, block...). Its foot holds the
//! settings of the friends in the menus, and what opens the world to friends in a world of the
//! player's own.
//!
//! `OpenFriendsPanel` opens it and `CloseFriendsPanel` closes it, as do the key of the friends,
//! Escape and a click on the veil. It is modal: Tab stays in it, and the focus goes back where
//! it was once it closes.
//!
//! The board follows `crate::friends::Friends`, which the hub fills every few seconds while it
//! shows (`FriendsWatch`): a row is built again only when what it shows changed, the selection
//! and the focus kept. The calls it makes run on threads (`friends::calls`, `friends::join`).

use std::collections::HashMap;

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    ecs::system::SystemParam,
    input::{keyboard::KeyboardInput, ButtonState},
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        AutoFocus, FocusCause, FocusedInput, InputFocus,
    },
    prelude::*,
    text::EditableText,
    ui::{InteractionDisabled, Selected, UiTransform, Val2},
    ui_widgets::{observe, Activate},
};
use rustcraft_protocol::api::ErrorCode;
use rustcraft_protocol::friends::{
    Friend, FriendRequestOutcome, FriendSettings, FriendsView, Presence,
};
use shared::GameFolderPaths;
use uuid::Uuid;

use super::account::{add_to_panel, NextDialog, Screen};
use super::pause::PauseMenu;
use super::profile::level_label;
use super::{
    follow_focus_with_hints, list_hint_bar, text, ListEmpty, ListFocus, ListHints, MenuState,
};
use crate::account::hub::HubError;
use crate::account::Account;
use crate::camera::ViewSettings;
use crate::friends::calls::FriendCalls;
use crate::friends::host::{HostingAction, HostingControls};
use crate::friends::join::{DeclineInvite, InviteFriend, JoinFriend};
use crate::friends::presence::{ago, left, presence_line, Dot};
use crate::friends::{Friends, FriendsWatch};
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::friends::FriendsHosting;
use crate::network::leave::Quitting;
use crate::network::session::SessionOrigin;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::credits::Credits;
use crate::ui::hud::{UIMode, UiDialog};
use crate::ui::settings::{write_interface_settings, InterfaceSettings};
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::dialog::{
    set_dialog_width, spawn_dialog, Dialog, DialogClosed, DialogRoot,
};
use crate::ui::widgets::focus::keep_focus_inside;
use crate::ui::widgets::hints::{Hint, HINT_BAR_HEIGHT};
use crate::ui::widgets::list::{
    spawn_list_card_in_slot, spawn_scroll_list, CardSelected, WheelStep,
};
use crate::ui::widgets::segmented::{spawn_segmented, SegmentChange, Segmented};
use crate::ui::widgets::sunken_bevel;
use crate::ui::widgets::switch::{switch, Switch, SwitchChange};
use crate::ui::widgets::tabs::{spawn_tabs, TabButton, TabChange, Tabs};
use crate::ui::widgets::text_field::{
    spawn_text_field, value_of, Cancel, FieldError, Submit, TextField,
};

/// The width of the drawer, less in a window that is narrower.
pub const DRAWER_WIDTH: f32 = 392.0;
/// How long the drawer takes to slide in or out, in seconds.
const SLIDE_SECS: f32 = 0.18;
/// How dark the veil over the screen behind the drawer gets.
const VEIL_ALPHA: f32 = 0.5;
/// The side of the dot of a row.
const DOT_SIDE: f32 = 10.0;
/// The longest username of the hub.
const USERNAME_LENGTH: usize = 20;
/// How far a notch of the wheel scrolls the rows: about one of them.
const WHEEL_STEP: f32 = 64.0;
/// What ends a name cut to the room of its row.
const ELLIPSIS: char = '\u{2026}';

/// Where the drawer shows: over the menus, or over the game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FriendsContext {
    Menu,
    Game,
}

/// The root of the drawer: the veil over the whole window, which holds the panel.
#[derive(Component)]
pub struct FriendsRoot {
    pub context: FriendsContext,
    /// Where the focus goes back once the drawer closes.
    restore_focus: Option<Entity>,
    panel: Entity,
    /// How far the panel is in: 0 out of the window, 1 in place.
    shown: f32,
    closing: bool,
}

impl FriendsRoot {
    /// Whether the drawer is in place: slid in, and not asked to close. The tests wait for it.
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        !self.closing && self.shown >= 1.0
    }
}

/// The panel of the drawer, at the right edge of the window.
#[derive(Component)]
pub struct FriendsDrawer;

/// Opens the drawer over the main menu or the game, unless it is open. `opener` gets the focus
/// back once it closes: without one, what has the focus now.
#[derive(Event)]
pub struct OpenFriendsPanel {
    pub opener: Option<Entity>,
}

/// Closes the drawer, the focus back where it was.
#[derive(Event)]
pub struct CloseFriendsPanel;

/// The tabs of the board.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Tab {
    #[default]
    Friends,
    Requests,
    Blocked,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Friends, Tab::Requests, Tab::Blocked];

    /// Its label, with how many it holds when that is worth saying.
    fn label(self, view: Option<&FriendsView>) -> String {
        match (self, view) {
            (Tab::Friends, Some(view)) if !view.friends.is_empty() => trf(
                "friends.list.tab_friends_count",
                &[("count", &view.friends.len())],
            ),
            (Tab::Friends, _) => tr("friends.list.tab_friends").to_string(),
            (Tab::Requests, Some(view)) if view.incoming.len() + view.invites.len() > 0 => trf(
                "friends.list.tab_requests_count",
                &[("count", &(view.incoming.len() + view.invites.len()))],
            ),
            (Tab::Requests, _) => tr("friends.list.tab_requests").to_string(),
            (Tab::Blocked, _) => tr("friends.list.tab_blocked").to_string(),
        }
    }
}

/// What a row shows: a friend, an invite to play, a request either way, a player blocked.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Item {
    Friend(Uuid),
    Invite(Uuid),
    Incoming(Uuid),
    Outgoing(Uuid),
    Blocked(Uuid),
}

impl Item {
    fn account(self) -> Uuid {
        match self {
            Item::Friend(id)
            | Item::Invite(id)
            | Item::Incoming(id)
            | Item::Outgoing(id)
            | Item::Blocked(id) => id,
        }
    }
}

/// The row of an item: a card of the list.
#[derive(Component)]
pub struct FriendCard(pub Item);

/// What can be done about an item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Join,
    Invite,
    DeclineInvite,
    Remove,
    Block,
    Accept,
    Decline,
    Cancel,
    Unblock,
}

/// A button of a row, on the item `.0` of the name `.2`: on the row itself (`RowAct`), or among
/// those the selected row unfolds.
#[derive(Component, Clone)]
pub struct PaneAct(pub Item, pub Act, pub String);

/// On a button of the row itself, with its card: it takes Tab only while the card is selected.
#[derive(Component)]
pub struct RowAct(pub Entity);

/// The rank of a button among those of its item: those of the row first, then those unfolded.
#[derive(Component, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ActOrder(usize);

/// The rank of the first button a selected row unfolds.
const UNFOLDED: usize = 16;

/// A button about an item: what it says, what it does, how it looks and whether it can be
/// pressed.
#[derive(Clone, PartialEq, Debug)]
struct ActButton {
    label: String,
    act: Act,
    variant: ButtonVariant,
    enabled: bool,
}

impl ActButton {
    fn new(key: &str, act: Act) -> Self {
        Self {
            label: tr(key).to_string(),
            act,
            variant: ButtonVariant::Default,
            enabled: true,
        }
    }

    fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }
}

/// Whether two sets of buttons do the same and look the same, to their labels and whether they
/// can be pressed: the buttons then stay, and only show what changed.
fn same_buttons(old: &[ActButton], new: &[ActButton]) -> bool {
    old.len() == new.len()
        && old
            .iter()
            .zip(new)
            .all(|(old, new)| old.act == new.act && old.variant == new.variant)
}

/// What can be done about an item: on its row, and once the row is selected.
#[derive(Clone, PartialEq, Debug)]
struct Actions {
    name: String,
    /// The buttons on the row: what is done most.
    row: Vec<ActButton>,
    /// What the selected row says under itself.
    lines: Vec<(String, Color)>,
    /// The buttons the selected row unfolds: the rest.
    more: Vec<ActButton>,
}

/// What a row shows, to build it again only when that changed.
#[derive(Clone, PartialEq, Debug)]
struct CardModel {
    item: Item,
    name: String,
    /// The level after the name: `♦12`.
    level: Option<u32>,
    line: String,
    dot: Option<Color>,
    /// The word at the right end, where a button would be: "Invited".
    tag: Option<(String, Color)>,
    /// The title of the group the row opens, above it.
    heading: Option<String>,
    row: Vec<ActButton>,
}

/// What the selected row unfolds.
#[derive(Clone, PartialEq, Debug)]
struct MoreModel {
    item: Item,
    name: String,
    lines: Vec<(String, Color)>,
    buttons: Vec<ActButton>,
}

/// What the body of the board shows.
#[derive(Clone, PartialEq, Debug)]
enum Body {
    LoggedOut,
    Loading,
    Failed(String),
    Empty(Tab),
    Cards(Vec<CardModel>),
}

/// The board, on the root: the tab shown, the selection, what was shown, and where its parts
/// are.
#[derive(Component)]
struct Board {
    tab: Tab,
    selected: Option<Item>,
    body: Option<Body>,
    /// What the selected row unfolds, once looked at.
    more: Option<Option<MoreModel>>,
    /// What the body and the unfolded part were last made from: the revision of the friends, the
    /// age of their view in seconds and whether logged in. They are looked at again only when
    /// it changes, or the tab or the selection does (`None`).
    stamp: Option<(u64, u64, bool)>,
    /// The labels the tabs show, and the count of friends online.
    labels: Option<(Vec<String>, String)>,
    /// The revision of the friends the labels were made from.
    labels_stamp: Option<u64>,
    parts: Parts,
    /// The part of the selected card that holds what it unfolds.
    more_host: Option<Entity>,
    /// The column of the lines of the unfolded part.
    more_facts: Option<Entity>,
    /// The buttons unfolded, in their model's order.
    more_buttons: Vec<Entity>,
}

#[derive(Clone, Copy)]
struct Parts {
    tabs: Entity,
    online: Entity,
    body: Entity,
    /// The list of the cards, while the body shows cards.
    list: Option<Entity>,
}

/// The parts of a card that show its model, changed in place when it changes.
#[derive(Component, Clone, Copy)]
struct CardParts {
    /// The card's slot in the list: what moves and goes with it.
    slot: Entity,
    list: Entity,
    heading: Entity,
    dot: Entity,
    name: Entity,
    level: Entity,
    line: Entity,
    tag: Entity,
    /// The buttons of the row.
    actions: Entity,
    /// What the card unfolds once selected.
    more: Entity,
}

/// On the name of a row: the whole name, of which the text shows as much as its row has room
/// for (`shorten_names`).
#[derive(Component)]
struct Shortened {
    full: String,
}

/// The texts, colours, backgrounds and boxes changed in place.
#[derive(SystemParam)]
struct Paint<'w, 's> {
    texts: Query<'w, 's, &'static mut Text>,
    colors: Query<'w, 's, &'static mut TextColor>,
    backgrounds: Query<'w, 's, &'static mut BackgroundColor>,
    nodes: Query<'w, 's, &'static mut Node>,
    children: Query<'w, 's, &'static Children>,
}

impl Paint<'_, '_> {
    /// Shows `text` on the text `entity`, in `color` if given.
    fn set(&mut self, entity: Entity, text: &str, color: Option<Color>) {
        if let Ok(mut shown) = self.texts.get_mut(entity) {
            if shown.0 != text {
                shown.0 = text.to_string();
            }
        }
        if let (Some(color), Ok(mut shown)) = (color, self.colors.get_mut(entity)) {
            if shown.0 != color {
                shown.0 = color;
            }
        }
    }

    /// Shows the box `entity`, or leaves it out of the layout.
    fn display(&mut self, entity: Entity, shown: bool) {
        let wanted = if shown { Display::Flex } else { Display::None };
        if let Ok(mut node) = self.nodes.get_mut(entity) {
            if node.display != wanted {
                node.display = wanted;
            }
        }
    }
}

/// The field of a friend's name.
#[derive(Component)]
pub struct AddFriendField;

/// The foot of the drawer in a world of the player's own: what opens it to friends.
#[derive(Component)]
pub struct HostFoot {
    switch: Entity,
    /// The line under the switch, shown while the world opens or is open.
    status: Entity,
    /// The text of that line: the code of the world.
    code: Entity,
    copy: Entity,
}

/// The switch that opens the world to friends.
#[derive(Component)]
pub struct HostSwitch;

/// The button that copies the code of the world open to friends.
#[derive(Component)]
pub struct CopyCodeButton;

/// The button of the settings of the friends, at the foot of the drawer over the menus.
#[derive(Component)]
pub struct FriendSettingsButton;

/// The hint bar of the drawer.
#[derive(Component, Default)]
struct FriendsHints;

const CLOSE_HINT: Hint = Hint {
    keys: "Esc",
    action: "Close",
};

impl ListHints for FriendsHints {
    const CARDS: &'static [Hint] = &[
        Hint {
            keys: "↑↓",
            action: "Choose",
        },
        Hint {
            keys: "Enter",
            action: "Select",
        },
        Hint {
            keys: "Tab",
            action: "Move",
        },
        CLOSE_HINT,
    ];
    const SCREEN: &'static [Hint] = &[
        Hint {
            keys: "Tab",
            action: "Move",
        },
        Hint {
            keys: "←→",
            action: "Tabs",
        },
        Hint {
            keys: "Enter",
            action: "Select",
        },
        CLOSE_HINT,
    ];
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            (refresh_board, label_tabs).chain(),
            follow_focus_with_hints::<FriendsHints>,
            (
                slide,
                shorten_names,
                row_buttons_take_tab_on_the_selected_card,
            ),
            show_hosting,
        )
            .run_if(any_with_component::<FriendsRoot>),
    )
    .add_systems(
        Update,
        (
            friends_key.after(GameSet::UiMode).run_if(not(dialog_open)),
            drop_with_the_screen.run_if(state_changed::<MenuState>),
        ),
    )
    .add_systems(PostUpdate, drop_closed)
    .add_observer(open_panel)
    .add_observer(close_panel)
    .add_observer(act_on_button)
    .add_observer(act_on_enter);
}

/// Whether a dialog shows over the drawer, or the card of the quit (`Quitting`): its keys stand
/// down.
fn dialog_open(
    dialogs: Query<(), Or<(With<DialogRoot>, With<Credits>)>>,
    quitting: Option<Res<Quitting>>,
) -> bool {
    !dialogs.is_empty() || quitting.is_some()
}

/// Where the panel is while `shown` of it is in: it eases out as it comes in place.
fn slide_offset(shown: f32) -> Val2 {
    let out = (1.0 - shown.clamp(0.0, 1.0)).powi(3);
    Val2::new(Val::Percent(100.0 * out), Val::ZERO)
}

/// The veil while `shown` of the panel is in.
fn veil(shown: f32) -> Color {
    theme::bevel_lo().with_alpha(VEIL_ALPHA * shown.clamp(0.0, 1.0))
}

/// Whether the player asked the screen effects to keep still: the drawer then shows and goes at
/// once.
fn motion_reduced(settings: Option<&ViewSettings>) -> bool {
    settings.is_some_and(|settings| settings.reduce_motion)
}

/// Opens the drawer over the main menu or the game, unless it is open.
#[allow(clippy::too_many_arguments)]
fn open_panel(
    open: On<OpenFriendsPanel>,
    roots: Query<(), With<FriendsRoot>>,
    game: Res<State<GameState>>,
    origin: Option<Res<SessionOrigin>>,
    hosting: Option<Res<FriendsHosting>>,
    settings: Option<Res<ViewSettings>>,
    focus: Res<InputFocus>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    if !roots.is_empty() {
        return;
    }
    let context = match game.get() {
        GameState::Game => FriendsContext::Game,
        GameState::Menu => FriendsContext::Menu,
        _ => return,
    };
    // in a world of the player's own, as the game menu offers it
    let host = context == FriendsContext::Game
        && hosting.is_some()
        && origin.as_deref().is_none_or(SessionOrigin::is_world);
    let shown = if motion_reduced(settings.as_deref()) {
        1.0
    } else {
        0.0
    };
    let panel = commands.spawn_empty().id();
    let root = commands
        .spawn((
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr("friends.list.title")),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            BackgroundColor(veil(shown)),
            Visibility::Visible,
            // over the pause menu (5), as the settings
            GlobalZIndex(6),
            TabGroup::modal(),
            FriendsRoot {
                context,
                restore_focus: open.opener.or(focus.get()),
                panel,
                shown,
                closing: false,
            },
            FriendsWatch,
        ))
        .observe(|click: On<Pointer<Click>>, mut commands: Commands| {
            // a click on the veil itself, not on the panel over it
            if click.original_event_target() == click.entity {
                commands.trigger(CloseFriendsPanel);
            }
        })
        .id();
    match context {
        // the cursor is free under it, and the HUD hides (`pause::Overlays`)
        FriendsContext::Game => commands
            .entity(root)
            .insert((UiDialog, DespawnOnExit(GameState::Game))),
        FriendsContext::Menu => commands.entity(root).insert(DespawnOnExit(GameState::Menu)),
    };
    commands.entity(panel).insert((
        FriendsDrawer,
        Node {
            position_type: PositionType::Absolute,
            right: px(0),
            top: px(0),
            bottom: px(HINT_BAR_HEIGHT),
            width: px(DRAWER_WIDTH),
            max_width: percent(100),
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_m()),
            padding: UiRect::all(px(theme::space_l())),
            border: UiRect::left(px(theme::bevel_width())),
            ..default()
        },
        BackgroundColor(theme::panel()),
        BorderColor::all(theme::bevel_hi()),
        UiTransform {
            translation: slide_offset(shown),
            ..UiTransform::IDENTITY
        },
        ChildOf(root),
    ));
    let tabs = build_board(&mut commands, root, panel, (context, host), &assets);
    commands.spawn((list_hint_bar::<FriendsHints>(&assets), ChildOf(root)));
    keep_focus_inside(&mut commands, root, Some(tabs));
}

/// Asks the drawer to close: it slides out, and the focus goes back where it was at once.
fn close_panel(
    _: On<CloseFriendsPanel>,
    mut roots: Query<&mut FriendsRoot>,
    exists: Query<()>,
    settings: Option<Res<ViewSettings>>,
    mut focus: ResMut<InputFocus>,
) {
    for mut root in &mut roots {
        if root.closing {
            continue;
        }
        root.closing = true;
        if motion_reduced(settings.as_deref()) {
            root.shown = 0.0;
        }
        match root.restore_focus.filter(|&e| exists.contains(e)) {
            Some(opener) => focus.set(opener, FocusCause::Navigated),
            None => focus.clear(),
        }
    }
}

/// Slides the panel in, or out once asked to close, the veil with it. The clock is the real
/// one: the game's stands still while a solo world is paused.
fn slide(
    time: Res<Time<Real>>,
    mut roots: Query<(&mut FriendsRoot, &mut BackgroundColor)>,
    mut panels: Query<&mut UiTransform>,
) {
    for (mut root, mut scrim) in &mut roots {
        let target = if root.closing { 0.0 } else { 1.0 };
        if root.shown == target {
            continue;
        }
        let step = time.delta_secs() / SLIDE_SECS;
        root.shown = if root.closing {
            (root.shown - step).max(0.0)
        } else {
            (root.shown + step).min(1.0)
        };
        scrim.0 = veil(root.shown);
        if let Ok(mut transform) = panels.get_mut(root.panel) {
            transform.translation = slide_offset(root.shown);
        }
    }
}

/// Removes the drawer that slid out. After the frame: the Escape that closed it must not reach
/// the screen behind, which looks for the drawer.
fn drop_closed(roots: Query<(Entity, &FriendsRoot)>, mut commands: Commands) {
    for (entity, root) in &roots {
        if root.closing && root.shown <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

/// Removes the drawer over a screen of the menus that is left.
fn drop_with_the_screen(roots: Query<(Entity, &FriendsRoot)>, mut commands: Commands) {
    for (entity, root) in &roots {
        if root.context == FriendsContext::Menu {
            commands.entity(entity).despawn();
        }
    }
}

/// The key of the friends opens the drawer, over the lists of the menus and during a game (over
/// the game itself or its menu), and closes it; Escape closes it too.
#[allow(clippy::too_many_arguments)]
fn friends_key(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    (game, menu): (Res<State<GameState>>, Res<State<MenuState>>),
    ui_mode: Option<Res<UIMode>>,
    roots: Query<&FriendsRoot>,
    typing: Query<(), With<EditableText>>,
    pause: Query<(), With<PauseMenu>>,
    parents: Query<&ChildOf>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    // a field takes its keys, Escape included (`Cancel`)
    if focus.get().is_some_and(|entity| typing.contains(entity)) {
        return;
    }
    let key = is_action_just_pressed(GameAction::OpenFriends, &keys, &key_map);
    if !roots.is_empty() {
        if key || is_action_just_pressed(GameAction::Escape, &keys, &key_map) {
            commands.trigger(CloseFriendsPanel);
        }
        return;
    }
    if !key {
        return;
    }
    let can_open = match game.get() {
        GameState::Game => {
            let in_pause_menu = std::iter::successors(focus.get(), |&entity| {
                parents.get(entity).ok().map(ChildOf::parent)
            })
            .any(|entity| pause.contains(entity));
            in_pause_menu || ui_mode.is_some_and(|mode| *mode == UIMode::Closed)
        }
        GameState::Menu => matches!(
            menu.get(),
            MenuState::Main
                | MenuState::Solo
                | MenuState::Multi
                | MenuState::Hosted
                | MenuState::Skins
        ),
        _ => false,
    };
    if can_open {
        commands.trigger(OpenFriendsPanel { opener: None });
    }
}

/// Makes `control`, a button or a tab, as small as the drawer needs: less room around a smaller
/// label.
fn shrink(world: &mut World, control: Entity, padding: UiRect) {
    let Ok(mut entity) = world.get_entity_mut(control) else {
        return;
    };
    if let Some(mut node) = entity.get_mut::<Node>() {
        node.padding = padding;
    }
    let children: Vec<Entity> = entity
        .get::<Children>()
        .map(|children| children.to_vec())
        .unwrap_or_default();
    for child in children {
        if let Some(mut font) = world.get_mut::<TextFont>(child) {
            font.font_size = px(theme::font_s()).into();
        }
    }
}

/// A button of the drawer: `button`, smaller.
fn small_button(
    commands: &mut Commands,
    label: &str,
    variant: ButtonVariant,
    font: &Handle<Font>,
) -> Entity {
    let entity = commands.spawn(button(label, variant, font.clone())).id();
    commands.queue(move |world: &mut World| {
        let padding = UiRect::axes(px(theme::space_s()), px(theme::space_xs()));
        shrink(world, entity, padding);
    });
    entity
}

/// Builds the board in the panel: the title and Close, the tabs, the field of a friend's name,
/// the body and the foot. Returns the tab bar.
fn build_board(
    commands: &mut Commands,
    root: Entity,
    panel: Entity,
    (context, host): (FriendsContext, bool),
    assets: &AssetServer,
) -> Entity {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let title = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(panel),
            children![text(
                tr("friends.list.title"),
                theme::font_l(),
                theme::text(),
                &font
            )],
        ))
        .id();
    let online = commands
        .spawn((
            text("", theme::font_s(), theme::muted(), &font),
            ChildOf(title),
        ))
        .id();
    commands.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(title),
    ));
    let close = small_button(
        commands,
        tr("friends.list.close"),
        ButtonVariant::Default,
        &font,
    );
    commands.entity(close).insert((
        ChildOf(title),
        observe(|_: On<Activate>, mut commands: Commands| {
            commands.trigger(CloseFriendsPanel);
        }),
    ));
    let labels = Tab::ALL.map(|tab| tab.label(None));
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    let tabs = spawn_tabs(
        commands,
        &Tabs {
            label: tr("friends.list.title"),
            tabs: &labels,
            selected: 0,
        },
        font.clone(),
    );
    commands
        .entity(tabs)
        .insert((AutoFocus, ChildOf(panel)))
        .observe(choose_tab);
    // three tabs with their counts in the width of the drawer
    commands.queue(move |world: &mut World| {
        let bar: Vec<Entity> = world
            .get::<Children>(tabs)
            .map(|children| children.to_vec())
            .unwrap_or_default();
        let padding = UiRect::axes(px(theme::space_s()), px(theme::space_xs() * 1.5));
        for tab in bar {
            shrink(world, tab, padding);
        }
    });
    // the field of a friend's name, and its button
    let add = commands
        .spawn((
            Node {
                align_items: AlignItems::FlexStart,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let field = spawn_text_field(
        commands,
        &TextField {
            label: tr("friends.list.add_field"),
            placeholder: tr("friends.list.add_placeholder"),
            max_characters: Some(USERNAME_LENGTH),
            font: font.clone(),
            font_size: theme::font_s(),
            reserve_error: true,
        },
    );
    commands.entity(field.root).insert(ChildOf(add));
    commands
        .entity(field.root)
        .entry::<Node>()
        .and_modify(|mut node| {
            // what the button leaves of the row
            node.flex_grow = 1.0;
            node.flex_basis = px(0);
            node.min_width = px(0);
        });
    commands
        .entity(field.input)
        .insert(AddFriendField)
        .observe(|submit: On<Submit>, mut adding: Adding| {
            adding.send(submit.entity, &submit.value);
        })
        .observe(|_: On<Cancel>, mut commands: Commands| {
            commands.trigger(CloseFriendsPanel);
        });
    let input = field.input;
    let send = small_button(
        commands,
        tr("friends.list.add_button"),
        ButtonVariant::Default,
        &font,
    );
    commands.entity(send).insert((
        ChildOf(add),
        observe(
            move |_: On<Activate>, texts: Query<&EditableText>, mut adding: Adding| {
                let name = value_of(&texts, input);
                adding.send(input, &name);
            },
        ),
    ));
    let body = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                min_height: px(0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    match (context, host) {
        (FriendsContext::Menu, _) => {
            let settings = small_button(
                commands,
                tr("friends.list.settings"),
                ButtonVariant::Default,
                &font,
            );
            commands.entity(settings).insert((
                FriendSettingsButton,
                ChildOf(panel),
                observe(open_settings),
            ));
            commands
                .entity(settings)
                .entry::<Node>()
                .and_modify(|mut node| node.align_self = AlignSelf::FlexStart);
        }
        (FriendsContext::Game, true) => build_host_foot(commands, panel, &font),
        // on a server, the world is not the player's to open
        (FriendsContext::Game, false) => {}
    }
    commands.entity(root).insert(Board {
        tab: Tab::Friends,
        selected: None,
        body: None,
        more: None,
        stamp: None,
        labels: None,
        labels_stamp: None,
        parts: Parts {
            tabs,
            online,
            body,
            list: None,
        },
        more_host: None,
        more_facts: None,
        more_buttons: Vec::new(),
    });
    tabs
}

/// Builds the foot of the drawer in a world of the player's own: the switch that opens it to
/// friends and, under it while it is open, its code and the button that copies it.
fn build_host_foot(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    let foot = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                row_gap: px(theme::space_s()),
                padding: UiRect::all(px(theme::space_m())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::slot()),
            sunken_bevel(),
            ChildOf(panel),
        ))
        .id();
    let label = tr("friends.host.label");
    let top = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(foot),
            children![(
                Node {
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    min_width: px(0),
                    ..default()
                },
                children![text(label, theme::font_s(), theme::text(), font)],
            )],
        ))
        .id();
    let switch = commands
        .spawn((switch(label, false), HostSwitch, ChildOf(top)))
        .observe(
            |change: On<SwitchChange>,
             mut controls: HostingControls,
             assets: Res<AssetServer>,
             mut commands: Commands| {
                let open = controls
                    .hosting()
                    .is_some_and(|hosting| !matches!(hosting, FriendsHosting::Closed));
                // the switch follows the world (`show_hosting`): while it opens, it stays on
                if change.value != open {
                    controls.act(HostingAction::Toggle, &mut commands, &assets);
                }
            },
        )
        .id();
    let status = commands
        .spawn((
            Node {
                display: Display::None,
                align_items: AlignItems::Center,
                column_gap: px(theme::space_m()),
                ..default()
            },
            ChildOf(foot),
        ))
        .id();
    let code_box = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                ..default()
            },
            ChildOf(status),
        ))
        .id();
    let code = commands
        .spawn((
            text("", theme::font_m(), theme::accent(), font),
            ChildOf(code_box),
        ))
        .id();
    let copy = small_button(commands, tr("friends.copy"), ButtonVariant::Default, font);
    commands.entity(copy).insert((
        CopyCodeButton,
        ChildOf(status),
        observe(
            |_: On<Activate>,
             mut controls: HostingControls,
             assets: Res<AssetServer>,
             mut commands: Commands| {
                controls.act(HostingAction::CopyCode, &mut commands, &assets);
            },
        ),
    ));
    commands.entity(foot).insert(HostFoot {
        switch,
        status,
        code,
        copy,
    });
}

/// Keeps the foot of a world in step with whether it is open to friends: the switch, and under
/// it "Inviting..." while it opens, then its code and the button that copies it.
fn show_hosting(
    hosting: Option<Res<FriendsHosting>>,
    feet: Query<&HostFoot>,
    mut switches: Query<&mut Switch>,
    mut paint: Paint,
    mut tab_stops: Query<&mut TabIndex>,
) {
    let Some(hosting) = hosting else {
        return;
    };
    for foot in &feet {
        let on = !matches!(*hosting, FriendsHosting::Closed);
        if let Ok(mut switch) = switches.get_mut(foot.switch) {
            if switch.value != on {
                switch.value = on;
            }
        }
        let line = match &*hosting {
            FriendsHosting::Closed => None,
            FriendsHosting::Opening(_) => Some(tr("friends.opening").to_string()),
            FriendsHosting::Open { code, .. } => Some(trf("friends.code", &[("code", code)])),
        };
        paint.display(foot.status, line.is_some());
        paint.set(foot.code, line.as_deref().unwrap_or_default(), None);
        let copies = hosting.code().is_some();
        paint.display(foot.copy, copies);
        // a hidden button would still take Tab
        let stop = if copies { 0 } else { -1 };
        if let Ok(mut index) = tab_stops.get_mut(foot.copy) {
            if index.0 != stop {
                index.0 = stop;
            }
        }
    }
}

/// Shows the tab chosen.
fn choose_tab(change: On<TabChange>, mut boards: Query<&mut Board>) {
    for mut board in &mut boards {
        if board.parts.tabs == change.entity {
            board.tab = Tab::ALL[change.index];
            board.selected = None;
            board.body = None;
            board.stamp = None;
        }
    }
}

/// What the body shows on `tab`.
fn body_of(
    logged_in: bool,
    view: Option<&FriendsView>,
    error: Option<&str>,
    (tab, in_game): (Tab, bool),
) -> Body {
    if !logged_in {
        return Body::LoggedOut;
    }
    let Some(view) = view else {
        return match error {
            Some(error) => Body::Failed(error.to_string()),
            None => Body::Loading,
        };
    };
    let cards = cards_of(view, tab, in_game);
    if cards.is_empty() {
        Body::Empty(tab)
    } else {
        Body::Cards(cards)
    }
}

/// `view` as it is `age` seconds after it came: its times counted on, the invites expired since
/// gone.
fn aged(view: &FriendsView, age: u64) -> FriendsView {
    let mut view = view.clone();
    if age == 0 {
        return view;
    }
    for friend in &mut view.friends {
        if let Presence::Offline {
            seen_secs: Some(secs),
        } = &mut friend.presence
        {
            *secs += age;
        }
    }
    for request in view.incoming.iter_mut().chain(view.outgoing.iter_mut()) {
        request.sent_secs += age;
    }
    for invite in &mut view.invites {
        invite.sent_secs += age;
        invite.expires_secs = invite.expires_secs.saturating_sub(age);
    }
    view.invites.retain(|invite| invite.expires_secs > 0);
    view
}

/// Whether `friend` invites the player to play.
fn invites(view: &FriendsView, friend: &Friend) -> bool {
    view.invites
        .iter()
        .any(|invite| invite.from.account == friend.account)
}

/// The groups of the Friends tab, in their order, with the key of their title: those who invite
/// the player, those online, those offline.
const GROUPS: [&str; 3] = [
    "friends.list.invites_you",
    "friends.list.group_online",
    "friends.list.group_offline",
];

/// The group of `friend`, as an index of `GROUPS`.
fn group_of(view: &FriendsView, friend: &Friend) -> usize {
    if invites(view, friend) {
        0
    } else if friend.is_online() {
        1
    } else {
        2
    }
}

/// The cards of `tab`: the friends by group, as the hub sorts them in each, the first of a
/// group under its title; the invites, then the requests received, then those sent; the
/// players blocked.
fn cards_of(view: &FriendsView, tab: Tab, in_game: bool) -> Vec<CardModel> {
    let row = |item| {
        actions_of(view, item, in_game)
            .map(|actions| actions.row)
            .unwrap_or_default()
    };
    match tab {
        Tab::Friends => {
            let mut friends: Vec<(usize, &Friend)> = view
                .friends
                .iter()
                .map(|friend| (group_of(view, friend), friend))
                .collect();
            // a stable sort: the order of the hub inside a group
            friends.sort_by_key(|(group, _)| *group);
            let mut last = None;
            friends
                .into_iter()
                .map(|(group, friend)| {
                    let heading = (last != Some(group)).then(|| tr(GROUPS[group]).to_uppercase());
                    last = Some(group);
                    let item = Item::Friend(friend.account);
                    let row = row(item);
                    // invited, and nothing to press on the row: the row says so
                    let invited =
                        in_game && row.is_empty() && view.invited.contains(&friend.account);
                    CardModel {
                        item,
                        name: friend.name.clone(),
                        level: friend.level,
                        line: presence_line(&friend.presence),
                        dot: Some(Dot::of(friend).color()),
                        tag: invited
                            .then(|| (tr("friends.list.invited").to_string(), theme::muted())),
                        heading,
                        row,
                    }
                })
                .collect()
        }
        Tab::Requests => {
            let invites = view.invites.iter().map(|invite| {
                let item = Item::Invite(invite.from.account);
                CardModel {
                    item,
                    name: invite.from.name.clone(),
                    level: None,
                    line: trf(
                        "friends.list.invite_line",
                        &[("place", &presence_line(&invite.place))],
                    ),
                    dot: Some(theme::accent()),
                    tag: None,
                    heading: None,
                    row: row(item),
                }
            });
            let incoming = view.incoming.iter().map(|request| {
                let item = Item::Incoming(request.player.account);
                CardModel {
                    item,
                    name: request.player.name.clone(),
                    level: None,
                    line: trf(
                        "friends.list.incoming_line",
                        &[("ago", &ago(request.sent_secs))],
                    ),
                    dot: None,
                    tag: None,
                    heading: None,
                    row: row(item),
                }
            });
            let outgoing = view.outgoing.iter().map(|request| {
                let item = Item::Outgoing(request.player.account);
                CardModel {
                    item,
                    name: request.player.name.clone(),
                    level: None,
                    line: trf(
                        "friends.list.outgoing_line",
                        &[("ago", &ago(request.sent_secs))],
                    ),
                    dot: None,
                    tag: None,
                    heading: None,
                    row: row(item),
                }
            });
            invites.chain(incoming).chain(outgoing).collect()
        }
        Tab::Blocked => view
            .blocked
            .iter()
            .map(|player| {
                let item = Item::Blocked(player.account);
                CardModel {
                    item,
                    name: player.name.clone(),
                    level: None,
                    line: tr("friends.list.blocked_line").to_string(),
                    dot: None,
                    tag: None,
                    heading: None,
                    row: row(item),
                }
            })
            .collect(),
    }
}

/// What can be done about `item`. What is done most is on the row: joining a friend who invites,
/// inviting one who is online during a game (where a friend can join the player) and joining
/// one from the menus, answering a request, unblocking. The rest waits for the row to be
/// selected.
fn actions_of(view: &FriendsView, item: Item, in_game: bool) -> Option<Actions> {
    let account = item.account();
    let invite = view
        .invites
        .iter()
        .find(|invite| invite.from.account == account);
    let mut row = Vec::new();
    let mut lines = Vec::new();
    let mut more = Vec::new();
    let name = match item {
        Item::Friend(_) => {
            let friend = view.friends.iter().find(|f| f.account == account)?;
            let join = ActButton::new("friends.list.join", Act::Join).primary();
            let invited = view.invited.contains(&account);
            let again = ActButton::new("friends.list.invite_again", Act::Invite);
            if let Some(invite) = invite {
                lines.push((
                    trf(
                        "friends.list.invites_you_left",
                        &[("time", &left(invite.expires_secs))],
                    ),
                    theme::accent(),
                ));
                row.push(join);
                more.push(ActButton::new(
                    "friends.list.decline_invite",
                    Act::DeclineInvite,
                ));
                if in_game && friend.is_online() {
                    more.push(if invited {
                        again
                    } else {
                        ActButton::new("friends.list.invite", Act::Invite)
                    });
                }
            } else if in_game {
                if friend.is_online() {
                    if invited {
                        more.push(again);
                    } else {
                        row.push(ActButton::new("friends.list.invite", Act::Invite));
                    }
                }
                if friend.joinable {
                    more.push(join);
                }
            } else if friend.joinable {
                row.push(join);
            }
            more.push(ActButton::new("friends.list.remove", Act::Remove));
            more.push(ActButton::new("friends.list.block", Act::Block));
            friend.name.clone()
        }
        Item::Invite(_) => {
            let invite = invite?;
            lines.push((
                trf("friends.list.left", &[("time", &left(invite.expires_secs))]),
                theme::accent(),
            ));
            row.push(ActButton::new("friends.list.join", Act::Join).primary());
            row.push(ActButton::new("friends.list.decline", Act::DeclineInvite));
            invite.from.name.clone()
        }
        Item::Incoming(_) => {
            let request = view.incoming.iter().find(|r| r.player.account == account)?;
            row.push(ActButton::new("friends.list.accept", Act::Accept).primary());
            row.push(ActButton::new("friends.list.decline", Act::Decline));
            more.push(ActButton::new("friends.list.block", Act::Block));
            request.player.name.clone()
        }
        Item::Outgoing(_) => {
            let request = view.outgoing.iter().find(|r| r.player.account == account)?;
            row.push(ActButton::new("common.cancel", Act::Cancel));
            request.player.name.clone()
        }
        Item::Blocked(_) => {
            let player = view.blocked.iter().find(|p| p.account == account)?;
            row.push(ActButton::new("friends.list.unblock", Act::Unblock));
            player.name.clone()
        }
    };
    Some(Actions {
        name,
        row,
        lines,
        more,
    })
}

/// What the row of `item` unfolds once selected, if anything.
fn more_of(view: &FriendsView, item: Item, in_game: bool) -> Option<MoreModel> {
    let actions = actions_of(view, item, in_game)?;
    if actions.lines.is_empty() && actions.more.is_empty() {
        return None;
    }
    Some(MoreModel {
        item,
        name: actions.name,
        lines: actions.lines,
        buttons: actions.more,
    })
}

/// What `refresh_board` reads of the buttons and the cards.
#[derive(SystemParam)]
struct Shown<'w, 's> {
    cards: Query<'w, 's, (Entity, &'static FriendCard, &'static CardParts)>,
    acts: Query<'w, 's, (&'static PaneAct, Has<RowAct>)>,
}

/// Shows what changed in the body and under the selected row, in place: a card keeps its
/// entity, and with it its hover and the focus, and the list its scroll, while its item shows;
/// its buttons stay while they do the same. Looked at only when the friends, the age of their
/// view, the account, the tab or the selection changed.
fn refresh_board(
    mut boards: Query<(&mut Board, &FriendsRoot)>,
    friends: Res<Friends>,
    account: Res<Account>,
    shown: Shown,
    mut list_focus: ListFocus,
    mut paint: Paint,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let logged_in = matches!(*account, Account::LoggedIn(_));
    let age = friends.age_secs();
    let stamp = (friends.revision(), age, logged_in);
    let mut aged_view: Option<Option<FriendsView>> = None;
    for (mut board, root) in &mut boards {
        // sliding out: the focus left it for good
        if root.closing || board.stamp == Some(stamp) {
            continue;
        }
        board.stamp = Some(stamp);
        let view = aged_view
            .get_or_insert_with(|| friends.view().map(|view| aged(view, age)))
            .as_ref();
        let font: Handle<Font> = assets.load(FONT_PATH);
        let in_game = root.context == FriendsContext::Game;
        let body = body_of(logged_in, view, friends.error(), (board.tab, in_game));
        let focused = list_focus.focus.get();
        let on_card = focused.is_some_and(|focused| shown.cards.contains(focused));
        // the button that has the focus: what it does, about what, and whether on the row
        let on_button = focused
            .and_then(|focused| shown.acts.get(focused).ok())
            .map(|(act, on_row)| (act.0, act.1, on_row));
        let mut lost_focus = false;
        let mut refocus = None;
        let mut selected = None;
        match (board.body.take(), &body, board.parts.list) {
            (Some(Body::Cards(old)), Body::Cards(new), Some(list)) => {
                let mut chosen = board.selected;
                let updated = update_cards(
                    &mut commands,
                    &mut paint,
                    (&shown.cards, list, focused),
                    (&old, new),
                    (&mut chosen, on_button.filter(|button| button.2)),
                    &font,
                );
                board.selected = chosen;
                selected = updated.selected;
                refocus = updated.refocus;
                lost_focus |= updated.lost_focus;
            }
            (old, _, _) if old.as_ref() != Some(&body) => {
                lost_focus |= on_card || on_button.is_some();
                let cards = match &body {
                    Body::Cards(cards) => cards.as_slice(),
                    _ => &[],
                };
                if !cards.iter().any(|card| Some(card.item) == board.selected) {
                    board.selected = None;
                }
                let built = show_body(
                    &mut commands,
                    (board.parts.body, &body, board.selected),
                    root.context,
                    &font,
                );
                board.parts.list = built.list;
                selected = built.selected;
            }
            _ => {}
        }
        board.body = Some(body);
        // what the selected row unfolds, in the card selected now
        let more = match (view, board.selected) {
            (Some(view), Some(item)) => more_of(view, item, in_game),
            _ => None,
        };
        let host = selected.map(|(_, parts)| parts.more);
        let on_more = focused.is_some_and(|focused| board.more_buttons.contains(&focused));
        if board.more_host != host {
            if let Some(old) = board.more_host.take() {
                commands.queue(move |world: &mut World| fold(world, old));
            }
            board.more_host = host;
            board.more = None;
            board.more_facts = None;
            board.more_buttons.clear();
            lost_focus |= on_more;
        }
        if board.more.as_ref() != Some(&more) {
            if let Some(host) = host {
                let old = board.more.take().flatten();
                match (&old, &more, board.more_facts) {
                    (Some(old), Some(new), Some(facts))
                        if old.item == new.item && same_buttons(&old.buttons, &new.buttons) =>
                    {
                        show_facts(&mut commands, facts, new, &font);
                        relabel(
                            &mut commands,
                            &board.more_buttons,
                            (&old.buttons, &new.buttons),
                            (old.name != new.name).then_some((new.item, new.name.as_str())),
                        );
                    }
                    _ => {
                        let (facts, buttons) = show_more(&mut commands, host, more.as_ref(), &font);
                        // the focus goes to the button that does the same, if any
                        if on_more {
                            let again = on_button.and_then(|(_, act, _)| {
                                let index = more
                                    .as_ref()?
                                    .buttons
                                    .iter()
                                    .position(|button| button.act == act)?;
                                buttons.get(index).copied()
                            });
                            match again {
                                Some(button) => refocus = Some(button),
                                None => lost_focus = true,
                            }
                        }
                        board.more_facts = facts;
                        board.more_buttons = buttons;
                    }
                }
            }
            board.more = Some(more);
        }
        if let Some(button) = refocus {
            list_focus.focus.set(button, FocusCause::Navigated);
        } else if lost_focus {
            // what had the focus is gone: it goes to the card selected, or to the tabs
            match selected {
                Some((card, _)) => list_focus.set(card, true),
                None => list_focus.set(board.parts.tabs, false),
            }
        }
    }
}

/// Folds the card whose part `more` showed what it unfolded, if it is still there.
fn fold(world: &mut World, more: Entity) {
    let Ok(mut entity) = world.get_entity_mut(more) else {
        return;
    };
    entity.despawn_related::<Children>();
    if let Some(mut node) = entity.get_mut::<Node>() {
        node.display = Display::None;
    }
}

/// What `update_cards` did.
struct Updated {
    /// The card selected, with its parts.
    selected: Option<(Entity, CardParts)>,
    /// Whether what had the focus went, and nothing took its place.
    lost_focus: bool,
    /// The button built in place of the one that had the focus.
    refocus: Option<Entity>,
}

/// Brings the cards of `list` from `old` to `new` in place: the cards of the items still there
/// keep their entity and show their new texts and buttons, those gone go, those new come, in
/// the order of `new`. A selection gone is no more. `on_row` is the button of a row that has
/// the focus.
fn update_cards(
    commands: &mut Commands,
    paint: &mut Paint,
    (cards, list, focused): (
        &Query<(Entity, &FriendCard, &CardParts)>,
        Entity,
        Option<Entity>,
    ),
    (old, new): (&[CardModel], &[CardModel]),
    (selected, on_row): (&mut Option<Item>, Option<(Item, Act, bool)>),
    font: &Handle<Font>,
) -> Updated {
    let mut shown: HashMap<Item, (Entity, CardParts)> = cards
        .iter()
        .filter(|(_, _, parts)| parts.list == list)
        .map(|(entity, card, parts)| (card.0, (entity, *parts)))
        .collect();
    let before: HashMap<Item, &CardModel> = old.iter().map(|model| (model.item, model)).collect();
    let mut slots = Vec::with_capacity(new.len());
    let mut entities = HashMap::new();
    let mut updated = Updated {
        selected: None,
        lost_focus: false,
        refocus: None,
    };
    for model in new {
        let (card, parts) = match shown.remove(&model.item) {
            Some((card, parts)) => {
                let was = before.get(&model.item).copied();
                if was != Some(model) {
                    let rebuilt = paint_card(commands, paint, (card, &parts), was, model, font);
                    // the buttons of the row were built again: the focus follows what it did
                    if let (Some(buttons), Some((_, act, _))) =
                        (rebuilt, on_row.filter(|button| button.0 == model.item))
                    {
                        let again = model.row.iter().position(|button| button.act == act);
                        match again.and_then(|index| buttons.get(index)) {
                            Some(&button) => updated.refocus = Some(button),
                            None => updated.lost_focus = true,
                        }
                    }
                }
                (card, parts)
            }
            None => spawn_card(commands, list, model, font),
        };
        slots.push(parts.slot);
        entities.insert(model.item, (card, parts));
    }
    for (item, (card, parts)) in shown {
        updated.lost_focus |=
            focused == Some(card) || on_row.is_some_and(|button| button.0 == item);
        commands.entity(parts.slot).despawn();
    }
    // new cards come at the end: the list is ordered again only if that is not where they go
    let kept = old.iter().map(|model| model.item);
    let added = new.iter().map(|model| model.item);
    let natural: Vec<Item> = kept
        .filter(|item| entities.contains_key(item))
        .chain(added.filter(|item| !before.contains_key(item)))
        .collect();
    if !natural
        .iter()
        .copied()
        .eq(new.iter().map(|model| model.item))
    {
        commands.entity(list).replace_children(&slots);
    }
    if !new.iter().any(|model| Some(model.item) == *selected) {
        *selected = None;
    }
    updated.selected = selected.and_then(|item| entities.get(&item).copied());
    updated
}

/// Shows `model` on the card `card`, which showed `was`. Returns the buttons of its row when
/// they were built again.
fn paint_card(
    commands: &mut Commands,
    paint: &mut Paint,
    (card, parts): (Entity, &CardParts),
    was: Option<&CardModel>,
    model: &CardModel,
    font: &Handle<Font>,
) -> Option<Vec<Entity>> {
    let renamed = was.is_none_or(|was| was.name != model.name);
    if renamed {
        commands
            .entity(card)
            .insert(AccessibleLabel::new(model.name.clone()));
    }
    let level = model.level.map(level_label).unwrap_or_default();
    paint.set(parts.level, &level, None);
    paint.set(parts.line, &model.line, None);
    let (tag, color) = model.tag.clone().unwrap_or((String::new(), theme::muted()));
    paint.set(parts.tag, &tag, Some(color));
    paint.set(
        parts.heading,
        model.heading.as_deref().unwrap_or_default(),
        None,
    );
    paint.display(parts.heading, model.heading.is_some());
    if let Ok(mut dot) = paint.backgrounds.get_mut(parts.dot) {
        let color = model.dot.unwrap_or(Color::NONE);
        if dot.0 != color {
            dot.0 = color;
        }
    }
    let old_row = was.map(|was| was.row.as_slice()).unwrap_or_default();
    let stays = was.is_some() && same_buttons(old_row, &model.row);
    let rebuilt = if stays {
        let buttons: Vec<Entity> = paint
            .children
            .get(parts.actions)
            .map(|children| children.to_vec())
            .unwrap_or_default();
        relabel(
            commands,
            &buttons,
            (old_row, &model.row),
            renamed.then_some((model.item, model.name.as_str())),
        );
        None
    } else {
        commands.entity(parts.actions).despawn_related::<Children>();
        Some(spawn_row_buttons(
            commands,
            (card, parts.actions),
            model,
            font,
        ))
    };
    // the whole name again, cut anew to the room the row now leaves it
    if renamed || rebuilt.is_some() || was.is_none_or(|was| was.tag != model.tag) {
        paint.set(parts.name, &model.name, None);
        commands.entity(parts.name).insert(Shortened {
            full: model.name.clone(),
        });
    }
    rebuilt
}

/// What `show_body` built.
struct Built {
    list: Option<Entity>,
    selected: Option<(Entity, CardParts)>,
}

/// Shows `body` in place of what the body showed: the cards, the one of `selected` selected, or
/// what the tab says instead.
fn show_body(
    commands: &mut Commands,
    (entity, body, selected): (Entity, &Body, Option<Item>),
    context: FriendsContext,
    font: &Handle<Font>,
) -> Built {
    let nothing = Built {
        list: None,
        selected: None,
    };
    commands.entity(entity).despawn_related::<Children>();
    let cards = match body {
        Body::Cards(cards) => cards,
        Body::LoggedOut => {
            let notice = show_notice(
                commands,
                entity,
                (tr("friends.list.logged_out"), "", theme::muted()),
                font,
            );
            if context == FriendsContext::Menu {
                commands.spawn((
                    button(
                        tr("friends.list.log_in"),
                        ButtonVariant::Primary,
                        font.clone(),
                    ),
                    ChildOf(notice),
                    observe(|_: On<Activate>, mut next: ResMut<NextDialog>| {
                        next.0 = Some(Screen::Account);
                    }),
                ));
            } else {
                commands.spawn((
                    text(
                        tr("friends.list.log_in_from_menu"),
                        theme::font_s(),
                        theme::muted(),
                        font,
                    ),
                    ChildOf(notice),
                ));
            }
            return nothing;
        }
        Body::Loading => {
            show_notice(
                commands,
                entity,
                (tr("friends.list.loading"), "", theme::muted()),
                font,
            );
            return nothing;
        }
        Body::Failed(error) => {
            show_notice(
                commands,
                entity,
                (tr("friends.list.failed"), error, theme::danger()),
                font,
            );
            return nothing;
        }
        Body::Empty(tab) => {
            let (title, line) = match tab {
                Tab::Friends => (
                    "friends.list.empty_friends",
                    "friends.list.empty_friends_line",
                ),
                Tab::Requests => (
                    "friends.list.empty_requests",
                    "friends.list.empty_requests_line",
                ),
                Tab::Blocked => (
                    "friends.list.empty_blocked",
                    "friends.list.empty_blocked_line",
                ),
            };
            let notice = show_notice(
                commands,
                entity,
                (tr(title), tr(line), theme::muted()),
                font,
            );
            // no friend yet: where they can be joined, once they are
            if *tab == Tab::Friends {
                commands.spawn((
                    text(
                        tr("friends.list.empty_friends_where"),
                        theme::font_s(),
                        theme::muted(),
                        font,
                    ),
                    ChildOf(notice),
                ));
            }
            return nothing;
        }
    };
    let scroll = spawn_scroll_list(commands, WheelStep::Px(WHEEL_STEP));
    commands.entity(scroll.frame).insert(ChildOf(entity));
    commands
        .entity(scroll.list)
        .insert((
            AccessibilityNode(accesskit::Node::new(Role::ListBox)),
            AccessibleLabel::new(tr("friends.list.title")),
        ))
        .observe(select_card);
    let mut chosen = None;
    for model in cards {
        let (card, parts) = spawn_card(commands, scroll.list, model, font);
        if Some(model.item) == selected {
            // the list sends no `CardSelected` for a card selected here
            commands.entity(card).insert((Selected, TabIndex(0)));
            chosen = Some((card, parts));
        }
    }
    Built {
        list: Some(scroll.list),
        selected: chosen,
    }
}

/// The empty state of the body: `title`, and `line` under it in `color`.
fn show_notice(
    commands: &mut Commands,
    body: Entity,
    (title, line, color): (&str, &str, Color),
    font: &Handle<Font>,
) -> Entity {
    let notice = commands
        .spawn((
            ListEmpty,
            Node {
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_m()),
                padding: UiRect::all(px(theme::space_l())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::slot()),
            sunken_bevel(),
            ChildOf(body),
            children![text(title, theme::font_m(), theme::text(), font)],
        ))
        .id();
    if !line.is_empty() {
        commands.spawn((text(line, theme::font_s(), color, font), ChildOf(notice)));
    }
    notice
}

/// A text of a row that stays on one line: the name, which is cut instead, and the level.
fn one_line(content: &str, size: f32, color: Color, font: &Handle<Font>) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
        TextLayout::linebreak(LineBreak::NoWrap),
    )
}

/// Spawns the card of `model` at the end of `list`, and returns it with its parts: the title of
/// its group above it, then its row (the dot, the name over where the friend is, the buttons),
/// and under the row what it unfolds once selected.
fn spawn_card(
    commands: &mut Commands,
    list: Entity,
    model: &CardModel,
    font: &Handle<Font>,
) -> (Entity, CardParts) {
    let (slot, card) = spawn_list_card_in_slot(commands, list, &model.name);
    // the card stays the first child of its slot, where the list looks for it: the title of
    // the group comes after it, and shows above
    commands
        .entity(slot)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.flex_direction = FlexDirection::ColumnReverse;
        });
    let heading = commands
        .spawn((
            text(
                model.heading.as_deref().unwrap_or_default(),
                theme::font_s(),
                theme::muted(),
                font,
            ),
            Node {
                display: if model.heading.is_some() {
                    Display::Flex
                } else {
                    Display::None
                },
                margin: UiRect {
                    top: px(theme::space_s()),
                    bottom: px(theme::space_s()),
                    ..default()
                },
                ..default()
            },
            ChildOf(slot),
        ))
        .id();
    commands
        .entity(card)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.flex_direction = FlexDirection::Column;
            node.align_items = AlignItems::Stretch;
            node.padding = UiRect::all(px(theme::space_s()));
            node.row_gap = px(theme::space_s());
        });
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    // the dot, or as much room, so that the names line up
    let dot = commands
        .spawn((
            Node {
                width: px(DOT_SIDE),
                height: px(DOT_SIDE),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(model.dot.unwrap_or(Color::NONE)),
            ChildOf(row),
        ))
        .id();
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                flex_basis: px(0),
                min_width: px(0),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let name_row = commands
        .spawn((
            Node {
                min_width: px(0),
                column_gap: px(theme::space_s()),
                align_items: AlignItems::Baseline,
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    // the name never wraps: its box takes what the row leaves, and the name is cut to it
    let name_box = commands
        .spawn((
            Node {
                min_width: px(0),
                overflow: Overflow::clip_x(),
                ..default()
            },
            ChildOf(name_row),
        ))
        .id();
    let name = commands
        .spawn((
            one_line(&model.name, theme::font_m(), theme::text(), font),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            Shortened {
                full: model.name.clone(),
            },
            ChildOf(name_box),
        ))
        .id();
    let level = model.level.map(level_label).unwrap_or_default();
    let level = commands
        .spawn((
            one_line(&level, theme::font_s(), theme::accent(), font),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(name_row),
        ))
        .id();
    let line_box = commands
        .spawn((
            Node {
                min_width: px(0),
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    let line = commands
        .spawn((
            text(&model.line, theme::font_s(), theme::muted(), font),
            ChildOf(line_box),
        ))
        .id();
    let (tag, color) = model.tag.clone().unwrap_or((String::new(), theme::muted()));
    let tag_box = commands
        .spawn((
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let tag = commands
        .spawn((text(&tag, theme::font_s(), color, font), ChildOf(tag_box)))
        .id();
    let actions = commands
        .spawn((
            Node {
                flex_shrink: 0.0,
                column_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    spawn_row_buttons(commands, (card, actions), model, font);
    let more = commands
        .spawn((
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    let parts = CardParts {
        slot,
        list,
        heading,
        dot,
        name,
        level,
        line,
        tag,
        actions,
        more,
    };
    commands
        .entity(card)
        .insert((FriendCard(model.item), parts));
    (card, parts)
}

/// Spawns the button `button` about the item `item` of the name `name` under `parent`, of the
/// rank `order` among those of the item.
fn spawn_act_button(
    commands: &mut Commands,
    parent: Entity,
    button: &ActButton,
    (item, name, order): (Item, &str, usize),
    font: &Handle<Font>,
) -> Entity {
    let entity = small_button(commands, &button.label, button.variant, font);
    commands.entity(entity).insert((
        PaneAct(item, button.act, name.to_string()),
        ActOrder(order),
        ChildOf(parent),
    ));
    if !button.enabled {
        commands.entity(entity).insert(InteractionDisabled);
    }
    entity
}

/// Spawns the buttons of the row of `model` in `actions`, a part of `card`. They take Tab only
/// once the card is selected (`row_buttons_take_tab_on_the_selected_card`): the list stays one
/// tab stop.
fn spawn_row_buttons(
    commands: &mut Commands,
    (card, actions): (Entity, Entity),
    model: &CardModel,
    font: &Handle<Font>,
) -> Vec<Entity> {
    model
        .row
        .iter()
        .enumerate()
        .map(|(order, button)| {
            let entity = spawn_act_button(
                commands,
                actions,
                button,
                (model.item, &model.name, order),
                font,
            );
            commands.entity(entity).insert((RowAct(card), TabIndex(-1)));
            entity
        })
        .collect()
}

/// Gives Tab to the buttons of the row of the selected card, and to no other: Tab goes from the
/// selected card to what can be done about it, not through every row.
fn row_buttons_take_tab_on_the_selected_card(
    cards: Query<Has<Selected>, With<FriendCard>>,
    mut buttons: Query<(&RowAct, &mut TabIndex)>,
) {
    for (row, mut index) in &mut buttons {
        let stop = if cards.get(row.0).unwrap_or(false) {
            0
        } else {
            -1
        };
        if index.0 != stop {
            index.0 = stop;
        }
    }
}

/// Cuts the name of a row to the room the row leaves it, ending it with an ellipsis: a name
/// never wraps nor pushes the buttons out. The layout says how wide the name is and how wide its
/// box: a name too wide loses the letters that do not fit, and a letter more until it does.
fn shorten_names(
    mut names: Query<(&mut Text, &Shortened, &ComputedNode, &ChildOf)>,
    boxes: Query<&ComputedNode>,
) {
    for (mut text, name, node, parent) in &mut names {
        let Ok(holder) = boxes.get(parent.parent()) else {
            continue;
        };
        let (width, room) = (node.size().x, holder.size().x);
        if width <= 0.0 || room <= 0.0 || width <= room + 0.5 {
            continue;
        }
        let shown = text.0.trim_end_matches(ELLIPSIS).chars().count();
        if shown <= 1 {
            continue;
        }
        let fits = (shown as f32 * room / width).floor() as usize;
        let keep = fits.saturating_sub(1).clamp(1, shown - 1);
        let mut cut: String = name.full.chars().take(keep).collect();
        cut.push(ELLIPSIS);
        text.0 = cut;
    }
}

/// Shows `model` in `host`, the part of the selected card that unfolds, in place of what it
/// showed. Returns its column of lines and its buttons, in the order of the model.
fn show_more(
    commands: &mut Commands,
    host: Entity,
    model: Option<&MoreModel>,
    font: &Handle<Font>,
) -> (Option<Entity>, Vec<Entity>) {
    commands.entity(host).despawn_related::<Children>();
    let shown = model.is_some();
    commands
        .entity(host)
        .entry::<Node>()
        .and_modify(move |mut node| {
            node.display = if shown { Display::Flex } else { Display::None };
        });
    let Some(model) = model else {
        return (None, Vec::new());
    };
    let facts = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                min_width: px(0),
                ..default()
            },
            ChildOf(host),
        ))
        .id();
    show_facts(commands, facts, model, font);
    let row = commands
        .spawn((
            Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(theme::space_xs()),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(host),
        ))
        .id();
    let buttons = model
        .buttons
        .iter()
        .enumerate()
        .map(|(index, button)| {
            spawn_act_button(
                commands,
                row,
                button,
                (model.item, &model.name, UNFOLDED + index),
                font,
            )
        })
        .collect();
    (Some(facts), buttons)
}

/// Shows the lines of `model` in the column `facts`: plain texts, built again.
fn show_facts(commands: &mut Commands, facts: Entity, model: &MoreModel, font: &Handle<Font>) {
    commands.entity(facts).despawn_related::<Children>();
    for (line, color) in &model.lines {
        commands.spawn((text(line, theme::font_s(), *color, font), ChildOf(facts)));
    }
}

/// Shows the labels of `new` on the buttons `buttons` of `old`, which do the same, and whether
/// they can be pressed; `renamed` is their item under its new name.
fn relabel(
    commands: &mut Commands,
    buttons: &[Entity],
    (old, new): (&[ActButton], &[ActButton]),
    renamed: Option<(Item, &str)>,
) {
    for ((before, after), &button) in old.iter().zip(new).zip(buttons) {
        if before.label != after.label {
            commands.entity(button).queue(set_label(&after.label));
        }
        if before.enabled != after.enabled {
            if after.enabled {
                commands.entity(button).remove::<InteractionDisabled>();
            } else {
                commands.entity(button).insert(InteractionDisabled);
            }
        }
        if let Some((item, name)) = renamed {
            commands
                .entity(button)
                .insert(PaneAct(item, after.act, name.to_string()));
        }
    }
}

/// Keeps the labels of the tabs and the count of friends online in step with the view.
fn label_tabs(
    mut boards: Query<&mut Board>,
    friends: Res<Friends>,
    children: Query<&Children>,
    tabs: Query<&TabButton>,
    mut texts: Query<&mut Text>,
    mut commands: Commands,
) {
    let revision = friends.revision();
    if boards
        .iter()
        .all(|board| board.labels_stamp == Some(revision))
    {
        return;
    }
    let view = friends.view();
    let wanted: Vec<String> = Tab::ALL.iter().map(|tab| tab.label(view)).collect();
    let online = match view {
        Some(view) if !view.friends.is_empty() => {
            trf("friends.list.online", &[("count", &friends.online())])
        }
        _ => String::new(),
    };
    for mut board in &mut boards {
        board.labels_stamp = Some(revision);
        let shown = (wanted.clone(), online.clone());
        if board.labels.as_ref() == Some(&shown) {
            continue;
        }
        for &tab in children.get(board.parts.tabs).into_iter().flatten() {
            let Ok(TabButton(index)) = tabs.get(tab) else {
                continue;
            };
            let label = &wanted[*index];
            commands
                .entity(tab)
                .insert(AccessibleLabel::new(label.clone()));
            for &child in children.get(tab).into_iter().flatten() {
                if let Ok(mut text) = texts.get_mut(child) {
                    text.0.clone_from(label);
                }
            }
        }
        if let Ok(mut text) = texts.get_mut(board.parts.online) {
            text.0.clone_from(&online);
        }
        board.labels = Some(shown);
    }
}

/// Unfolds the card just selected.
fn select_card(
    selected: On<CardSelected>,
    cards: Query<&FriendCard>,
    mut boards: Query<&mut Board>,
) {
    let Ok(card) = cards.get(selected.card) else {
        return;
    };
    for mut board in &mut boards {
        if board.selected != Some(card.0) {
            board.selected = Some(card.0);
            board.stamp = None;
        }
    }
}

/// What sending a friend request needs.
#[derive(bevy::ecs::system::SystemParam)]
struct Adding<'w, 's> {
    account: Res<'w, Account>,
    calls: ResMut<'w, FriendCalls>,
    commands: Commands<'w, 's>,
}

impl Adding<'_, '_> {
    /// Asks `name` to be friends, what the hub says shown under the field `input`.
    fn send(&mut self, input: Entity, name: &str) {
        let name = name.trim().to_string();
        if name.is_empty() || self.calls.busy(input) {
            return;
        }
        let Account::LoggedIn(file) = &*self.account else {
            self.commands
                .entity(input)
                .insert(FieldError(Some(tr("friends.log_in").to_string())));
            return;
        };
        if name.eq_ignore_ascii_case(&file.username) {
            self.commands
                .entity(input)
                .insert(FieldError(Some(tr("friends.list.yourself").to_string())));
            return;
        }
        self.commands
            .entity(input)
            .insert(FieldError(Some(tr("friends.list.sending").to_string())));
        self.calls
            .spawn(file, Some(input), move |client, session| async move {
                match client.send_friend_request(&session, &name).await {
                    Ok(FriendRequestOutcome::Sent { player }) => Ok(Some(trf(
                        "friends.list.request_sent",
                        &[("name", &player.name)],
                    ))),
                    Ok(FriendRequestOutcome::Friends { player }) => Ok(Some(trf(
                        "friends.list.now_friends",
                        &[("name", &player.name)],
                    ))),
                    Err(HubError::Api {
                        code: ErrorCode::NotFound,
                        ..
                    }) => Err(HubError::Api {
                        code: ErrorCode::NotFound,
                        message: trf("friends.list.no_such_player", &[("name", &name)]),
                    }),
                    Err(error) => Err(error),
                }
            });
    }
}

/// Carries out a button of a row: a join or an invite, a call to the hub, or the confirmation
/// of a removal or a block.
fn act_on_button(
    activate: On<Activate>,
    acts: Query<&PaneAct, Without<InteractionDisabled>>,
    account: Res<Account>,
    mut calls: ResMut<FriendCalls>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    let Ok(PaneAct(item, act, name)) = acts.get(activate.entity).cloned() else {
        return;
    };
    let account_id = item.account();
    let Account::LoggedIn(file) = &*account else {
        return;
    };
    let call = |calls: &mut FriendCalls, done: &'static str, work: Work| {
        let name = name.clone();
        calls.spawn(file, None, move |client, session| async move {
            work(&client, &session, account_id)
                .await
                .map(|()| Some(trf(done, &[("name", &name)])))
        });
    };
    match act {
        Act::Join => commands.trigger(JoinFriend {
            account: account_id,
            name,
        }),
        Act::Invite => commands.trigger(InviteFriend {
            account: account_id,
            name,
        }),
        Act::DeclineInvite => commands.trigger(DeclineInvite {
            account: account_id,
            name,
        }),
        Act::Accept => call(&mut calls, "friends.list.now_friends", |c, s, a| {
            c.accept_friend_request(s, a)
        }),
        Act::Decline => call(&mut calls, "friends.list.declined", |c, s, a| {
            c.delete_friend_request(s, a)
        }),
        Act::Cancel => call(&mut calls, "friends.list.cancelled", |c, s, a| {
            c.delete_friend_request(s, a)
        }),
        Act::Unblock => call(&mut calls, "friends.list.unblocked", |c, s, a| {
            c.unblock_player(s, a)
        }),
        Act::Remove | Act::Block => {
            confirm(&mut commands, &assets, &focus, (act, account_id, &name));
        }
    }
}

/// A call to the hub about the player `.2`.
type Work = fn(
    &crate::account::hub::HubClient,
    &str,
    Uuid,
) -> crate::account::hub::HubCall<Result<(), HubError>>;

/// Asks before removing a friend or blocking a player, then asks the hub.
fn confirm(
    commands: &mut Commands,
    assets: &AssetServer,
    focus: &InputFocus,
    (act, account, name): (Act, Uuid, &str),
) {
    let (title, body, action) = match act {
        Act::Remove => (
            trf("friends.list.remove_title", &[("name", &name)]),
            tr("friends.list.remove_body"),
            tr("friends.list.remove"),
        ),
        _ => (
            trf("friends.list.block_title", &[("name", &name)]),
            tr("friends.list.block_body"),
            tr("friends.list.block"),
        ),
    };
    let dialog = Dialog {
        title: &title,
        body,
        actions: &[
            (tr("common.cancel"), ButtonVariant::Default),
            (action, ButtonVariant::Danger),
        ],
        focused: 0,
    };
    let root = spawn_dialog(commands, &dialog, assets.load(FONT_PATH), focus);
    set_dialog_width(commands, root, 480.0);
    let name = name.to_string();
    commands.entity(root).observe(
        move |closed: On<DialogClosed>,
              account_res: Res<Account>,
              mut calls: ResMut<FriendCalls>| {
            if closed.action != Some(1) {
                return;
            }
            let Account::LoggedIn(file) = &*account_res else {
                return;
            };
            let name = name.clone();
            calls.spawn(file, None, move |client, session| async move {
                match act {
                    Act::Remove => client
                        .remove_friend(&session, account)
                        .await
                        .map(|()| Some(trf("friends.list.removed", &[("name", &name)]))),
                    _ => client
                        .block_player(&session, account)
                        .await
                        .map(|()| Some(trf("friends.list.blocked", &[("name", &name)]))),
                }
            });
        },
    );
}

/// Enter on a focused card does what its first button does when that is joining (a friend who
/// invites, or one to join from the menus), unless Control is held; else it moves to that
/// button: Accept on a request, Invite during a game.
fn act_on_enter(
    mut event: On<FocusedInput<KeyboardInput>>,
    cards: Query<&FriendCard>,
    keys: Res<ButtonInput<KeyCode>>,
    acts: Query<(Entity, &PaneAct, &ActOrder), Without<InteractionDisabled>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    // the event bubbles: only the step on the card itself is handled
    let Ok(card) = cards.get(event.focused_entity) else {
        return;
    };
    let input = &event.input;
    if input.state != ButtonState::Pressed
        || input.repeat
        || !matches!(input.key_code, KeyCode::Enter | KeyCode::NumpadEnter)
        || keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
    {
        return;
    }
    event.propagate(false);
    let first = acts
        .iter()
        .filter(|(_, act, _)| act.0 == card.0)
        .min_by_key(|(_, _, order)| **order);
    let Some((button, PaneAct(item, act, name), _)) = first else {
        return;
    };
    if *act == Act::Join {
        commands.trigger(JoinFriend {
            account: item.account(),
            name: name.clone(),
        });
    } else {
        focus.set(button, FocusCause::Navigated);
    }
}

/// The settings of the friends: who may send requests, appearing offline (on the hub), and the
/// toast of a friend coming online (in the game).
fn open_settings(
    _: On<Activate>,
    friends: Res<Friends>,
    interface: Res<InterfaceSettings>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let settings = friends
        .view()
        .map(|view| view.settings.clone())
        .unwrap_or_default();
    let dialog = Dialog {
        title: tr("friends.settings.title"),
        body: "",
        actions: &[(tr("friends.settings.done"), ButtonVariant::Primary)],
        focused: 0,
    };
    let root = spawn_dialog(&mut commands, &dialog, font.clone(), &focus);
    set_dialog_width(&mut commands, root, 560.0);
    let rows = commands
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_m()),
            ..default()
        })
        .id();
    let on_off = [tr("common.on"), tr("common.off")];
    let rows_of: [(&str, bool, Setting); 3] = [
        (
            "friends.settings.accept_requests",
            settings.accept_requests,
            Setting::AcceptRequests,
        ),
        (
            "friends.settings.appear_offline",
            settings.appear_offline,
            Setting::AppearOffline,
        ),
        (
            "friends.settings.online_toasts",
            !interface.mute_friends_online,
            Setting::OnlineToasts,
        ),
    ];
    for (key, on, setting) in rows_of {
        let row = commands
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_m()),
                    ..default()
                },
                ChildOf(rows),
            ))
            .id();
        commands.spawn((
            Node {
                flex_grow: 1.0,
                min_width: px(0),
                ..default()
            },
            ChildOf(row),
            children![text(tr(key), theme::font_m(), theme::text(), &font)],
        ));
        let group = spawn_segmented(
            &mut commands,
            &Segmented {
                label: tr(key),
                options: &on_off,
                selected: usize::from(!on),
            },
            font.clone(),
        );
        commands
            .entity(group)
            .insert((ChildOf(row), setting))
            .observe(change_setting);
    }
    commands.spawn((
        text(
            tr("friends.settings.note"),
            theme::font_s(),
            theme::muted(),
            &font,
        ),
        ChildOf(rows),
    ));
    add_to_panel(&mut commands, root, vec![rows]);
}

/// A setting of the friends, on its control.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
enum Setting {
    AcceptRequests,
    AppearOffline,
    OnlineToasts,
}

/// Saves a setting of the friends: on the hub, or in the interface settings of the game.
fn change_setting(
    change: On<SegmentChange>,
    settings: Query<&Setting>,
    friends: Res<Friends>,
    account: Res<Account>,
    mut calls: ResMut<FriendCalls>,
    mut interface: ResMut<InterfaceSettings>,
    paths: Res<GameFolderPaths>,
) {
    let Ok(&setting) = settings.get(change.entity) else {
        return;
    };
    let on = change.index == 0;
    if setting == Setting::OnlineToasts {
        interface.mute_friends_online = !on;
        write_interface_settings(&interface, &paths);
        return;
    }
    let Account::LoggedIn(file) = &*account else {
        return;
    };
    let mut wanted: FriendSettings = friends
        .view()
        .map(|view| view.settings.clone())
        .unwrap_or_default();
    match setting {
        Setting::AcceptRequests => wanted.accept_requests = on,
        _ => wanted.appear_offline = on,
    }
    calls.spawn(file, None, move |client, session| async move {
        client
            .set_friend_settings(&session, &wanted)
            .await
            .map(|_| None)
    });
}

#[cfg(test)]
mod tests {
    use rustcraft_protocol::friends::{FriendRequest, PlayInvite, Player};

    use super::*;

    const CASEY: u128 = 1;
    const SAM: u128 = 2;
    const ROBIN: u128 = 3;
    const ALEX: u128 = 4;
    const GRIEFER: u128 = 5;
    const JORDAN: u128 = 6;

    fn player(id: u128, name: &str) -> Player {
        Player {
            account: Uuid::from_u128(id),
            name: name.into(),
        }
    }

    fn friend(id: u128, name: &str, presence: Presence, joinable: bool) -> Friend {
        Friend {
            account: Uuid::from_u128(id),
            name: name.into(),
            presence,
            joinable,
            level: None,
            friends_for_secs: 100,
        }
    }

    /// Sam is offline and was invited, Jordan is in the menus, Casey hosts its world and invites
    /// the player; Robin asks to be friends, Alex was asked, Griefer is blocked. The hub lists
    /// Sam first, to tell the groups of the drawer from its order.
    fn view() -> FriendsView {
        FriendsView {
            friends: vec![
                friend(
                    SAM,
                    "Sam",
                    Presence::Offline {
                        seen_secs: Some(7_200),
                    },
                    false,
                ),
                friend(JORDAN, "Jordan", Presence::Menus, false),
                friend(
                    CASEY,
                    "Casey",
                    Presence::Hosting { guests: 1, max: 4 },
                    true,
                ),
            ],
            incoming: vec![FriendRequest {
                player: player(ROBIN, "Robin"),
                sent_secs: 120,
            }],
            outgoing: vec![FriendRequest {
                player: player(ALEX, "Alex"),
                sent_secs: 30,
            }],
            invites: vec![PlayInvite {
                from: player(CASEY, "Casey"),
                place: Presence::Hosting { guests: 1, max: 4 },
                sent_secs: 20,
                expires_secs: 280,
            }],
            invited: vec![Uuid::from_u128(SAM)],
            blocked: vec![player(GRIEFER, "Griefer")],
            settings: FriendSettings::default(),
        }
    }

    fn id(account: u128) -> Uuid {
        Uuid::from_u128(account)
    }

    fn acts(buttons: &[ActButton]) -> Vec<Act> {
        buttons.iter().map(|button| button.act).collect()
    }

    #[test]
    fn the_friends_come_by_group_those_who_invite_first_each_group_under_its_title() {
        let view = view();
        let cards = cards_of(&view, Tab::Friends, false);
        let items: Vec<Item> = cards.iter().map(|card| card.item).collect();
        assert_eq!(
            items,
            [
                Item::Friend(id(CASEY)),
                Item::Friend(id(JORDAN)),
                Item::Friend(id(SAM))
            ]
        );
        // one friend a group here: each row opens its group, under a title of its own
        let headings: Vec<&str> = cards
            .iter()
            .map(|card| card.heading.as_deref().expect("the first row of a group"))
            .collect();
        for (index, heading) in headings.iter().enumerate() {
            assert!(!heading.is_empty());
            assert!(!headings[..index].contains(heading), "{heading} twice");
        }
        // a second friend online comes under the same title
        let mut two = view.clone();
        two.friends.push(friend(7, "Kim", Presence::Menus, false));
        let cards = cards_of(&two, Tab::Friends, false);
        let kim = cards
            .iter()
            .find(|card| card.item == Item::Friend(id(7)))
            .unwrap();
        assert_eq!(kim.heading, None);
        assert!(cards.iter().position(|card| card.item == kim.item) < Some(cards.len() - 1));
    }

    #[test]
    fn the_other_tabs_list_the_invites_then_the_requests_and_the_players_blocked() {
        let view = view();
        let items =
            |tab| -> Vec<Item> { cards_of(&view, tab, false).iter().map(|c| c.item).collect() };
        assert_eq!(
            items(Tab::Requests),
            [
                Item::Invite(id(CASEY)),
                Item::Incoming(id(ROBIN)),
                Item::Outgoing(id(ALEX))
            ]
        );
        assert_eq!(items(Tab::Blocked), [Item::Blocked(id(GRIEFER))]);
        // the tabs count what they hold, and only what waits for the player
        assert_ne!(Tab::Requests.label(Some(&view)), Tab::Requests.label(None));
        assert_ne!(Tab::Friends.label(Some(&view)), Tab::Friends.label(None));
        assert_eq!(Tab::Blocked.label(Some(&view)), Tab::Blocked.label(None));
    }

    #[test]
    fn a_row_holds_what_is_done_most_and_unfolds_the_rest() {
        let view = view();
        let of = |item, in_game| {
            let actions = actions_of(&view, item, in_game).unwrap();
            (acts(&actions.row), acts(&actions.more))
        };
        // a friend who invites is joined from the row, wherever the player is
        for in_game in [false, true] {
            let (row, more) = of(Item::Friend(id(CASEY)), in_game);
            assert_eq!(row, [Act::Join]);
            assert!(more.contains(&Act::DeclineInvite));
            assert_eq!(more.contains(&Act::Invite), in_game);
        }
        // during a game a friend online is invited from the row; from the menus there is
        // nowhere to invite to
        let (row, more) = of(Item::Friend(id(JORDAN)), true);
        assert_eq!(row, [Act::Invite]);
        assert!(!more.contains(&Act::Invite));
        let (row, _) = of(Item::Friend(id(JORDAN)), false);
        assert_eq!(row, []);
        // offline: nothing on the row
        let (row, more) = of(Item::Friend(id(SAM)), true);
        assert_eq!(row, []);
        assert!(!more.contains(&Act::Invite) && !more.contains(&Act::Join));
        // a friend can always be removed or blocked, once its row is selected
        for friend in [CASEY, JORDAN, SAM] {
            for in_game in [false, true] {
                let (_, more) = of(Item::Friend(id(friend)), in_game);
                assert!(more.contains(&Act::Remove) && more.contains(&Act::Block));
            }
        }
        assert_eq!(
            of(Item::Invite(id(CASEY)), false).0,
            [Act::Join, Act::DeclineInvite]
        );
        assert_eq!(
            of(Item::Incoming(id(ROBIN)), false),
            (vec![Act::Accept, Act::Decline], vec![Act::Block])
        );
        assert_eq!(of(Item::Outgoing(id(ALEX)), false).0, [Act::Cancel]);
        assert_eq!(of(Item::Blocked(id(GRIEFER)), false).0, [Act::Unblock]);
        assert_eq!(actions_of(&view, Item::Friend(id(9)), false), None);
    }

    #[test]
    fn a_friend_already_invited_says_so_and_can_be_invited_again_once_selected() {
        let mut view = view();
        view.invited = vec![id(JORDAN)];
        let cards = cards_of(&view, Tab::Friends, true);
        let jordan = cards
            .iter()
            .find(|card| card.item == Item::Friend(id(JORDAN)))
            .unwrap();
        assert_eq!(jordan.row, []);
        assert!(jordan.tag.is_some());
        let more = more_of(&view, Item::Friend(id(JORDAN)), true).unwrap();
        assert!(acts(&more.buttons).contains(&Act::Invite));
        // from the menus nobody is invited: the row says nothing of it
        let cards = cards_of(&view, Tab::Friends, false);
        assert!(cards.iter().all(|card| card.tag.is_none()));
    }

    #[test]
    fn a_row_with_nothing_more_to_do_unfolds_nothing() {
        let view = view();
        assert_eq!(more_of(&view, Item::Outgoing(id(ALEX)), false), None);
        assert_eq!(more_of(&view, Item::Blocked(id(GRIEFER)), false), None);
        assert!(more_of(&view, Item::Incoming(id(ROBIN)), false).is_some());
    }

    #[test]
    fn the_drawer_slides_from_out_of_the_window_to_its_place() {
        assert_eq!(slide_offset(1.0), Val2::new(Val::Percent(0.0), Val::ZERO));
        assert_eq!(slide_offset(0.0), Val2::new(Val::Percent(100.0), Val::ZERO));
        let Val::Percent(half) = slide_offset(0.5).x else {
            panic!("a share of the width of the panel");
        };
        assert!(half > 0.0 && half < 100.0);
        assert_eq!(veil(0.0).alpha(), 0.0);
        assert!(veil(1.0).alpha() > veil(0.5).alpha());
    }
}
