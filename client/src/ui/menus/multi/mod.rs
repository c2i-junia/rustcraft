//! The Multiplayer screen: the saved servers as cards with their status, and a detail pane for
//! the selected one with Join, Edit and Remove. Join with a code (`friends`), Refresh (F5) and
//! Add server (Ctrl+N) sit in the title bar, after the tabs Servers and Hosted worlds (`hosted`).
//!
//! The cards are always built again from `servers.ron` once a server was added, edited or
//! removed; their statuses live on the screen's root (`status::StatusBoard`), asked on threads,
//! and never wait for the network on the frame. Joining resolves the address on a thread too.

pub mod dialogs;
pub mod friends;
pub mod friends_here;
pub mod hosted;
pub mod hosted_dialogs;
pub mod status;

use crate::i18n::{tr, trf};
use std::io;
use std::net::SocketAddr;

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    ecs::system::SystemParam,
    input::{keyboard::KeyboardInput, ButtonState},
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        FocusedInput, InputFocus,
    },
    prelude::*,
    ui::{InteractionDisabled, Selected},
    ui_widgets::{observe, Activate},
};
use shared::GameFolderPaths;

use super::account::require_account;
use super::background::menu_background;
use super::servers::{offer_official_server, read_servers, ServerItem};
use super::{
    follow_focus_with_hints, list_hint_bar, neighbour, returning_card, text, ListEmpty, ListFocus,
    ListHints, ListUnreadable, LockedCard, MenuState,
};
use crate::account::{Account, ExplicitPlayerName};
use crate::constants::SERVER_LIST_SAVE_NAME;
use crate::network::address::{parse_server_address, AddressResolver};
use crate::network::official::join_official_network;
use crate::network::prefetch::OfficialPrefetch;
use crate::network::session::{SessionEnd, SessionOrigin};
use crate::network::status::{InFlight, ServerStatus, StatusProbe};
use crate::network::{TargetServer, TargetServerState};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::menus::modal_open;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::ArrowNav;
use crate::ui::widgets::hints::{Hint, HINT_BAR_HEIGHT};
use crate::ui::widgets::list::{
    cards_of, spawn_list_card, spawn_scroll_list, CardSelected, WheelStep,
};
use crate::ui::widgets::raised_bevel;
use crate::world::GraphicsSettings;
use dialogs::{
    open_add_server_dialog, open_edit_server_dialog, open_remove_server_dialog, ServersChanged,
};
use status::{
    can_join, card_status_node, pane_status, ping_every_server, show_card_status, status_dot,
    StatusBoard,
};

/// The title of the tab of the servers.
pub const SERVERS_TITLE: &str = "servers.title";

/// A server card, and the server it shows.
#[derive(Component)]
pub struct ServerCard(pub ServerItem);

/// The list of the server cards: the scroll area they sit in.
#[derive(Component)]
pub struct ServerList;

/// The detail pane of the selected server, hidden while there is no server.
#[derive(Component)]
pub struct ServerDetail;

/// What the selected server shows in the detail pane, above its buttons.
#[derive(Component)]
struct ServerFacts;

/// A button of the detail pane, which acts on the selected server.
#[derive(Component, Clone, Copy)]
pub enum ServerAction {
    Join,
    Edit,
    Remove,
}

/// The line under the buttons of the detail pane: why an action failed (`theme::danger()`), or the
/// host a join is looking up (`theme::muted()`); hidden while it is empty.
#[derive(Component)]
pub struct ServerError;

/// The Add server button of the title bar.
#[derive(Component)]
pub struct AddServerButton;

/// The Refresh button of the title bar.
#[derive(Component)]
pub struct RefreshButton;

/// The Back button, which has the focus while the list cannot be read.
#[derive(Component)]
struct BackButton;

/// A join of `server` waiting for its address to resolve, on the screen's root: leaving the
/// screen drops it.
#[derive(Component)]
struct PendingJoin {
    server: ServerItem,
    host: String,
    address: InFlight<io::Result<SocketAddr>>,
}

/// The hint bar of the screen.
#[derive(Component, Default)]
struct MultiHints;

const REFRESH_HINT: Hint = Hint {
    keys: "F5",
    action: "Refresh",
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
        action: "Join",
    },
    Hint {
        keys: "Del",
        action: "Remove",
    },
    REFRESH_HINT,
    BACK_HINT,
];

