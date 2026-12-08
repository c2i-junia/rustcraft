//! The friends' screen (`MenuState::Friends`), and the same board in a panel over the game: the
//! tabs Friends, Requests and Blocked, the field that sends a friend request, the friends as
//! cards with their dot and where they are, and a pane for the selected one with what can be
//! done (join, invite, accept, remove, block...). The settings of the friends open in a dialog.
//!
//! The board follows `crate::friends::Friends`, which the hub fills every few seconds while it
//! shows (`FriendsWatch`): a card or the pane is built again only when what it shows changed,
//! the selection and the focus kept. The calls it makes run on threads (`friends::calls`,
//! `friends::join`).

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
    ui::{InteractionDisabled, Selected},
    ui_widgets::{observe, Activate},
};
use rustcraft_protocol::api::ErrorCode;
use rustcraft_protocol::friends::{FriendRequestOutcome, FriendSettings, FriendsView, Presence};
use shared::GameFolderPaths;
use uuid::Uuid;

use super::account::{add_to_panel, NextDialog, Screen};
use super::background::menu_background;
use super::profile::level_label;
use super::{
    follow_focus_with_hints, list_hint_bar, modal_open, text, ListEmpty, ListFocus, ListHints,
    MenuState,
};
use crate::account::hub::HubError;
use crate::account::Account;
use crate::friends::calls::FriendCalls;
use crate::friends::join::{DeclineInvite, InviteFriend, JoinFriend};
use crate::friends::presence::{ago, left, presence_line, Dot};
use crate::friends::{Friends, FriendsWatch};
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::{UIMode, UiDialog};
use crate::ui::settings::{write_interface_settings, InterfaceSettings};
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::dialog::{set_dialog_width, spawn_dialog, Dialog, DialogClosed};
use crate::ui::widgets::focus::{keep_focus_inside, ArrowNav};
use crate::ui::widgets::hints::{Hint, HINT_BAR_HEIGHT};
use crate::ui::widgets::list::{
    spawn_list_card_in_slot, spawn_scroll_list, CardSelected, WheelStep,
};
use crate::ui::widgets::raised_bevel;
use crate::ui::widgets::segmented::{spawn_segmented, SegmentChange, Segmented};
use crate::ui::widgets::tabs::{spawn_tabs, TabButton, TabChange, Tabs};
use crate::ui::widgets::text_field::{
    spawn_text_field, text_field_focused, value_of, FieldError, Submit, TextField,
};

/// The width of the pane of the selected card, as on the Hosted worlds tab.
const PANE_WIDTH: f32 = 300.0;
/// The side of the dot of a card.
const DOT_SIDE: f32 = 10.0;
/// The width of the field of a friend's name.
const FIELD_WIDTH: f32 = 320.0;
/// The longest username of the hub.
const USERNAME_LENGTH: usize = 20;
/// The size of the panel over the game.
const PANEL_WIDTH: f32 = 920.0;
const PANEL_HEIGHT: f32 = 620.0;

/// Where the board shows: the screen of the menus, or the panel over the game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FriendsContext {
    Menu,
    Game,
}

/// The root of the screen or of the panel.
#[derive(Component)]
pub struct FriendsRoot {
    pub context: FriendsContext,
    /// Where the focus goes back once the panel closes.
    restore_focus: Option<Entity>,
}

/// Asks the panel over the game to close, on its root; carried out in `PostUpdate`.
#[derive(Component)]
struct CloseFriends;

/// Opens the panel over the game; `opener` gets the focus back once it closes.
#[derive(Event)]
pub struct OpenFriendsPanel {
    pub opener: Option<Entity>,
}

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

/// What a card shows: a friend, an invite to play, a request either way, a player blocked.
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

/// The card of an item.
#[derive(Component)]
pub struct FriendCard(pub Item);

