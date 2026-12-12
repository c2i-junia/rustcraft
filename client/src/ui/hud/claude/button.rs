//! The Claude button of the pause menu, under the Friends one, in a world of the player's own: a
//! dot lit while a thread works, "Claude", and how many agents are at work. It opens the drawer
//! of the threads, as `/claude` alone does, in place of the pause menu: the drawer stays over the
//! game once the menu has closed.

use bevy::{
    prelude::*,
    ui_widgets::{observe, Activate},
};

use super::threads::{ClaudeThreads, View};
use crate::i18n::{tr, trf};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::theme;
use crate::ui::widgets::corner_button::{spawn_corner_button, CornerButton};

/// A Claude button, with what it shows of the threads: whether one works, and how many agents do.
#[derive(Component, Default)]
pub struct ClaudeButton {
    shown: Option<(bool, usize)>,
}

/// The parts of a Claude button that follow the threads.
#[derive(Component)]
struct Parts {
    dot: Entity,
    at_work: Entity,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, show_the_threads.after(super::receive_news));
}

/// Spawns a Claude button in `corner` (`corner_button::spawn_corner`).
pub fn spawn_claude_button(commands: &mut Commands, corner: Entity, font: Handle<Font>) {
    let CornerButton {
        button,
        dot,
        aside: at_work,
    } = spawn_corner_button(commands, corner, tr("claude.name"), font);
    commands.entity(button).insert((
        ClaudeButton::default(),
        Parts { dot, at_work },
        observe(
            |_: On<Activate>,
             mut threads: ResMut<ClaudeThreads>,
             menus: Query<Entity, With<PauseMenu>>,
             mut commands: Commands| {
                threads.show = Some(View::List);
                threads.opener = None;
                for menu in &menus {
                    commands.entity(menu).despawn();
                }
            },
        ),
    ));
}

/// Keeps the Claude buttons in step with the threads.
fn show_the_threads(
    mut buttons: Query<(&mut ClaudeButton, &Parts)>,
    threads: Res<ClaudeThreads>,
    children: Query<&Children>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    mut colors: Query<&mut BackgroundColor>,
) {
    let agents = threads.agents_at_work();
    let wanted = (threads.iter().any(|thread| thread.is_working()), agents);
    for (mut button, parts) in &mut buttons {
        if button.shown == Some(wanted) {
            continue;
        }
        button.shown = Some(wanted);
        if let Ok(mut color) = colors.get_mut(parts.dot) {
            color.0 = if wanted.0 {
                theme::accent()
            } else {
                theme::muted()
            };
        }
        if let Ok(mut node) = nodes.get_mut(parts.at_work) {
            node.display = if agents > 0 {
                Display::Flex
            } else {
                Display::None
            };
        }
        for child in children.iter_descendants(parts.at_work) {
            if let Ok(mut text) = texts.get_mut(child) {
                text.0 = trf("claude.panel.at_work", &[("count", &agents)]);
            }
        }
    }
}