/// The key hints while the official server has the focus: it cannot be removed.
pub const OFFICIAL_CARD_HINTS: [Hint; 4] = [
    Hint {
        keys: "↑↓",
        action: "Select",
    },
    Hint {
        keys: "Enter",
        action: "Join",
    },
    REFRESH_HINT,
    BACK_HINT,
];

/// The key hints while anything else has the focus.
pub const SCREEN_HINTS: [Hint; 5] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    Hint {
        keys: "Ctrl+N",
        action: "Add server",
    },
    REFRESH_HINT,
    BACK_HINT,
];

/// The key hints while the list is empty: Refresh does nothing then.
const EMPTY_HINTS: [Hint; 4] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    Hint {
        keys: "Ctrl+N",
        action: "Add server",
    },
    BACK_HINT,
];

/// The key hints while `servers.ron` cannot be read: Add server and Refresh do nothing then.
const UNREADABLE_HINTS: [Hint; 3] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    BACK_HINT,
];

impl ListHints for MultiHints {
    const CARDS: &'static [Hint] = &CARD_HINTS;
    const LOCKED_CARD: &'static [Hint] = &OFFICIAL_CARD_HINTS;
    const SCREEN: &'static [Hint] = &SCREEN_HINTS;
    const EMPTY: &'static [Hint] = &EMPTY_HINTS;
    const UNREADABLE: &'static [Hint] = &UNREADABLE_HINTS;
}

/// The width of the detail pane.
const DETAIL_WIDTH: f32 = 280.0;

/// The line of the screen while `servers.ron` cannot be read.
const UNREADABLE: &str = "servers.unreadable";

/// The Multiplayer screen and its dialogs.
pub fn multi_plugin(app: &mut App) {
    dialogs::plugin(app);
    friends::plugin(app);
    friends_here::plugin(app);
    hosted::plugin(app);
    status::plugin(app);
    app.init_resource::<StatusProbe>()
        .init_resource::<AddressResolver>()
        .init_resource::<OfficialPrefetch>()
        .add_systems(OnEnter(MenuState::Multi), multi_setup)
        // in every state: what is prepared is kept, or dropped, out of the screen too
        .add_systems(Update, prepare_official_join)
        .add_systems(
            Update,
            (
                // after Ctrl+N, which drops a join along with opening its dialog
                finish_join
                    .run_if(not(modal_open))
                    .after(dialogs::open_add_server_on_ctrl_n),
                follow_focus_with_hints::<MultiHints>,
            )
                .run_if(in_state(MenuState::Multi)),
        )
        .add_observer(show_changed_servers)
        .add_observer(join_or_remove_on_key)
        .add_observer(act_on_selected_server)
        .add_observer(join_official)
        .add_observer(join_after_log_in);
}

/// Puts the official server in the list once, spawns the screen, then lists the servers, which asks them for their status, the card of a
/// cancelled session's server focused.
fn multi_setup(
    end: Option<Res<SessionEnd>>,
    paths: Res<GameFolderPaths>,
    mut commands: Commands,
    assets: Res<AssetServer>,
) {
    if let Err(e) = offer_official_server(&paths.game_folder_path) {
        warn!("Cannot put the official server in the server list: {e}");
    }
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            menu_background(&assets),
            DespawnOnExit(MenuState::Multi),
            TabGroup::new(0),
            StatusBoard::default(),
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
    let tabs = hosted::multiplayer_tabs(&mut commands, 0, font.clone());
    let title = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(content),
        ))
        .add_child(tabs)
        .id();
    commands.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(title),
    ));
    commands.spawn((
        button(tr("friends.join"), ButtonVariant::Default, font.clone()),
        friends::JoinCodeButton,
        observe(friends::open_join_code_dialog),
        ChildOf(title),
    ));
    commands.spawn((
        button(tr("servers.refresh"), ButtonVariant::Default, font.clone()),
        RefreshButton,
        observe(refresh),
        ChildOf(title),
    ));
    commands.spawn((
        button(tr("servers.add"), ButtonVariant::Default, font.clone()),
        AddServerButton,
        observe(open_add_server),
        ChildOf(title),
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
            ServerList,
            // the role before the label: the label's default node must not win
            AccessibilityNode(accesskit::Node::new(Role::ListBox)),
            AccessibleLabel::new(tr(SERVERS_TITLE)),
        ))
        .observe(show_selected_server);
    spawn_detail_pane(&mut commands, body, &font);
    commands.spawn((
        Node::default(),
        ChildOf(content),
        children![(
            button(tr("common.back"), ButtonVariant::Default, font.clone()),
            BackButton,
            observe(
                |_: On<Activate>, mut menu_state: ResMut<NextState<MenuState>>| {
                    menu_state.set(MenuState::Main);
                }
            ),
        )],
    ));
    commands.spawn((list_hint_bar::<MultiHints>(&assets), ChildOf(root)));
    commands.trigger(ServersChanged {
        focus: returning_card(end.as_deref(), false),
        error: None,
    });
    commands.remove_resource::<SessionEnd>();
}

