//! The Friends button: in the top-right corner of a screen, a dot, "Friends", how many friends
//! are online, and over its corner how many requests and invites wait. Activated, it asks for
//! the friends with `OpenFriends`, which `open_friends` carries out: the one place that says what
//! opening the friends shows.

use bevy::{
    prelude::*,
    ui_widgets::{observe, Activate},
};

use super::corner_button::{spawn_corner_button, CornerButton};
use crate::friends::Friends;
use crate::i18n::{tr, trf};
use crate::ui::menus::friends::OpenFriendsPanel;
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

/// How far the mark of what waits goes past the corner of the button.
const WAITING_OVERHANG: f32 = 10.0;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Friends>()
        .add_systems(Update, show_the_friends)
        .add_observer(open_friends);
}

/// Opens the friends: their drawer, over the menus as over the game.
pub fn open_friends(open: On<OpenFriends>, mut commands: Commands) {
    commands.trigger(OpenFriendsPanel {
        opener: open.opener,
    });
}

/// Spawns a Friends button in `parent`, a corner of a screen (`corner_button::spawn_corner`), and
/// returns it.
pub fn spawn_friends_button(commands: &mut Commands, parent: Entity, font: Handle<Font>) -> Entity {
    let small = TextFont {
        font: font.clone().into(),
        font_size: px(theme::font_s()).into(),
        ..default()
    };
    let CornerButton {
        button,
        dot,
        aside: online,
    } = spawn_corner_button(commands, parent, tr(FRIENDS_LABEL), font);
    commands.entity(button).insert((
        FriendsButton::default(),
        observe(|event: On<Activate>, mut commands: Commands| {
            commands.trigger(OpenFriends {
                opener: Some(event.entity),
            });
        }),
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
