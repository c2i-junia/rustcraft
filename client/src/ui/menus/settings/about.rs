//! The About tab of the settings: the name of the game, its version and build as the main menu
//! says them, and the Credits button, which rolls the credits over the settings (`ui::credits`):
//! over the menus without the statistics of a game, in a world with those of the player.

use bevy::{
    input_focus::InputFocus,
    prelude::*,
    ui_widgets::{observe, Activate},
};

use super::{SettingsContext, SettingsRoot};
use crate::i18n::{tr, trf};
use crate::state::GameState;
use crate::ui::credits::{open_credits, Credits};
use crate::ui::hud::progress::PlayerProgress;
use crate::ui::menus::home::current_build_label;
use crate::ui::menus::MenuState;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::hints::Hint;

/// The name of the game: its own, in every language.
const GAME_NAME: &str = "Rustcraft";
/// The button of the credits.
pub const CREDITS_LABEL: &str = "settings.about.credits";
/// The width of the buttons of the tab.
const BUTTON_WIDTH: f32 = 272.0;

/// The text of the About tab that says the version and the build.
#[derive(Component)]
pub struct AboutVersion;

/// The key hints of the About tab: its button answers Enter.
pub const ABOUT_HINTS: [Hint; 3] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    Hint {
        keys: "Esc",
        action: "Back",
    },
];

/// Spawns the name of the game, its version and the Credits button under `panel`, for the
/// settings open in `context`.
pub fn spawn_about_tab(
    commands: &mut Commands,
    panel: Entity,
    context: SettingsContext,
    font: Handle<Font>,
) {
    let text_font = |size: f32| TextFont {
        font: font.clone().into(),
        font_size: px(size).into(),
        ..default()
    };
    commands.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_s()),
            ..default()
        },
        ChildOf(panel),
        children![
            (
                Text::new(GAME_NAME),
                text_font(theme::font_l()),
                TextColor(theme::text()),
            ),
            (
                AboutVersion,
                Text::new(trf(
                    "settings.about.version",
                    &[("version", &current_build_label())],
                )),
                text_font(theme::font_m()),
                TextColor(theme::muted()),
            ),
        ],
    ));
    commands
        .spawn((
            button(tr(CREDITS_LABEL), ButtonVariant::Default, font.clone()),
            observe(
                move |event: On<Activate>,
                      roots: Query<(), With<SettingsRoot>>,
                      showing: Query<(), With<Credits>>,
                      progress: Option<Res<PlayerProgress>>,
                      assets: Res<AssetServer>,
                      mut focus: ResMut<InputFocus>,
                      mut commands: Commands| {
                    if roots.is_empty() || !showing.is_empty() {
                        return;
                    }
                    // no game, no statistics
                    let none = PlayerProgress::default();
                    let progress = match context {
                        SettingsContext::Menu => &none,
                        SettingsContext::Game => progress.as_deref().unwrap_or(&none),
                    };
                    let credits =
                        open_credits(&mut commands, &assets, &mut focus, progress, event.entity);
                    match context {
                        SettingsContext::Menu => commands
                            .entity(credits)
                            .insert(DespawnOnExit(MenuState::Settings)),
                        SettingsContext::Game => commands
                            .entity(credits)
                            .insert(DespawnOnExit(GameState::Game)),
                    };
                },
            ),
            ChildOf(panel),
        ))
        .entry::<Node>()
        .and_modify(|mut node| {
            node.width = px(BUTTON_WIDTH);
            node.align_self = AlignSelf::FlexStart;
        });
}