/// Spawns the detail pane in `body`: the facts of the selected server, Join, Edit and Remove, and
/// the line of a failure.
fn spawn_detail_pane(commands: &mut Commands, body: Entity, font: &Handle<Font>) {
    let pane = commands
        .spawn((
            ServerDetail,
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
        ServerFacts,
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
                button(tr("servers.join"), ButtonVariant::Primary, font.clone()),
                ServerAction::Join,
            )],
        ))
        .id();
    // side by side under Join, as Rename and Delete under Play in Singleplayer
    let pair = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(buttons),
        ))
        .id();
    // red only in the confirmation: Join stays the one strong action
    for (label, action) in [
        (tr("servers.edit"), ServerAction::Edit),
        (tr("common.remove"), ServerAction::Remove),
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
        ServerError,
        text("", theme::font_s(), theme::danger(), font),
        Node {
            display: Display::None,
            ..default()
        },
        ChildOf(actions),
    ));
}

/// Despawns what `list` shows and shows the empty state: `title`, `line` under it, and `error`
/// under them; the detail pane, which shows it otherwise, is hidden.
fn show_empty(
    commands: &mut Commands,
    list: Entity,
    (title, line): (&str, &str),
    error: Option<&str>,
    font: &Handle<Font>,
) {
    commands.entity(list).despawn_related::<Children>();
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
                text(title, theme::font_l(), theme::text(), font),
                text(line, theme::font_s(), theme::muted(), font),
            ],
        ))
        .id();
    if let Some(message) = error {
        commands.spawn((
            text(message, theme::font_s(), theme::danger(), font),
            ChildOf(empty),
        ));
    }
}

/// Despawns the cards and spawns one per server, in order, with what `board` knows of it;
/// returns them. Shows the empty state when there is none, with `error` under it.
fn show_servers(
    commands: &mut Commands,
    list: Entity,
    servers: &[ServerItem],
    error: Option<&str>,
    board: &StatusBoard,
    font: &Handle<Font>,
) -> Vec<Entity> {
    if servers.is_empty() {
        let empty = (tr("servers.empty"), tr("servers.empty_hint"));
        show_empty(commands, list, empty, error, font);
        return Vec::new();
    }
    commands.entity(list).despawn_related::<Children>();
    servers
        .iter()
        .map(|server| {
            let card = spawn_list_card(commands, list, &server.name);
            // the official server stays: no key removes it
            if server.is_official() {
                commands.entity(card).insert(LockedCard);
            }
            let status = board.status(&server.ip);
            // each text in a box of its own: a text that shrinks itself adds its height at the
            // narrowest, a letter a line, to the content size of the list
            let boxed = |content| {
                (
                    Node {
                        min_width: px(0),
                        ..default()
                    },
                    children![content],
                )
            };
            commands.entity(card).insert((
                ServerCard(server.clone()),
                children![
                    status_dot(&status),
                    (
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            min_width: px(0),
                            row_gap: px(theme::space_xs()),
                            ..default()
                        },
                        children![
                            boxed(text(&server.name, theme::font_m(), theme::text(), font)),
                            boxed(text(
                                shown_address(server),
                                theme::font_s(),
                                theme::muted(),
                                font
                            )),
                        ],
                    ),
                ],
            ));
            // the friends playing on the official network, before its status
            if server.is_official() {
                commands.spawn((
                    friends_here::card_friends(friends_here::Place::Official),
                    ChildOf(card),
                ));
            }
            let side = commands.spawn((card_status_node(), ChildOf(card))).id();
            show_card_status(commands, side, &status, font);
            card
        })
        .collect()
}