/// What a card shows, to build it again only when that changed.
#[derive(Clone, PartialEq, Debug)]
struct CardModel {
    item: Item,
    name: String,
    /// The level after the name: `♦12`.
    level: Option<u32>,
    line: String,
    dot: Option<Color>,
    /// The word at the right end: "Can join", "Invited", "4 min left"...
    tag: Option<(String, Color)>,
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

/// What can be done from the pane.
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

/// A button of the pane, on the item `.0` of the name `.2`.
#[derive(Component, Clone)]
pub struct PaneAct(pub Item, pub Act, pub String);

/// What the pane shows.
#[derive(Clone, PartialEq, Debug)]
struct PaneModel {
    title: String,
    lines: Vec<(String, Color)>,
    /// The buttons, in a column; those paired show side by side at the end.
    buttons: Vec<(String, Act, ButtonVariant, bool)>,
    pair: Vec<(String, Act)>,
    item: Item,
}

/// The board, on the root: the tab shown, the selection, what was shown, and where its parts
/// are.
#[derive(Component)]
struct Board {
    tab: Tab,
    selected: Option<Item>,
    body: Option<Body>,
    pane: Option<Option<PaneModel>>,
    /// What the body and the pane were last made from: the revision of the friends, the age of
    /// their view in seconds and whether logged in. They are looked at again only when it
    /// changes, or the tab or the selection does (`None`).
    stamp: Option<(u64, u64, bool)>,
    /// The labels the tabs show, and the count of friends online.
    labels: Option<(Vec<String>, String)>,
    /// The revision of the friends the labels were made from.
    labels_stamp: Option<u64>,
    parts: Parts,
    /// The buttons of the pane, those of its column then those paired, in its model's order.
    pane_buttons: Vec<Entity>,
}

#[derive(Clone, Copy)]
struct Parts {
    tabs: Entity,
    online: Entity,
    body: Entity,
    /// The pane, while the body shows cards.
    pane: Option<Entity>,
    /// The list of the cards, while the body shows cards.
    list: Option<Entity>,
    /// The column of the pane's title and lines.
    facts: Option<Entity>,
}

/// The parts of a card that show its model, changed in place when it changes.
#[derive(Component, Clone, Copy)]
struct CardParts {
    /// The card's slot in the list: what moves and goes with it.
    slot: Entity,
    list: Entity,
    dot: Entity,
    name: Entity,
    level: Entity,
    line: Entity,
    tag: Entity,
}

/// The pane beside the cards.
#[derive(Component)]
pub struct FriendsPane;

/// The texts, colours and backgrounds changed in place.
#[derive(SystemParam)]
struct Paint<'w, 's> {
    texts: Query<'w, 's, &'static mut Text>,
    colors: Query<'w, 's, &'static mut TextColor>,
    backgrounds: Query<'w, 's, &'static mut BackgroundColor>,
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
}

/// On the cards and the buttons of the pane: what is built again, whose focus moves to the
/// selected card.
#[derive(Component)]
struct BoardFocus;

/// The field of a friend's name.
#[derive(Component)]
struct AddFriendField;

/// The hint bar of the board.
#[derive(Component, Default)]
struct FriendsHints;

const BACK_HINT: Hint = Hint {
    keys: "Esc",
    action: "Back",
};

impl ListHints for FriendsHints {
    const CARDS: &'static [Hint] = &[
        Hint {
            keys: "↑↓",
            action: "Select",
        },
        Hint {
            keys: "Enter",
            action: "Join",
        },
        Hint {
            keys: "Tab",
            action: "Move",
        },
        BACK_HINT,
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
        BACK_HINT,
    ];
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(MenuState::Friends), spawn_screen)
        .add_systems(
            Update,
            (
                (refresh_board, label_tabs).chain(),
                follow_focus_with_hints::<FriendsHints>,
            )
                .run_if(any_with_component::<FriendsRoot>),
        )
        .add_systems(
            Update,
            friends_key_in_game
                .after(GameSet::UiMode)
                .run_if(in_state(GameState::Game))
                .run_if(not(modal_open)),
        )
        .add_systems(
            Update,
            friends_key_in_menus
                .run_if(in_state(GameState::Menu))
                .run_if(not(modal_open))
                .run_if(not(text_field_focused)),
        )
        .add_systems(Update, show_badges)
        .add_systems(PostUpdate, close_panel)
        .add_observer(open_panel)
        .add_observer(act_on_pane)
        .add_observer(join_on_enter);
}

