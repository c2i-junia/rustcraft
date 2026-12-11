//! The buttons of the top-right corner of a screen, one under the other: each a dot, its label
//! and a muted text beside it. The friends (`friends_button`), and Claude in the pause menu of a
//! world of the player's own (`hud::claude::button`).

use bevy::prelude::*;

use super::button::{button, ButtonVariant};
use crate::ui::theme;

/// The least width of the buttons, so that they do not move as their texts change.
const MIN_WIDTH: f32 = 200.0;
/// How far the buttons are from the corner: close enough to stay clear of the logo of the main
/// menu in the smallest window.
const CORNER: f32 = 8.0;
/// The side of the dot.
const DOT: f32 = 10.0;

/// Spawns the top-right corner of `parent`, where the buttons stack, and returns it.
pub fn spawn_corner(commands: &mut Commands, parent: Entity) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(CORNER),
                right: px(CORNER),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(parent),
        ))
        .id()
}

/// A button of the corner, and the parts of it that follow what it stands for.
pub struct CornerButton {
    pub button: Entity,
    /// Its dot, muted.
    pub dot: Entity,
    /// What holds the muted text beside its label, not displayed yet.
    pub aside: Entity,
}

/// Spawns a button in `corner`, which does nothing yet.
pub fn spawn_corner_button(
    commands: &mut Commands,
    corner: Entity,
    label: &str,
    font: Handle<Font>,
) -> CornerButton {
    let small = TextFont {
        font: font.clone().into(),
        font_size: px(theme::font_s()).into(),
        ..default()
    };
    let button = commands
        .spawn((button(label, ButtonVariant::Default, font), ChildOf(corner)))
        .id();
    commands
        .entity(button)
        .entry::<Node>()
        .and_modify(|mut node| {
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
    let aside = commands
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
        small,
        TextColor(theme::muted()),
        Pickable::IGNORE,
        ChildOf(aside),
    ));
    CornerButton { button, dot, aside }
}