/// The address of `server` as its card and the pane show it: what the official server is, which
/// has none a player would read.
fn shown_address(server: &ServerItem) -> &str {
    if server.is_official() {
        tr("servers.official_address")
    } else {
        &server.ip
    }
}

/// Shows `server`, of the status `status`, in the detail pane, in place of what it showed.
fn show_detail(
    commands: &mut Commands,
    facts: Entity,
    server: &ServerItem,
    status: &ServerStatus,
    font: &Handle<Font>,
) {
    commands.entity(facts).despawn_related::<Children>();
    let (headline, color, line) = pane_status(status);
    let mut show = |content: &str, size: f32, color: Color| {
        commands
            .spawn((text(content, size, color, font), ChildOf(facts)))
            .id()
    };
    show(&server.name, theme::font_l(), theme::text());
    show(shown_address(server), theme::font_s(), theme::muted());
    let headline = show(&headline, theme::font_m(), color);
    if !line.is_empty() {
        show(&line, theme::font_s(), theme::muted());
    }
    commands.entity(headline).insert(Node {
        margin: UiRect::top(px(theme::space_s())),
        ..default()
    });
    if server.is_official() {
        commands.spawn((
            friends_here::pane_friends(friends_here::Place::Official),
            ChildOf(facts),
        ));
    }
}

/// Enables Join in the detail pane for a server of `status`, or disables it; Edit and Remove too,
/// which the official server does not have: it has no address to change, and removed it would
/// never come back (`offer_official_server`).
fn allow_join(commands: &mut Commands, status: &ServerStatus) {
    let join = can_join(status);
    let edit = !matches!(status, ServerStatus::Official);
    commands.queue(move |world: &mut World| {
        let mut actions = world.query::<(Entity, &ServerAction)>();
        let buttons: Vec<(Entity, bool)> = actions
            .iter(world)
            .map(|(entity, action)| match action {
                ServerAction::Join => (entity, join),
                ServerAction::Edit | ServerAction::Remove => (entity, edit),
            })
            .collect();
        for (button, allowed) in buttons {
            let mut button = world.entity_mut(button);
            if allowed {
                button.remove::<InteractionDisabled>();
            } else if !button.contains::<InteractionDisabled>() {
                button.insert(InteractionDisabled);
            }
        }
    });
}

