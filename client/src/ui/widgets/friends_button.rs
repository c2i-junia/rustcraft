//! The Friends button: in the top-right corner of a screen, a dot, "Friends", how many friends
//! are online, and over its corner how many requests and invites wait. Activated, it asks for
//! the friends with `OpenFriends`, which `open_friends` carries out: the one place that says what
//! opening the friends shows.

use bevy::{
    prelude::*,
    ui_widgets::{observe, Activate},
};

use super::button::{button, ButtonVariant};
use crate::friends::Friends;
use crate::i18n::{tr, trf};
use crate::state::GameState;
use crate::ui::menus::friends::OpenFriendsPanel;
use crate::ui::menus::MenuState;
use crate::ui::theme;

/// The label of the button.
pub const FRIENDS_LABEL: &str = "home.friends";

/// A Friends button, with what it shows of the friends: how many are online, if the hub told,
/// and how many requests and invites wait.
#[derive(Component, Default)]
pub struct FriendsButton {
    shown: Option<(Option<usize>, usize)>,
}

/// The parts of a Friends button that follow the friends.
#[derive(Component)]
struct Parts {
    dot: Entity,
    online: Entity,
    waiting: Entity,
    waiting_text: Entity,
}

/// Asks to open the friends; `opener` gets the focus back once they close.
#[derive(Event)]
pub struct OpenFriends {
    pub opener: Option<Entity>,
}

/// The least width of the button, so that it does not move as the count changes.
const MIN_WIDTH: f32 = 200.0;
/// How far the button is from the corner: close enough to stay clear of the logo of the main
/// menu in the smallest window.
const CORNER: f32 = 8.0;
/// The side of the dot.
const DOT: f32 = 10.0;
/// How far the mark of what waits goes past the corner of the button.
const WAITING_OVERHANG: f32 = 10.0;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Friends>()
        .add_systems(Update, show_the_friends)
        .add_observer(open_friends);
}

/// Opens the friends: their screen from the menus, their panel over the game.
pub fn open_friends(
    open: On<OpenFriends>,
    game_state: Option<Res<State<GameState>>>,
    menu_state: Option<ResMut<NextState<MenuState>>>,
    mut commands: Commands,
) {
    if game_state.is_some_and(|state| *state.get() == GameState::Game) {
        commands.trigger(OpenFriendsPanel {
            opener: open.opener,
        });
    } else if let Some(mut menu_state) = menu_state {
        menu_state.set(MenuState::Friends);
    }
}

/// Spawns a Friends button in the top-right corner of `parent`, and returns it.
pub fn spawn_friends_button(commands: &mut Commands, parent: Entity, font: Handle<Font>) -> Entity {
    let small = TextFont {
        font: font.clone().into(),
        font_size: px(theme::font_s()).into(),
        ..default()
    };
    let button = commands
        .spawn((
            button(tr(FRIENDS_LABEL), ButtonVariant::Default, font),
            FriendsButton::default(),
            observe(|event: On<Activate>, mut commands: Commands| {
                commands.trigger(OpenFriends {
                    opener: Some(event.entity),
                });
            }),
            ChildOf(parent),
        ))
        .id();
    commands
        .entity(button)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.position_type = PositionType::Absolute;
            node.top = px(CORNER);
            node.right = px(CORNER);
            node.min_width = px(MIN_WIDTH);
            node.column_gap = px(theme::space_m());
        });
    let dot = commands
        .spawn((
            Node {
                width: px(DOT),
                height: px(DOT),
                ..default()
            },
            BackgroundColor(theme::muted()),
            Pickable::IGNORE,
        ))
        .id();
    // before the label
    commands.entity(button).insert_children(0, &[dot]);
    // in a node of its own: a button colours the texts that are its children
    let online = commands
        .spawn((
            Node {
                display: Display::None,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(button),
        ))
        .id();
    commands.spawn((
        Text::default(),
        small.clone(),
        TextColor(theme::muted()),
        Pickable::IGNORE,
        ChildOf(online),
    ));
    let waiting = commands
        .spawn((
            Name::new("Friends waiting"),
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                top: px(-WAITING_OVERHANG),
                right: px(-WAITING_OVERHANG),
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
            Pickable::IGNORE,
            ChildOf(button),
        ))
        .id();
    let waiting_text = commands
        .spawn((
            Text::default(),
            small,
            TextColor(theme::panel()),
            Pickable::IGNORE,
            ChildOf(waiting),
        ))
        .id();
    commands.entity(button).insert(Parts {
        dot,
        online,
        waiting,
        waiting_text,
    });
    button
}

/// Keeps the Friends buttons in step with the friends: the count of those online once the hub
/// told it, and the mark of what waits while something does.
fn show_the_friends(
    mut buttons: Query<(&mut FriendsButton, &Parts)>,
    friends: Res<Friends>,
    children: Query<&Children>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    mut colors: Query<&mut BackgroundColor>,
) {
    let online = friends.view().map(|_| friends.online());
    let wanted = (online, friends.waiting());
    for (mut button, parts) in &mut buttons {
        if button.shown == Some(wanted) {
            continue;
        }
        button.shown = Some(wanted);
        let (online, waiting) = wanted;
        if let Ok(mut color) = colors.get_mut(parts.dot) {
            color.0 = if online.is_some_and(|online| online > 0) {
                theme::ok()
            } else {
                theme::muted()
            };
        }
        if let Ok(mut node) = nodes.get_mut(parts.online) {
            node.display = if online.is_some() {
                Display::Flex
            } else {
                Display::None
            };
        }
        if let Some(online) = online {
            for child in children.iter_descendants(parts.online) {
                if let Ok(mut text) = texts.get_mut(child) {
                    text.0 = trf("friends.list.online", &[("count", &online)]);
                }
            }
        }
        if let Ok(mut node) = nodes.get_mut(parts.waiting) {
            node.display = if waiting > 0 {
                Display::Flex
            } else {
                Display::None
            };
        }
        if let Ok(mut text) = texts.get_mut(parts.waiting_text) {
            text.0 = if waiting > 0 {
                waiting.to_string()
            } else {
                String::new()
            };
        }
    }
}