/// Spawns the screen of the menus.
fn spawn_screen(assets: Res<AssetServer>, mut commands: Commands) {
    let root = commands
        .spawn((
            menu_background(&assets),
            DespawnOnExit(MenuState::Friends),
            TabGroup::new(0),
            FriendsRoot {
                context: FriendsContext::Menu,
                restore_focus: None,
            },
            FriendsWatch,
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
    build_board(&mut commands, root, content, FriendsContext::Menu, &assets);
}

/// Opens the panel over the game, unless it is open.
fn open_panel(
    open: On<OpenFriendsPanel>,
    roots: Query<(), With<FriendsRoot>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    if !roots.is_empty() {
        return;
    }
    let root = commands
        .spawn((
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(tr("friends.list.title")),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect {
                    top: px(theme::space_xl()),
                    bottom: px(HINT_BAR_HEIGHT + theme::space_xl()),
                    left: px(theme::space_l()),
                    right: px(theme::space_l()),
                },
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.7)),
            Visibility::Visible,
            // over the pause menu (5), as the settings
            GlobalZIndex(6),
            TabGroup::modal(),
            DespawnOnExit(GameState::Game),
            FriendsRoot {
                context: FriendsContext::Game,
                restore_focus: open.opener,
            },
            FriendsWatch,
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                width: px(PANEL_WIDTH),
                max_width: percent(100),
                height: px(PANEL_HEIGHT),
                max_height: percent(100),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                padding: UiRect::all(px(theme::space_l())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(root),
        ))
        .id();
    let tabs = build_board(&mut commands, root, panel, FriendsContext::Game, &assets);
    keep_focus_inside(&mut commands, root, Some(tabs));
}

/// Builds the board under `content`: the tabs and the settings, the field of a friend's name,
/// the body, Back and the hints. Returns the tab bar.
fn build_board(
    commands: &mut Commands,
    root: Entity,
    content: Entity,
    context: FriendsContext,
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
            ChildOf(content),
        ))
        .id();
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
        .insert((AutoFocus, ChildOf(title)))
        .observe(choose_tab);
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
    commands.spawn((
        button(
            tr("friends.list.settings"),
            ButtonVariant::Default,
            font.clone(),
        ),
        ChildOf(title),
        observe(open_settings),
    ));
    // the field of a friend's name, and its button
    let add = commands
        .spawn((
            Node {
                align_items: AlignItems::FlexStart,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let field = spawn_text_field(
        commands,
        &TextField {
            label: tr("friends.list.add_field"),
            placeholder: tr("friends.list.add_placeholder"),
            max_characters: Some(USERNAME_LENGTH),
            font: font.clone(),
            font_size: theme::font_m(),
            reserve_error: true,
        },
    );
    commands.entity(field.root).insert(ChildOf(add));
    commands
        .entity(field.root)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.width = px(FIELD_WIDTH);
        });
    commands.entity(field.input).insert(AddFriendField).observe(
        |submit: On<Submit>, mut adding: Adding| {
            adding.send(submit.entity, &submit.value);
        },
    );
    let input = field.input;
    commands.spawn((
        button(
            tr("friends.list.add_button"),
            ButtonVariant::Default,
            font.clone(),
        ),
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
                column_gap: px(theme::space_l()),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let back = match context {
        FriendsContext::Menu => tr("common.back"),
        FriendsContext::Game => tr("friends.list.close"),
    };
    commands.spawn((
        Node::default(),
        ChildOf(content),
        children![(
            button(back, ButtonVariant::Default, font.clone()),
            observe(
                move |_: On<Activate>,
                      mut menu: ResMut<NextState<MenuState>>,
                      mut commands: Commands| {
                    match context {
                        FriendsContext::Menu => menu.set(MenuState::Main),
                        FriendsContext::Game => {
                            commands.entity(root).insert(CloseFriends);
                        }
                    }
                }
            ),
        )],
    ));
    commands.spawn((list_hint_bar::<FriendsHints>(assets), ChildOf(root)));
    commands.entity(root).insert(Board {
        tab: Tab::Friends,
        selected: None,
        body: None,
        pane: None,
        stamp: None,
        labels: None,
        labels_stamp: None,
        parts: Parts {
            tabs,
            online,
            body,
            pane: None,
            list: None,
            facts: None,
        },
        pane_buttons: Vec::new(),
    });
    tabs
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
fn body_of(logged_in: bool, view: Option<&FriendsView>, error: Option<&str>, tab: Tab) -> Body {
    if !logged_in {
        return Body::LoggedOut;
    }
    let Some(view) = view else {
        return match error {
            Some(error) => Body::Failed(error.to_string()),
            None => Body::Loading,
        };
    };
    let cards = cards_of(view, tab);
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

/// The cards of `tab`: the friends, as the hub sorts them; the invites, then the requests
/// received, then those sent; the players blocked.
fn cards_of(view: &FriendsView, tab: Tab) -> Vec<CardModel> {
    match tab {
        Tab::Friends => view
            .friends
            .iter()
            .map(|friend| {
                let invites = view
                    .invites
                    .iter()
                    .any(|invite| invite.from.account == friend.account);
                let tag = if invites {
                    Some((tr("friends.list.invites_you").to_string(), theme::accent()))
                } else if friend.joinable {
                    Some((tr("friends.list.can_join").to_string(), theme::ok()))
                } else if view.invited.contains(&friend.account) {
                    Some((tr("friends.list.invited").to_string(), theme::muted()))
                } else {
                    None
                };
                CardModel {
                    item: Item::Friend(friend.account),
                    name: friend.name.clone(),
                    level: friend.level,
                    line: presence_line(&friend.presence),
                    dot: Some(Dot::of(friend).color()),
                    tag,
                }
            })
            .collect(),
        Tab::Requests => {
            let invites = view.invites.iter().map(|invite| CardModel {
                item: Item::Invite(invite.from.account),
                name: invite.from.name.clone(),
                level: None,
                line: trf(
                    "friends.list.invite_line",
                    &[("place", &presence_line(&invite.place))],
                ),
                dot: Some(theme::accent()),
                tag: Some((
                    trf("friends.list.left", &[("time", &left(invite.expires_secs))]),
                    theme::accent(),
                )),
            });
            let incoming = view.incoming.iter().map(|request| CardModel {
                item: Item::Incoming(request.player.account),
                name: request.player.name.clone(),
                level: None,
                line: trf(
                    "friends.list.incoming_line",
                    &[("ago", &ago(request.sent_secs))],
                ),
                dot: None,
                tag: Some((tr("friends.list.new").to_string(), theme::ok())),
            });
            let outgoing = view.outgoing.iter().map(|request| CardModel {
                item: Item::Outgoing(request.player.account),
                name: request.player.name.clone(),
                level: None,
                line: trf(
                    "friends.list.outgoing_line",
                    &[("ago", &ago(request.sent_secs))],
                ),
                dot: None,
                tag: None,
            });
            invites.chain(incoming).chain(outgoing).collect()
        }
        Tab::Blocked => view
            .blocked
            .iter()
            .map(|player| CardModel {
                item: Item::Blocked(player.account),
                name: player.name.clone(),
                level: None,
                line: tr("friends.list.blocked_line").to_string(),
                dot: None,
                tag: None,
            })
            .collect(),
    }
}

/// What the pane shows of `item`, and the buttons it offers: Invite only during a game, where a
/// friend can join the player.
fn pane_of(view: &FriendsView, item: Item, in_game: bool) -> Option<PaneModel> {
    let account = item.account();
    let invite = view
        .invites
        .iter()
        .find(|invite| invite.from.account == account);
    let mut lines = Vec::new();
    let mut buttons = Vec::new();
    let mut pair = Vec::new();
    let title = match item {
        Item::Friend(_) => {
            let friend = view.friends.iter().find(|f| f.account == account)?;
            lines.push((presence_line(&friend.presence), Dot::of(friend).color()));
            if let Some(level) = friend.level {
                lines.push((
                    trf("friends.list.level", &[("level", &level_label(level))]),
                    theme::muted(),
                ));
            }
            if let Some(invite) = invite {
                lines.push((
                    trf(
                        "friends.list.invites_you_left",
                        &[("time", &left(invite.expires_secs))],
                    ),
                    theme::accent(),
                ));
                buttons.push((
                    tr("friends.list.accept_invite").to_string(),
                    Act::Join,
                    ButtonVariant::Primary,
                    true,
                ));
                buttons.push((
                    tr("friends.list.decline_invite").to_string(),
                    Act::DeclineInvite,
                    ButtonVariant::Default,
                    true,
                ));
            } else {
                buttons.push((
                    tr("friends.list.join").to_string(),
                    Act::Join,
                    ButtonVariant::Primary,
                    friend.joinable,
                ));
            }
            if in_game {
                let label = if view.invited.contains(&account) {
                    tr("friends.list.invite_again")
                } else {
                    tr("friends.list.invite")
                };
                buttons.push((
                    label.to_string(),
                    Act::Invite,
                    ButtonVariant::Default,
                    friend.is_online(),
                ));
            }
            pair.push((tr("friends.list.remove").to_string(), Act::Remove));
            pair.push((tr("friends.list.block").to_string(), Act::Block));
            friend.name.clone()
        }
        Item::Invite(_) => {
            let invite = invite?;
            lines.push((tr("friends.list.invite_title").to_string(), theme::accent()));
            lines.push((presence_line(&invite.place), theme::text()));
            lines.push((
                trf("friends.list.left", &[("time", &left(invite.expires_secs))]),
                theme::muted(),
            ));
            buttons.push((
                tr("friends.list.join").to_string(),
                Act::Join,
                ButtonVariant::Primary,
                true,
            ));
            buttons.push((
                tr("friends.list.decline_invite").to_string(),
                Act::DeclineInvite,
                ButtonVariant::Default,
                true,
            ));
            invite.from.name.clone()
        }
        Item::Incoming(_) => {
            let request = view.incoming.iter().find(|r| r.player.account == account)?;
            lines.push((tr("friends.list.incoming_title").to_string(), theme::text()));
            lines.push((ago(request.sent_secs), theme::muted()));
            buttons.push((
                tr("friends.list.accept").to_string(),
                Act::Accept,
                ButtonVariant::Primary,
                true,
            ));
            pair.push((tr("friends.list.decline").to_string(), Act::Decline));
            pair.push((tr("friends.list.block").to_string(), Act::Block));
            request.player.name.clone()
        }
        Item::Outgoing(_) => {
            let request = view.outgoing.iter().find(|r| r.player.account == account)?;
            lines.push((tr("friends.list.outgoing_title").to_string(), theme::text()));
            lines.push((ago(request.sent_secs), theme::muted()));
            buttons.push((
                tr("friends.list.cancel_request").to_string(),
                Act::Cancel,
                ButtonVariant::Default,
                true,
            ));
            request.player.name.clone()
        }
        Item::Blocked(_) => {
            let player = view.blocked.iter().find(|p| p.account == account)?;
            lines.push((tr("friends.list.blocked_title").to_string(), theme::muted()));
            buttons.push((
                tr("friends.list.unblock").to_string(),
                Act::Unblock,
                ButtonVariant::Default,
                true,
            ));
            player.name.clone()
        }
    };
    Some(PaneModel {
        title,
        lines,
        buttons,
        pair,
        item,
    })
}

/// Shows what changed in the body and the pane, in place: a card keeps its entity, and with it
/// its hover and the focus, and the list its scroll, while its item shows; the pane keeps its
/// buttons while they do the same. Looked at only when the friends, the age of their view, the
/// account, the tab or the selection changed.
#[allow(clippy::too_many_arguments)]
fn refresh_board(
    mut boards: Query<(&mut Board, &FriendsRoot)>,
    friends: Res<Friends>,
    account: Res<Account>,
    cards: Query<(Entity, &FriendCard, &CardParts)>,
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
        if board.stamp == Some(stamp) {
            continue;
        }
        board.stamp = Some(stamp);
        let view = aged_view
            .get_or_insert_with(|| friends.view().map(|view| aged(view, age)))
            .as_ref();
        let font: Handle<Font> = assets.load(FONT_PATH);
        let in_game = root.context == FriendsContext::Game;
        let body = body_of(logged_in, view, friends.error(), board.tab);
        let focused = list_focus.focus.get();
        let on_card = focused.is_some_and(|focused| cards.contains(focused));
        let on_pane = focused.is_some_and(|focused| board.pane_buttons.contains(&focused));
        let mut lost_focus = false;
        let mut selected_card = None;
        match (board.body.take(), &body, board.parts.list) {
            (Some(Body::Cards(old)), Body::Cards(new), Some(list)) => {
                let mut selected = board.selected;
                let (card, lost) = update_cards(
                    &mut commands,
                    &mut paint,
                    (&cards, list, focused),
                    (&old, new),
                    &mut selected,
                    &font,
                );
                board.selected = selected;
                selected_card = card;
                lost_focus |= lost;
            }
            (old, _, _) if old.as_ref() != Some(&body) => {
                lost_focus |= on_card || on_pane;
                let cards = match &body {
                    Body::Cards(cards) => cards.as_slice(),
                    _ => &[],
                };
                if !cards.iter().any(|card| Some(card.item) == board.selected) {
                    board.selected = cards.first().map(|card| card.item);
                }
                let parts = board.parts;
                let shown = show_body(
                    &mut commands,
                    (parts.body, &body, board.selected),
                    root.context,
                    &font,
                );
                board.parts.pane = shown.pane;
                board.parts.list = shown.list;
                board.parts.facts = None;
                selected_card = shown.selected;
                board.pane = None;
                board.pane_buttons.clear();
            }
            _ => {}
        }
        board.body = Some(body);
        let pane = match (view, board.selected) {
            (Some(view), Some(item)) => pane_of(view, item, in_game),
            _ => None,
        };
        if board.pane.as_ref() != Some(&pane) {
            if let Some(entity) = board.parts.pane {
                let old = board.pane.take().flatten();
                let focused_act = focused
                    .and_then(|focused| board.pane_buttons.iter().position(|&b| b == focused))
                    .and_then(|index| old.as_ref().and_then(|old| old.acts().nth(index)));
                match (&old, &pane, board.parts.facts) {
                    (Some(old), Some(new), Some(facts)) if old.same_buttons(new) => {
                        show_facts(&mut commands, facts, new, &font);
                        relabel_pane(&mut commands, &board.pane_buttons, old, new);
                    }
                    _ => {
                        let (facts, buttons) =
                            show_pane(&mut commands, entity, pane.as_ref(), &font);
                        // the focus goes to the button that does the same, if any
                        let again = focused_act.and_then(|act| {
                            let index = pane.as_ref()?.acts().position(|a| a == act)?;
                            buttons.get(index).copied()
                        });
                        match again {
                            Some(button) => list_focus.focus.set(button, FocusCause::Navigated),
                            None => lost_focus |= on_pane,
                        }
                        board.parts.facts = facts;
                        board.pane_buttons = buttons;
                    }
                }
            }
            board.pane = Some(pane);
        }
        // what had the focus is gone: it goes to the card selected
        if lost_focus {
            let card = selected_card.or_else(|| {
                cards
                    .iter()
                    .find(|(_, card, _)| Some(card.0) == board.selected)
                    .map(|(entity, ..)| entity)
            });
            match card {
                Some(card) => list_focus.set(card, true),
                None => list_focus.set(board.parts.tabs, false),
            }
        }
    }
}

/// Brings the cards of `list` from `old` to `new` in place: the cards of the items still there
/// keep their entity and show their new texts, those gone go, those new come, in the order of
/// `new`. A selection gone moves to the first card. Returns the selected card, and whether the
/// focused card went.
fn update_cards(
    commands: &mut Commands,
    paint: &mut Paint,
    (cards, list, focused): (
        &Query<(Entity, &FriendCard, &CardParts)>,
        Entity,
        Option<Entity>,
    ),
    (old, new): (&[CardModel], &[CardModel]),
    selected: &mut Option<Item>,
    font: &Handle<Font>,
) -> (Option<Entity>, bool) {
    let mut shown: HashMap<Item, (Entity, CardParts)> = cards
        .iter()
        .filter(|(_, _, parts)| parts.list == list)
        .map(|(entity, card, parts)| (card.0, (entity, *parts)))
        .collect();
    let before: HashMap<Item, &CardModel> = old.iter().map(|model| (model.item, model)).collect();
    let mut slots = Vec::with_capacity(new.len());
    let mut entities = HashMap::new();
    for model in new {
        let (card, parts) = match shown.remove(&model.item) {
            Some((card, parts)) => {
                let was = before.get(&model.item).copied();
                if was != Some(model) {
                    paint_card(commands, paint, (card, &parts), was, model);
                }
                (card, parts)
            }
            None => spawn_card(commands, list, model, font),
        };
        slots.push(parts.slot);
        entities.insert(model.item, card);
    }
    let mut lost = false;
    for (card, parts) in shown.into_values() {
        lost |= focused == Some(card);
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
        *selected = new.first().map(|model| model.item);
        if let Some(&card) = selected.and_then(|item| entities.get(&item)) {
            // the list sends no `CardSelected` for a card selected here
            commands.entity(card).insert((Selected, TabIndex(0)));
        }
    }
    (selected.and_then(|item| entities.get(&item).copied()), lost)
}

/// Shows `model` on the card `card`, which showed `was`.
fn paint_card(
    commands: &mut Commands,
    paint: &mut Paint,
    (card, parts): (Entity, &CardParts),
    was: Option<&CardModel>,
    model: &CardModel,
) {
    if was.is_none_or(|was| was.name != model.name) {
        commands
            .entity(card)
            .insert(AccessibleLabel::new(model.name.clone()));
    }
    paint.set(parts.name, &model.name, None);
    let level = model.level.map(level_label).unwrap_or_default();
    paint.set(parts.level, &level, None);
    paint.set(parts.line, &model.line, None);
    let (tag, color) = model.tag.clone().unwrap_or((String::new(), theme::muted()));
    paint.set(parts.tag, &tag, Some(color));
    if let Ok(mut dot) = paint.backgrounds.get_mut(parts.dot) {
        let color = model.dot.unwrap_or(Color::NONE);
        if dot.0 != color {
            dot.0 = color;
        }
    }
}

/// What `show_body` built.
struct Shown {
    pane: Option<Entity>,
    list: Option<Entity>,
    selected: Option<Entity>,
}

/// Shows `body` in place of what the body showed: the cards, the one of `selected` selected,
/// and the pane beside them, or what the tab says instead.
fn show_body(
    commands: &mut Commands,
    (entity, body, selected): (Entity, &Body, Option<Item>),
    context: FriendsContext,
    font: &Handle<Font>,
) -> Shown {
    let nothing = Shown {
        pane: None,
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
    let scroll = spawn_scroll_list(commands, WheelStep::Item);
    commands.entity(scroll.frame).insert(ChildOf(entity));
    commands
        .entity(scroll.list)
        .insert((
            AccessibilityNode(accesskit::Node::new(Role::ListBox)),
            AccessibleLabel::new(tr("friends.list.title")),
        ))
        .observe(select_card);
    let pane = commands
        .spawn((
            Node {
                width: px(PANE_WIDTH),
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
            FriendsPane,
            ChildOf(entity),
        ))
        .id();
    let mut chosen = None;
    for model in cards {
        let (card, _) = spawn_card(commands, scroll.list, model, font);
        if Some(model.item) == selected {
            // the list sends no `CardSelected` for a card selected here
            commands.entity(card).insert((Selected, TabIndex(0)));
            chosen = Some(card);
        }
    }
    Shown {
        pane: Some(pane),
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
                padding: UiRect::all(px(theme::space_xl())),
                border: UiRect::all(px(theme::bevel_width())),
                ..default()
            },
            BackgroundColor(theme::panel()),
            raised_bevel(),
            ChildOf(body),
            children![text(title, theme::font_l(), theme::text(), font)],
        ))
        .id();
    if !line.is_empty() {
        commands.spawn((text(line, theme::font_s(), color, font), ChildOf(notice)));
    }
    notice
}

/// Spawns the card of `model` at the end of `list`, and returns it with its parts.
fn spawn_card(
    commands: &mut Commands,
    list: Entity,
    model: &CardModel,
    font: &Handle<Font>,
) -> (Entity, CardParts) {
    let (slot, card) = spawn_list_card_in_slot(commands, list, &model.name);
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
            ChildOf(card),
        ))
        .id();
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_width: px(0),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(card),
        ))
        .id();
    let row = commands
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
    let name = commands
        .spawn((
            text(&model.name, theme::font_m(), theme::text(), font),
            ChildOf(row),
        ))
        .id();
    let level = model.level.map(level_label).unwrap_or_default();
    let level = commands
        .spawn((
            text(&level, theme::font_s(), theme::accent(), font),
            ChildOf(row),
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
            ChildOf(card),
        ))
        .id();
    let tag = commands
        .spawn((text(&tag, theme::font_s(), color, font), ChildOf(tag_box)))
        .id();
    let parts = CardParts {
        slot,
        list,
        dot,
        name,
        level,
        line,
        tag,
    };
    commands
        .entity(card)
        .insert((FriendCard(model.item), BoardFocus, parts));
    (card, parts)
}