/// The line under the buttons of the detail pane.
type ErrorLines<'w, 's> = Query<
    'w,
    's,
    (&'static mut Text, &'static mut TextColor, &'static mut Node),
    (With<ServerError>, Without<ServerDetail>),
>;

/// Shows `message` in its colour under the buttons of the detail pane, or hides the line for
/// `None`.
fn show_server_error(errors: &mut ErrorLines, message: Option<(String, Color)>) {
    for (mut text, mut color, mut node) in errors.iter_mut() {
        node.display = if message.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        let (content, tint) = message.clone().unwrap_or((String::new(), theme::danger()));
        text.0 = content;
        color.0 = tint;
    }
}

/// The names of the server cards, from the top of the list.
fn card_names(
    lists: &Query<Entity, With<ServerList>>,
    children: &Query<&Children>,
    cards: &Query<&ServerCard>,
) -> Vec<String> {
    lists
        .iter()
        .flat_map(|list| cards_of(list, children))
        .filter_map(|card| cards.get(card).ok())
        .map(|card| card.0.name.clone())
        .collect()
}

/// Lists the servers of `servers.ron` again, asks those the board does not know for their
/// status, selects and focuses the card of `focus`, else the first card, and shows `error` under
/// the buttons of the detail pane. Without a server, the detail pane hides, its buttons leave the
/// tab order, Refresh is disabled and Add server takes the focus; while the file cannot be read,
/// Add server and Refresh are disabled and Back takes it.
#[allow(clippy::too_many_arguments)]
fn show_changed_servers(
    changed: On<ServersChanged>,
    lists: Query<Entity, With<ServerList>>,
    mut boards: Query<&mut StatusBoard>,
    mut panes: Query<&mut Node, With<ServerDetail>>,
    mut actions: Query<&mut TabIndex, With<ServerAction>>,
    facts: Query<Entity, With<ServerFacts>>,
    title_buttons: Query<
        (Entity, Has<AddServerButton>),
        Or<(With<AddServerButton>, With<RefreshButton>)>,
    >,
    back: Query<Entity, With<BackButton>>,
    mut errors: ErrorLines,
    mut list_focus: ListFocus,
    paths: Res<GameFolderPaths>,
    probe: Res<StatusProbe>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let (Ok(list), Ok(mut board)) = (lists.single(), boards.single_mut()) else {
        return;
    };
    let font: Handle<Font> = assets.load(FONT_PATH);
    let path = paths.game_folder_path.join(SERVER_LIST_SAVE_NAME);
    let read = read_servers(&path);
    let servers = read.as_deref().unwrap_or_default();
    // a server gone, or added again, is asked afresh: no stale status, no orphan probe
    board.keep_only(servers.iter().map(|server| server.ip.as_str()));
    for server in servers {
        if !board.knows(&server.ip) {
            board.ping(&server.ip, *probe);
        }
    }
    let cards = match &read {
        Ok(servers) => show_servers(&mut commands, list, servers, changed.error, &board, &font),
        Err(e) => {
            error!("Cannot read the server list {path:?}, it will be left as it is: {e}");
            let unreadable = (tr(UNREADABLE), tr("servers.unreadable_hint"));
            show_empty(&mut commands, list, unreadable, changed.error, &font);
            Vec::new()
        }
    };
    if read.is_ok() {
        commands.entity(list).remove::<ListUnreadable>();
    } else {
        commands.entity(list).insert(ListUnreadable);
    }
    if read.is_ok() && servers.is_empty() {
        commands.entity(list).insert(ListEmpty);
    } else {
        commands.entity(list).remove::<ListEmpty>();
    }
    let mut add_server = None;
    for (button, is_add) in &title_buttons {
        // Add server needs a list it can write; Refresh a server to ask
        if read.is_ok() && (is_add || !servers.is_empty()) {
            commands.entity(button).remove::<InteractionDisabled>();
        } else {
            commands.entity(button).insert(InteractionDisabled);
        }
        if is_add {
            add_server = Some(button);
        }
    }
    let chosen = changed
        .focus
        .as_ref()
        .and_then(|name| servers.iter().position(|server| &server.name == name))
        .unwrap_or(0);
    let shown = match (cards.get(chosen), facts.single()) {
        // the list sends no `CardSelected` for a card selected here: the pane is filled now
        (Some(&card), Ok(facts)) => {
            commands.entity(card).insert((Selected, TabIndex(0)));
            list_focus.set(card, true);
            let status = board.status(&servers[chosen].ip);
            show_detail(&mut commands, facts, &servers[chosen], &status, &font);
            allow_join(&mut commands, &status);
            true
        }
        _ => {
            let fallback = if read.is_ok() {
                add_server
            } else {
                back.single().ok()
            };
            if let Some(fallback) = fallback {
                list_focus.set(fallback, false);
            }
            false
        }
    };
    for mut pane in &mut panes {
        pane.display = if shown { Display::Flex } else { Display::None };
    }
    // a hidden button would still take Tab
    for mut tab_index in &mut actions {
        tab_index.set_if_neq(TabIndex(if shown { 0 } else { -1 }));
    }
    show_server_error(
        &mut errors,
        changed
            .error
            .map(|error| (error.to_string(), theme::danger())),
    );
}

/// Shows the server of the card just selected in the detail pane.
fn show_selected_server(
    selected: On<CardSelected>,
    cards: Query<&ServerCard>,
    boards: Query<&StatusBoard>,
    facts: Query<Entity, With<ServerFacts>>,
    mut errors: ErrorLines,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let (Ok(card), Ok(board), Ok(facts)) =
        (cards.get(selected.card), boards.single(), facts.single())
    else {
        return;
    };
    let status = board.status(&card.0.ip);
    let font = assets.load(FONT_PATH);
    show_detail(&mut commands, facts, &card.0, &status, &font);
    allow_join(&mut commands, &status);
    cancel_join(&mut commands);
    show_server_error(&mut errors, None);
}

/// Starts joining `server`, unless its status says it cannot be joined: its address resolves on
/// a thread, and `finish_join` hands it over. The screen's `root` holds the join, and the pane
/// says which host is looked up while it is not an IP address.
fn start_join(
    commands: &mut Commands,
    root: Entity,
    server: &ServerItem,
    status: &ServerStatus,
    (resolver, gate): (AddressResolver, (Option<&Account>, bool)),
    errors: &mut ErrorLines,
) {
    if !can_join(status) {
        return;
    }
    if server.is_official() {
        commands.trigger(JoinOfficial);
        return;
    }
    // every server is played with an account; solo needs none
    let again = server.clone();
    if !require_account(commands, gate, move |world: &mut World| {
        world.trigger(JoinAfterLogIn(again));
    }) {
        return;
    }
    let Ok(address) = parse_server_address(&server.ip) else {
        return;
    };
    let looking_up = (!address.is_ip()).then(|| {
        (
            trf("servers.looking_up", &[("host", &address.host)]),
            theme::muted(),
        )
    });
    show_server_error(errors, looking_up);
    let host = address.host.clone();
    commands.entity(root).insert(PendingJoin {
        server: server.clone(),
        host,
        address: InFlight::spawn(
            Err(io::Error::other("cannot start the lookup")),
            move || (resolver.0)(&address),
        ),
    });
}

/// A join of the official server, which goes through the hub (`join_official`).
#[derive(Event)]
pub(crate) struct JoinOfficial;

/// What a join of the official server needs to open a session.
#[derive(SystemParam)]
pub struct OfficialJoin<'w> {
    probe: Res<'w, StatusProbe>,
    resolver: Res<'w, AddressResolver>,
    target: ResMut<'w, TargetServer>,
    game: ResMut<'w, NextState<GameState>>,
    menu: ResMut<'w, NextState<MenuState>>,
}

