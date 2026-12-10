//! The About tab of the settings: the name of the game, its version and build as the main menu
//! says them, the notes of that version (`ThisRelease`, drawn as the texts of the Codex), and the
//! Credits button, which rolls the credits over the settings (`ui::credits`):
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
use crate::ui::hud::codex::text::{spawn_blocks, Look};
use crate::ui::hud::progress::PlayerProgress;
use crate::ui::menus::home::current_build_label;
use crate::ui::menus::home::version_label;
use crate::ui::menus::MenuState;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::hints::Hint;
use crate::ui::widgets::list::{spawn_scroll_list, WheelStep};
use codex::markup::{self, Block, Span};

/// The name of the game: its own, in every language.
const GAME_NAME: &str = "Rustcraft";
/// The button of the credits.
pub const CREDITS_LABEL: &str = "settings.about.credits";
/// The width of the buttons of the tab.
const BUTTON_WIDTH: f32 = 272.0;

/// The text of the About tab that says the version and the build.
#[derive(Component)]
pub struct AboutVersion;

/// The version this game names itself and its notes, which the About tab shows: what the game's
/// binary embeds (`crate::perf_report::info::set_release`), a resource so that a test can give
/// other notes.
#[derive(Resource, Clone, Debug)]
pub struct ThisRelease {
    /// In full: `0.26.0`, `0.27.0-nightly.20261210`.
    pub version: String,
    /// A nightly: its notes are the changes since the last release, not a release's page.
    pub nightly: bool,
    /// The notes in Markdown (a page of `docs/releases/`, or the list of the fragments of a
    /// nightly); none for a build of the sources.
    pub notes: Option<String>,
}

impl Default for ThisRelease {
    fn default() -> Self {
        use crate::perf_report::info;
        Self {
            version: info::version().to_string(),
            nightly: info::channel() == "nightly",
            notes: info::release_notes().map(str::to_string),
        }
    }
}

/// Where the About tab shows the notes of the version, which `fill_release_notes` fills.
#[derive(Component)]
pub struct ReleaseNotesHost(Handle<Font>);

/// The scrolling list of the notes of the version.
#[derive(Component)]
pub struct ReleaseNotes;

/// How far a notch of the wheel scrolls the notes.
const NOTES_WHEEL_STEP: f32 = 60.0;

/// The notes of a version as blocks of the Codex's markup: without the title of the page (the tab
/// has its own) nor the code marks, which the markup does not draw. A page the markup cannot read
/// is shown as plain paragraphs.
pub fn release_note_blocks(notes: &str) -> Vec<Block> {
    let text: String = notes
        .lines()
        .filter(|line| !line.starts_with("# "))
        .map(|line| line.replace('`', ""))
        .collect::<Vec<_>>()
        .join("\n");
    match markup::parse(&text) {
        Ok(blocks) => blocks,
        Err(_) => text
            .split("\n\n")
            .map(str::trim)
            .filter(|paragraph| !paragraph.is_empty())
            .map(|paragraph| Block::Paragraph {
                text: vec![Span::text(paragraph.replace('\n', " "))],
            })
            .collect(),
    }
}

/// Fills the place of the notes of an About tab just spawned: a heading that says the version,
/// then the notes in a list that scrolls, or a line that says the build has none.
pub fn fill_release_notes(
    hosts: Query<(Entity, &ReleaseNotesHost), Added<ReleaseNotesHost>>,
    release: Res<ThisRelease>,
    mut commands: Commands,
) {
    for (host, ReleaseNotesHost(font)) in &hosts {
        let text_font = |size: f32| TextFont {
            font: font.clone().into(),
            font_size: px(size).into(),
            ..default()
        };
        let Some(notes) = release.notes.as_deref() else {
            commands.spawn((
                Text::new(tr("settings.about.no_notes")),
                text_font(theme::font_s()),
                TextColor(theme::muted()),
                ChildOf(host),
            ));
            continue;
        };
        let key = if release.nightly {
            "settings.about.notes_nightly"
        } else {
            "settings.about.notes"
        };
        commands.spawn((
            Text::new(trf(key, &[("version", &version_label(&release.version))])),
            text_font(theme::font_m()),
            TextColor(theme::text()),
            ChildOf(host),
        ));
        let parts = spawn_scroll_list(&mut commands, WheelStep::Px(NOTES_WHEEL_STEP));
        commands.entity(parts.frame).insert(ChildOf(host));
        commands
            .entity(parts.list)
            .insert(ReleaseNotes)
            .insert(Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::all(px(theme::space_s())),
                row_gap: px(theme::space_s()),
                ..default()
            });
        let look = Look::new(font, theme::font_s(), theme::text());
        spawn_blocks(
            &mut commands,
            parts.list,
            &release_note_blocks(notes),
            &look,
            &mut |_, _, _| {},
        );
    }
}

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
    commands.spawn((
        ReleaseNotesHost(font.clone()),
        Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.0,
            min_height: px(0),
            row_gap: px(theme::space_s()),
            ..default()
        },
        ChildOf(panel),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_of_a_page_lose_its_title_and_keep_its_sections_and_items() {
        let blocks = release_note_blocks(
            "# Rustcraft 0.26\n\nReleased on 2026-12-03.\n\n## Changes\n\n- One `cmd`.\n- Two.\n",
        );
        assert!(!blocks
            .iter()
            .any(|block| matches!(block, Block::Heading { level: 1, .. })));
        assert!(blocks
            .iter()
            .any(|block| matches!(block, Block::Heading { level: 2, .. })));
        let items = blocks.iter().find_map(|block| match block {
            Block::List { items, .. } => Some(items),
            _ => None,
        });
        assert_eq!(items.map(Vec::len), Some(2));
        let shown: String = items.unwrap()[0]
            .iter()
            .filter_map(|span| span.text.clone())
            .collect();
        assert!(!shown.contains('`'), "{shown}");
    }

    #[test]
    fn notes_the_markup_refuses_are_still_shown_as_paragraphs() {
        // an unknown link of the Codex's markup, which a page may hold by mistake
        let blocks = release_note_blocks("First [[nothing:at all]].\n\nSecond.\n");
        assert!(!blocks.is_empty());
        assert!(blocks
            .iter()
            .all(|block| matches!(block, Block::Paragraph { .. })));
    }
}