impl PaneModel {
    /// What its buttons do, those of the column then those paired.
    fn acts(&self) -> impl Iterator<Item = Act> + '_ {
        self.buttons
            .iter()
            .map(|button| button.1)
            .chain(self.pair.iter().map(|button| button.1))
    }

    /// Whether `other` has the same buttons, to the labels and whether they can be pressed.
    fn same_buttons(&self, other: &PaneModel) -> bool {
        self.item == other.item
            && self.pair.len() == other.pair.len()
            && self.acts().eq(other.acts())
            && self
                .buttons
                .iter()
                .map(|button| button.2)
                .eq(other.buttons.iter().map(|button| button.2))
    }
}

/// Shows `model` in the pane, in place of what it showed. Returns its column of facts and its
/// buttons, in the order of `PaneModel::acts`.
fn show_pane(
    commands: &mut Commands,
    pane: Entity,
    model: Option<&PaneModel>,
    font: &Handle<Font>,
) -> (Option<Entity>, Vec<Entity>) {
    commands.entity(pane).despawn_related::<Children>();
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
            ChildOf(pane),
        ))
        .id();
    show_facts(commands, facts, model, font);
    let column = commands
        .spawn((
            ArrowNav,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(pane),
        ))
        .id();
    let name = model.title.clone();
    let mut buttons = Vec::new();
    for (label, act, variant, enabled) in &model.buttons {
        let mut entity = commands.spawn((
            button(label, *variant, font.clone()),
            PaneAct(model.item, *act, name.clone()),
            BoardFocus,
            ChildOf(column),
        ));
        if !enabled {
            entity.insert(InteractionDisabled);
        }
        buttons.push(entity.id());
    }
    if model.pair.is_empty() {
        return (Some(facts), buttons);
    }
    let pair = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    for (label, act) in &model.pair {
        let mut button = commands.spawn((
            button(label, ButtonVariant::Default, font.clone()),
            PaneAct(model.item, *act, name.clone()),
            BoardFocus,
            ChildOf(pair),
        ));
        buttons.push(button.id());
        button.entry::<Node>().and_modify(|mut node| {
            // halves of the width, whatever their labels
            node.flex_grow = 1.0;
            node.flex_basis = px(0);
        });
    }
    (Some(facts), buttons)
}