/// Joins the official network with the account, or, for a player not logged in, opens the
/// Account dialog, which logs in or creates one, then joins.
fn join_official(
    _: On<JoinOfficial>,
    account: Option<Res<Account>>,
    mut official: OfficialJoin,
    mut commands: Commands,
) {
    cancel_join(&mut commands);
    // the official network takes an account, whatever name the game was given
    if !require_account(
        &mut commands,
        (account.as_deref(), false),
        |world: &mut World| {
            world.trigger(JoinOfficial);
        },
    ) {
        return;
    }
    if let Some(Account::LoggedIn(file)) = account.as_deref() {
        join_official_network(
            file,
            (*official.probe, *official.resolver),
            &mut official.target,
            &mut commands,
            (&mut official.game, &mut official.menu),
        );
    }
}

/// A join of the server of a card, asked again once the player logged in (`start_join`).
#[derive(Event)]
struct JoinAfterLogIn(ServerItem);

/// Joins the server once the player logged in, if the screen of the servers is still open.
fn join_after_log_in(
    join: On<JoinAfterLogIn>,
    roots: Query<(Entity, &StatusBoard)>,
    (account, explicit): (Option<Res<Account>>, Option<Res<ExplicitPlayerName>>),
    mut errors: ErrorLines,
    resolver: Res<AddressResolver>,
    mut commands: Commands,
) {
    if let Ok((root, board)) = roots.single() {
        let status = board.status(&join.0.ip);
        start_join(
            &mut commands,
            root,
            &join.0,
            &status,
            (*resolver, (account.as_deref(), explicit.is_some())),
            &mut errors,
        );
    }
}

/// Prepares the join of the official server while its card is selected on this screen, with an
/// account logged in (`OfficialPrefetch`), and drops what was prepared once the game may no
/// longer prepare things in the background (`GraphicsSettings::preload`).
fn prepare_official_join(
    mut prefetch: ResMut<OfficialPrefetch>,
    graphics: Option<Res<GraphicsSettings>>,
    account: Option<Res<Account>>,
    menu: Option<Res<State<MenuState>>>,
    selected: Query<&ServerCard, With<Selected>>,
    seams: (Res<StatusProbe>, Res<AddressResolver>),
) {
    if !graphics.is_some_and(|graphics| graphics.preload) {
        if !prefetch.is_idle() {
            info!("Dropping the join of the official server prepared in the background");
            prefetch.clear();
        }
        return;
    }
    let on_official = menu.is_some_and(|menu| *menu.get() == MenuState::Multi)
        && selected.iter().any(|card| card.0.is_official());
    let wanted = match account.as_deref() {
        Some(Account::LoggedIn(file)) if on_official => Some(file),
        _ => None,
    };
    prefetch.drive(wanted, (*seams.0, *seams.1), web_time::Instant::now());
}

