//! A thread as Claude Code's transcript shows it: what it was asked, the text it wrote, each tool
//! it called with its answer, the agents that ended, the end of each answer. It fills as the
//! server tells it, and stays at its end unless the player scrolled up.

use bevy::prelude::*;
use bevy::ui::UiSystems;
use shared::claude::{ThreadId, ThreadLine, ThreadState};

use super::panel::show_panel;
use super::text;
use super::threads::{colour_of, time_text, ClaudeThreads};
use crate::i18n::{tr, tr_lang, trf};
use crate::ui::assets::MONO_FONT_PATH;
use crate::ui::hud::chat::font_for;
use crate::ui::theme;
use web_time::Duration;

/// How far an answer stands in from its call.
const ANSWER_INDENT: f32 = 18.0;

/// The list of the lines of a thread.
#[derive(Component)]
pub struct Transcript {
    thread: ThreadId,
    /// How many of the lines ever told it shows.
    shown: usize,
    /// Whether it is scrolled to its end, where it stays as lines come.
    at_end: bool,
    /// Where `settle` left it scrolled.
    settled: f32,
}

impl Transcript {
    pub(super) fn new(thread: ThreadId) -> Self {
        Self {
            thread,
            shown: 0,
            at_end: true,
            settled: 0.0,
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, fill_transcripts.after(show_panel))
        .add_systems(PostUpdate, settle.after(UiSystems::Layout));
}

/// Adds the lines told since to the transcript shown.
fn fill_transcripts(
    threads: Res<ClaudeThreads>,
    mut lists: Query<(Entity, &mut Transcript, &mut ScrollPosition)>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    for (list, mut transcript, mut scroll) in &mut lists {
        let Some(thread) = threads.get(transcript.thread) else {
            continue;
        };
        let (lines, end) = thread.lines_from(transcript.shown);
        if lines.is_empty() {
            continue;
        }
        for line in lines {
            spawn_line(&mut commands, list, line, &assets);
        }
        transcript.shown = end;
        if transcript.at_end {
            // the layout clamps a position past the end
            scroll.y = f32::MAX;
        }
    }
}

/// Writes back where the layout left each transcript scrolled, which the wheel and the scrollbar
/// start from. One that nobody moved from its end goes with it as it moves away: the scrollbar
/// that comes with the first lines past the window leaves them less width.
fn settle(mut lists: Query<(&mut Transcript, &mut ScrollPosition, &ComputedNode)>) {
    for (mut transcript, mut scroll, node) in &mut lists {
        let end = (node.content_size().y - node.size().y + node.scrollbar_size.y).max(0.0);
        let followed = transcript.at_end && scroll.y == transcript.settled;
        let shown = if followed {
            end
        } else {
            node.scroll_position.y
        };
        transcript.at_end = shown >= end - 1.0;
        transcript.settled = shown * node.inverse_scale_factor;
        if scroll.y != transcript.settled {
            scroll.y = transcript.settled;
        }
    }
}

/// Spawns the row of `line` at the end of `list`.
fn spawn_line(commands: &mut Commands, list: Entity, line: &ThreadLine, assets: &AssetServer) {
    let mono: Handle<Font> = assets.load(MONO_FONT_PATH);
    let prose = |content: &str| -> Handle<Font> { assets.load(font_for(content)) };
    let size = theme::font_s();
    let place = Node {
        column_gap: px(theme::space_s()),
        padding: UiRect::axes(px(theme::space_xs()), px(3.0)),
        align_items: AlignItems::FlexStart,
        flex_shrink: 0.0,
        // the layout also measures the words one letter a line, and the list would scroll as far
        // as that height if the row let it out
        overflow: Overflow::clip(),
        ..default()
    };
    let row = commands.spawn((place.clone(), ChildOf(list))).id();
    let bullet = |commands: &mut Commands, colour: Color| {
        commands.spawn((
            Node {
                width: px(7.0),
                height: px(7.0),
                margin: UiRect::top(px(size * 0.4)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(colour),
            ChildOf(row),
        ));
    };
    let words = |commands: &mut Commands, bundle: (Text, TextFont, TextColor)| -> Entity {
        commands
            .spawn((
                bundle,
                // the coordinates of a build are one long word
                TextLayout::linebreak(LineBreak::WordOrCharacter),
                // the rest of the row, where the words wrap
                Node {
                    flex_grow: 1.0,
                    min_width: px(0.0),
                    ..default()
                },
                ChildOf(row),
            ))
            .id()
    };
    match line {
        ThreadLine::Asked(message) => {
            commands.entity(row).insert((
                Node {
                    margin: UiRect::vertical(px(theme::space_xs())),
                    padding: UiRect::axes(px(theme::space_s()), px(theme::space_xs())),
                    border: UiRect::left(px(2.0)),
                    ..place
                },
                BackgroundColor(theme::panel()),
                BorderColor::all(theme::accent()),
            ));
            words(
                commands,
                text(message.clone(), prose(message), size, theme::accent()),
            );
        }
        ThreadLine::Said(said) => {
            bullet(commands, theme::text());
            words(
                commands,
                text(said.clone(), prose(said), size, theme::text()),
            );
        }
        ThreadLine::Called { tool, detail } => {
            bullet(commands, theme::ok());
            let called = words(
                commands,
                text(tool.clone(), mono.clone(), size, theme::text()),
            );
            commands.entity(called).with_child((
                TextSpan::new(format!(" {detail}")),
                TextFont {
                    font: mono.into(),
                    font_size: px(size).into(),
                    ..default()
                },
                TextColor(theme::muted()),
            ));
        }
        ThreadLine::Answered { ok, detail } => {
            commands.entity(row).insert((
                Node {
                    margin: UiRect::left(px(ANSWER_INDENT)),
                    padding: UiRect::left(px(theme::space_s())),
                    border: UiRect::left(px(2.0)),
                    ..place
                },
                BorderColor::all(theme::bevel_hi()),
            ));
            let detail = if detail.is_empty() {
                tr("claude.line.ok").to_string()
            } else {
                detail.clone()
            };
            let colour = if *ok { theme::muted() } else { theme::danger() };
            words(commands, text(detail, mono, size * 0.9, colour));
        }
        ThreadLine::Ended { ms, turns } => {
            let time = time_text(Duration::from_millis(*ms));
            let ended = trf("claude.line.ended", &[("time", &time), ("turns", turns)]);
            words(
                commands,
                text(ended.clone(), prose(&ended), size * 0.9, theme::muted()),
            );
        }
        ThreadLine::Failed(why) => {
            let why = tr_lang(why);
            bullet(commands, theme::danger());
            words(
                commands,
                text(why.clone(), prose(&why), size, theme::danger()),
            );
        }
        ThreadLine::Stopped => {
            let stopped = tr("claude.state.stopped");
            words(
                commands,
                text(stopped, prose(stopped), size * 0.9, theme::danger()),
            );
        }
        ThreadLine::AgentEnded { title, state } => {
            let key = match state {
                ThreadState::Failed => "claude.line.agent_failed",
                ThreadState::Stopped => "claude.line.agent_stopped",
                ThreadState::Done | ThreadState::Working => "claude.line.agent_done",
            };
            let ended = trf(key, &[("title", title)]);
            bullet(commands, colour_of(*state));
            words(
                commands,
                text(ended.clone(), prose(&ended), size, colour_of(*state)),
            );
        }
    }
}