/// Shows the title and the lines of `model` in the column `facts`: plain texts, built again.
fn show_facts(commands: &mut Commands, facts: Entity, model: &PaneModel, font: &Handle<Font>) {
    commands.entity(facts).despawn_related::<Children>();
    let title = commands
        .spawn((
            text(&model.title, theme::font_l(), theme::text(), font),
            Node {
                margin: UiRect::bottom(px(theme::space_s())),
                ..default()
            },
            ChildOf(facts),
        ))
        .id();
    // a name of 20 wide letters breaks rather than leave the pane
    commands
        .entity(title)
        .insert(TextLayout::linebreak(LineBreak::AnyCharacter));
    for (line, color) in &model.lines {
        commands.spawn((text(line, theme::font_s(), *color, font), ChildOf(facts)));
    }
}

/// Shows the labels of `new` on the buttons `buttons` of `old`, which do the same, and whether
/// they can be pressed.
fn relabel_pane(commands: &mut Commands, buttons: &[Entity], old: &PaneModel, new: &PaneModel) {
    let labels = |model: &PaneModel| -> Vec<(String, bool)> {
        model
            .buttons
            .iter()
            .map(|button| (button.0.clone(), button.3))
            .chain(model.pair.iter().map(|button| (button.0.clone(), true)))
            .collect()
    };
    let acts: Vec<Act> = new.acts().collect();
    for (index, ((before, after), &button)) in labels(old)
        .into_iter()
        .zip(labels(new))
        .zip(buttons)
        .enumerate()
    {
        if before.0 != after.0 {
            commands.entity(button).queue(set_label(&after.0));
        }
        if before.1 != after.1 {
            if after.1 {
                commands.entity(button).remove::<InteractionDisabled>();
            } else {
                commands.entity(button).insert(InteractionDisabled);
            }
        }
        if old.title != new.title {
            commands
                .entity(button)
                .insert(PaneAct(new.item, acts[index], new.title.clone()));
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

/// Shows the item of the card just selected in the pane.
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
        self.calls.spawn(file, Some(input), move |client, session| {
            match client.send_friend_request(session, &name) {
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

/// Carries out a button of the pane: a join or an invite, a call to the hub, or the
/// confirmation of a removal or a block.
fn act_on_pane(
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
        calls.spawn(file, None, move |client, session| {
            work(client, session, account_id).map(|()| Some(trf(done, &[("name", &name)])))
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
type Work =
    fn(&crate::account::hub::HubClient, &str, Uuid) -> Result<(), crate::account::hub::HubError>;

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
            calls.spawn(file, None, move |client, session| match act {
                Act::Remove => client
                    .remove_friend(session, account)
                    .map(|()| Some(trf("friends.list.removed", &[("name", &name)]))),
                _ => client
                    .block_player(session, account)
                    .map(|()| Some(trf("friends.list.blocked", &[("name", &name)]))),
            });
        },
    );
}

/// Enter on a focused card joins the friend, or accepts the invite, unless Control is held; on a
/// card with nothing to join, it moves to the first button of the pane.
#[allow(clippy::too_many_arguments)]
fn join_on_enter(
    mut event: On<FocusedInput<KeyboardInput>>,
    cards: Query<&FriendCard>,
    friends: Res<Friends>,
    keys: Res<ButtonInput<KeyCode>>,
    acts: Query<(Entity, &PaneAct, &ChildOf), Without<InteractionDisabled>>,
    columns: Query<&Children, With<ArrowNav>>,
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
    let Some(view) = friends.view() else {
        return;
    };
    let account = card.0.account();
    let invited = view.invites.iter().find(|i| i.from.account == account);
    let name = match card.0 {
        Item::Friend(_) => view
            .friends
            .iter()
            .find(|f| f.account == account && (f.joinable || invited.is_some()))
            .map(|f| f.name.clone()),
        Item::Invite(_) => invited.map(|invite| invite.from.name.clone()),
        _ => None,
    };
    if let Some(name) = name {
        commands.trigger(JoinFriend { account, name });
        return;
    }
    // nothing to join: Enter goes to what can be done, Accept on a request, first in the pane
    let first = acts
        .iter()
        .filter(|(_, act, _)| act.0 == card.0)
        .filter_map(|(entity, _, parent)| {
            let column = columns.get(parent.parent()).ok()?;
            Some((column.iter().position(|child| child == entity)?, entity))
        })
        .min();
    if let Some((_, button)) = first {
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
    calls.spawn(file, None, move |client, session| {
        client.set_friend_settings(session, &wanted).map(|_| None)
    });
}

/// The key of the friends opens their panel during a game, and closes it; Escape closes it too.
#[allow(clippy::too_many_arguments)]
fn friends_key_in_game(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    roots: Query<Entity, With<FriendsRoot>>,
    typing: Query<(), With<EditableText>>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    let in_field = focus.get().is_some_and(|entity| typing.contains(entity));
    let key = !in_field && is_action_just_pressed(GameAction::OpenFriends, &keys, &key_map);
    if let Ok(root) = roots.single() {
        let escape = !in_field && is_action_just_pressed(GameAction::Escape, &keys, &key_map);
        if key || escape {
            commands.entity(root).insert(CloseFriends);
        }
    } else if key && *ui_mode == UIMode::Closed {
        commands.trigger(OpenFriendsPanel { opener: None });
    }
}

/// The key of the friends opens their screen from the menus, and goes back from it.
fn friends_key_in_menus(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    menu: Res<State<MenuState>>,
    mut next: ResMut<NextState<MenuState>>,
) {
    if !is_action_just_pressed(GameAction::OpenFriends, &keys, &key_map) {
        return;
    }
    match menu.get() {
        MenuState::Friends => next.set(MenuState::Main),
        MenuState::Main
        | MenuState::Solo
        | MenuState::Multi
        | MenuState::Hosted
        | MenuState::Skins => next.set(MenuState::Friends),
        _ => {}
    }
}

/// Closes the panel over the game, the focus back where it was.
fn close_panel(
    roots: Query<(Entity, &FriendsRoot), With<CloseFriends>>,
    exists: Query<()>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    for (root, friends_root) in &roots {
        commands.entity(root).despawn();
        match friends_root.restore_focus.filter(|&e| exists.contains(e)) {
            Some(opener) => focus.set(opener, FocusCause::Navigated),
            None => focus.clear(),
        }
    }
}

/// The marks of the Friends button of the main menu: how many friends are online, and how many
/// requests and invites wait.
#[derive(Component, Default, PartialEq, Eq)]
pub struct FriendsBadge {
    shown: Option<(usize, usize)>,
}

/// Keeps the marks of the Friends buttons in step with the friends.
fn show_badges(
    mut badges: Query<(Entity, &mut FriendsBadge)>,
    friends: Res<Friends>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let wanted = (friends.online(), friends.waiting());
    for (badge, mut shown) in &mut badges {
        if shown.shown == Some(wanted) {
            continue;
        }
        shown.shown = Some(wanted);
        let font: Handle<Font> = assets.load(FONT_PATH);
        commands.entity(badge).despawn_related::<Children>();
        let (online, waiting) = wanted;
        if online > 0 {
            commands.spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_xs()),
                    ..default()
                },
                ChildOf(badge),
                children![
                    (
                        Node {
                            width: px(8),
                            height: px(8),
                            ..default()
                        },
                        BackgroundColor(theme::ok()),
                    ),
                    (
                        Text::new(online.to_string()),
                        TextFont {
                            font: font.clone().into(),
                            font_size: px(theme::font_s()).into(),
                            ..default()
                        },
                        TextColor(theme::muted()),
                    ),
                ],
            ));
        }
        if waiting > 0 {
            commands.spawn((
                Name::new("Friends waiting"),
                Node {
                    min_width: px(22),
                    padding: UiRect::axes(px(theme::space_xs()), px(0)),
                    justify_content: JustifyContent::Center,
                    border: UiRect::all(px(theme::bevel_width())),
                    ..default()
                },
                BackgroundColor(theme::accent()),
                BorderColor {
                    top: theme::accent_hi(),
                    left: theme::accent_hi(),
                    bottom: theme::accent_lo(),
                    right: theme::accent_lo(),
                },
                ChildOf(badge),
                children![(
                    Text::new(waiting.to_string()),
                    TextFont {
                        font: font.into(),
                        font_size: px(theme::font_s()).into(),
                        ..default()
                    },
                    TextColor(theme::panel()),
                )],
            ));
        }
    }
}

/// The marks of a Friends button, at its right end inside it.
pub fn friends_badge() -> impl Bundle {
    (
        FriendsBadge::default(),
        Node {
            position_type: PositionType::Absolute,
            right: px(theme::space_m()),
            top: px(0),
            bottom: px(0),
            align_items: AlignItems::Center,
            column_gap: px(theme::space_s()),
            ..default()
        },
        Pickable::IGNORE,
    )
}

#[cfg(test)]
mod tests {
    use rustcraft_protocol::friends::{Friend, FriendRequest, PlayInvite, Player};

    use super::*;

    fn player(id: u128, name: &str) -> Player {
        Player {
            account: Uuid::from_u128(id),
            name: name.into(),
        }
    }

    fn view() -> FriendsView {
        FriendsView {
            friends: vec![
                Friend {
                    account: Uuid::from_u128(1),
                    name: "Casey".into(),
                    presence: Presence::Hosting { guests: 1, max: 4 },
                    joinable: true,
                    level: Some(12),
                    friends_for_secs: 100,
                },
                Friend {
                    account: Uuid::from_u128(2),
                    name: "Sam".into(),
                    presence: Presence::Offline {
                        seen_secs: Some(7_200),
                    },
                    joinable: false,
                    level: None,
                    friends_for_secs: 100,
                },
            ],
            incoming: vec![FriendRequest {
                player: player(3, "Robin"),
                sent_secs: 120,
            }],
            outgoing: vec![FriendRequest {
                player: player(4, "Alex"),
                sent_secs: 30,
            }],
            invites: vec![PlayInvite {
                from: player(1, "Casey"),
                place: Presence::Hosting { guests: 1, max: 4 },
                sent_secs: 20,
                expires_secs: 280,
            }],
            invited: vec![Uuid::from_u128(2)],
            blocked: vec![player(5, "Griefer")],
            settings: FriendSettings::default(),
        }
    }

    #[test]
    fn each_tab_lists_its_cards_in_order() {
        let view = view();
        let items = |tab| -> Vec<Item> { cards_of(&view, tab).iter().map(|c| c.item).collect() };
        let id = Uuid::from_u128;
        assert_eq!(
            items(Tab::Friends),
            [Item::Friend(id(1)), Item::Friend(id(2))]
        );
        assert_eq!(
            items(Tab::Requests),
            [
                Item::Invite(id(1)),
                Item::Incoming(id(3)),
                Item::Outgoing(id(4))
            ]
        );
        assert_eq!(items(Tab::Blocked), [Item::Blocked(id(5))]);
        let friends = cards_of(&view, Tab::Friends);
        assert_eq!(friends[0].tag.as_ref().unwrap().0, "Invites you");
        assert_eq!(friends[1].line, "Offline \u{b7} seen 2 h ago");
        assert_eq!(friends[1].tag.as_ref().unwrap().0, "Invited");
        assert_eq!(Tab::Requests.label(Some(&view)), "Requests (2)");
        assert_eq!(Tab::Friends.label(Some(&view)), "Friends (2)");
        assert_eq!(Tab::Blocked.label(None), "Blocked");
    }

    #[test]
    fn the_pane_offers_what_can_be_done_where_the_player_is() {
        let view = view();
        let id = Uuid::from_u128;
        let acts = |item, in_game| -> Vec<(Act, bool)> {
            let pane = pane_of(&view, item, in_game).unwrap();
            pane.buttons
                .iter()
                .map(|(_, act, _, enabled)| (*act, *enabled))
                .chain(pane.pair.iter().map(|(_, act)| (*act, true)))
                .collect()
        };
        // an invite to accept, and nothing to invite from the menus
        assert_eq!(
            acts(Item::Friend(id(1)), false),
            [
                (Act::Join, true),
                (Act::DeclineInvite, true),
                (Act::Remove, true),
                (Act::Block, true)
            ]
        );
        // offline: no join, no invite
        assert_eq!(
            acts(Item::Friend(id(2)), true),
            [
                (Act::Join, false),
                (Act::Invite, false),
                (Act::Remove, true),
                (Act::Block, true)
            ]
        );
        assert_eq!(
            acts(Item::Incoming(id(3)), false),
            [
                (Act::Accept, true),
                (Act::Decline, true),
                (Act::Block, true)
            ]
        );
        assert_eq!(acts(Item::Outgoing(id(4)), false), [(Act::Cancel, true)]);
        assert_eq!(acts(Item::Blocked(id(5)), false), [(Act::Unblock, true)]);
        assert_eq!(pane_of(&view, Item::Friend(id(9)), false), None);
    }
}