/// Drops the join still looking up its address, if there is one, and the line that says so:
/// the player has moved on, to another server or to a dialog.
pub(super) fn cancel_join(commands: &mut Commands) {
    commands.queue(|world: &mut World| {
        let mut pending = world.query_filtered::<Entity, With<PendingJoin>>();
        let roots: Vec<Entity> = pending.iter(world).collect();
        if roots.is_empty() {
            return;
        }
        for root in roots {
            world.entity_mut(root).remove::<PendingJoin>();
        }
        let mut lines = world.query_filtered::<(&mut Text, &mut Node), With<ServerError>>();
        for (mut text, mut node) in lines.iter_mut(world) {
            text.0.clear();
            node.display = Display::None;
        }
    });
}

/// Hands the address of a join over to the connection once it is resolved, or says the host
/// was not found. A join resolved in the frame the screen is left, by Escape, is dropped.
fn finish_join(
    pending: Query<(Entity, &PendingJoin)>,
    mut errors: ErrorLines,
    mut target: ResMut<TargetServer>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    for (root, join) in &pending {
        let Some(result) = join.address.take() else {
            continue;
        };
        commands.entity(root).remove::<PendingJoin>();
        if !matches!(*menu, NextState::Unchanged) {
            continue;
        }
        match result {
            Ok(address) => join_server(
                &join.server,
                address,
                &mut target,
                &mut commands,
                &mut game,
                &mut menu,
            ),
            Err(e) => {
                warn!("Cannot find the server {:?}: {e}", join.host);
                let message = trf("servers.cannot_find", &[("host", &join.host)]);
                show_server_error(&mut errors, Some((message, theme::danger())));
            }
        }
    }
}

/// Sets `address`, which the address of `server` resolved to, as the server to connect to and
/// leaves the menus for the connecting card, unless the game already leaves them this frame.
pub fn join_server(
    server: &ServerItem,
    address: SocketAddr,
    target: &mut TargetServer,
    commands: &mut Commands,
    game: &mut NextState<GameState>,
    menu: &mut NextState<MenuState>,
) {
    if !matches!(game, NextState::Unchanged) {
        return;
    }
    info!("Joining the server at {address}");
    commands.insert_resource(SessionOrigin::Server {
        name: server.name.clone(),
        ip: server.ip.clone(),
        address,
        realm: None,
        network: None,
    });
    target.address = Some(address);
    target.state = TargetServerState::Initial;
    game.set(GameState::PreGameLoading);
    menu.set(MenuState::Disabled);
}

/// Enter on a focused card joins its server, unless Control is held; Delete asks to remove it.
#[allow(clippy::too_many_arguments)]
fn join_or_remove_on_key(
    mut event: On<FocusedInput<KeyboardInput>>,
    cards: Query<&ServerCard>,
    roots: Query<(Entity, &StatusBoard)>,
    lists: Query<Entity, With<ServerList>>,
    children: Query<&Children>,
    mut errors: ErrorLines,
    (resolver, account, explicit): (
        Res<AddressResolver>,
        Option<Res<Account>>,
        Option<Res<ExplicitPlayerName>>,
    ),
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    assets: Res<AssetServer>,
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
    match input.key_code {
        KeyCode::Enter | KeyCode::NumpadEnter if !control => {
            if let Ok((root, board)) = roots.single() {
                let status = board.status(&card.0.ip);
                start_join(
                    &mut commands,
                    root,
                    &card.0,
                    &status,
                    (*resolver, (account.as_deref(), explicit.is_some())),
                    &mut errors,
                );
            }
        }
        // the official server stays
        KeyCode::Delete if !card.0.is_official() => {
            let next = neighbour(&card_names(&lists, &children, &cards), &card.0.name);
            open_remove_server_dialog(&mut commands, &assets, &focus, &card.0, next);
        }
        _ => return,
    }
    event.propagate(false);
}

/// Carries out the button of the detail pane that was activated, on the selected server.
#[allow(clippy::too_many_arguments)]
fn act_on_selected_server(
    activate: On<Activate>,
    actions: Query<&ServerAction>,
    selected_cards: Query<&ServerCard, With<Selected>>,
    roots: Query<(Entity, &StatusBoard)>,
    lists: Query<Entity, With<ServerList>>,
    children: Query<&Children>,
    cards: Query<&ServerCard>,
    mut errors: ErrorLines,
    (resolver, account, explicit): (
        Res<AddressResolver>,
        Option<Res<Account>>,
        Option<Res<ExplicitPlayerName>>,
    ),
    focus: Res<InputFocus>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let (Ok(action), Ok(card)) = (actions.get(activate.entity), selected_cards.single()) else {
        return;
    };
    match action {
        ServerAction::Join => {
            if let Ok((root, board)) = roots.single() {
                let status = board.status(&card.0.ip);
                start_join(
                    &mut commands,
                    root,
                    &card.0,
                    &status,
                    (*resolver, (account.as_deref(), explicit.is_some())),
                    &mut errors,
                );
            }
        }
        // disabled for the official server, which stays as it is
        ServerAction::Edit | ServerAction::Remove if card.0.is_official() => {}
        ServerAction::Edit => {
            let others = cards
                .iter()
                .map(|other| other.0.clone())
                .filter(|other| other.name != card.0.name)
                .collect();
            open_edit_server_dialog(&mut commands, &assets, &focus, &card.0, others);
        }
        ServerAction::Remove => {
            let next = neighbour(&card_names(&lists, &children, &cards), &card.0.name);
            open_remove_server_dialog(&mut commands, &assets, &focus, &card.0, next);
        }
    }
}

/// Asks every listed server again, from the button of the title bar.
fn refresh(
    _: On<Activate>,
    mut boards: Query<&mut StatusBoard>,
    cards: Query<&ServerCard>,
    probe: Res<StatusProbe>,
) {
    if let Ok(mut board) = boards.single_mut() {
        ping_every_server(&mut board, &cards, *probe);
    }
}

/// Opens the Add server dialog from the button of the title bar, with the listed servers.
fn open_add_server(
    _: On<Activate>,
    cards: Query<&ServerCard>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    let others = cards.iter().map(|card| card.0.clone()).collect();
    open_add_server_dialog(&mut commands, &assets, &focus, others);
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::network::status::InFlight;

    /// A bare app with the states and the target server, without a screen.
    fn bare_app() -> App {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_state::<GameState>()
            .init_state::<MenuState>()
            .insert_resource(TargetServer {
                address: None,
                username: None,
                session_token: None,
                state: TargetServerState::Initial,
                connect_token: None,
            });
        app
    }

    /// A join of `10.0.0.1:8000` whose address is resolved.
    fn resolved_join() -> PendingJoin {
        PendingJoin {
            server: ServerItem {
                name: "Friends".to_string(),
                ip: "10.0.0.1:8000".to_string(),
            },
            host: "10.0.0.1".to_string(),
            address: InFlight::ready(Ok("10.0.0.1:8000".parse().unwrap())),
        }
    }

    #[test]
    fn a_join_resolved_after_the_screen_closed_hands_nothing_over() {
        let mut app = bare_app();
        app.add_systems(Update, finish_join);
        let address: SocketAddr = "10.0.0.1:8000".parse().unwrap();
        let pending = resolved_join;
        let root = app.world_mut().spawn(pending()).id();
        app.world_mut().despawn(root);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<TargetServer>().address, None);
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Menu
        );

        // still on the screen, the same join is handed over
        app.world_mut().spawn(pending());
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<TargetServer>().address,
            Some(address)
        );
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::PreGameLoading
        );
    }

    #[test]
    fn a_join_resolved_in_the_frame_escape_leaves_hands_nothing_over() {
        let mut app = bare_app();
        app.add_systems(
            Update,
            (
                |mut menu: ResMut<NextState<MenuState>>| menu.set(MenuState::Main),
                finish_join,
            )
                .chain(),
        );
        app.world_mut().spawn(resolved_join());
        app.update();
        assert_eq!(app.world().resource::<TargetServer>().address, None);
        assert!(matches!(
            app.world().resource::<NextState<GameState>>(),
            NextState::Unchanged
        ));
        let mut joins = app.world_mut().query::<&PendingJoin>();
        assert_eq!(joins.iter(app.world()).count(), 0);
    }
}
