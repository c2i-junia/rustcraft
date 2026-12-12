//! A thread as Claude Code's transcript shows it: what it was asked, the text it wrote, each tool
//! it called, the agents that ended, the end of each answer. It fills as the server tells it, and
//! stays at its end unless the player scrolled up.
//!
//! A call of a tool is one line: its dot (waiting, done, refused), its name and what it asked, in
//! words (`super::tools`), cut to the width. A click unfolds it: what it asked and what it was
//! answered, whole. A refusal shows under the line, folded or not.

use bevy::prelude::*;
use bevy::ui::UiSystems;
use shared::claude::{ThreadId, ThreadLine, ThreadState};

use super::panel::show_panel;
use super::threads::{colour_of, is_look, time_text, ClaudeThreads};
use super::{spawn_cut, text, tools};
use crate::i18n::{tr, tr_lang, trf};
use crate::ui::assets::MONO_FONT_PATH;
use crate::ui::hud::chat::font_for;
use crate::ui::theme;
use web_time::Duration;

/// The side of the dot of a line.
const DOT: f32 = 7.0;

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
    /// The call of a tool shown last, until its answer comes.
    open_call: Option<CallRow>,
}

impl Transcript {
    pub(super) fn new(thread: ThreadId) -> Self {
        Self {
            thread,
            shown: 0,
            at_end: true,
            settled: 0.0,
            open_call: None,
        }
    }
}

/// What tells the player that a thread has no line yet.
#[derive(Component)]
pub struct TranscriptEmpty(pub ThreadId);

/// The line of the call of a tool: what its answer changes, and what a click unfolds.
#[derive(Component, Clone, Copy)]
pub struct CallRow {
    dot: Entity,
    /// The line cut to the width.
    folded: Entity,
    /// The call and its answer, whole.
    pub unfolded: Entity,
    /// What holds both, where a refusal goes under them.
    column: Entity,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (fill_transcripts, show_empty).after(show_panel))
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
        let fonts = Fonts::load(&assets);
        let first = end - lines.len();
        for (index, line) in lines.iter().enumerate() {
            let open = transcript.open_call.take();
            // a picture is shown in place of the call that takes it
            let look = is_look(line).then(|| (thread.head.id, thread.look_number(first + index)));
            transcript.open_call = spawn_line(&mut commands, list, line, (open, look), &fonts);
        }
        transcript.shown = end;
        if transcript.at_end {
            // the layout clamps a position past the end
            scroll.y = f32::MAX;
        }
    }
}

/// Shows what an empty thread says until its first line.
fn show_empty(threads: Res<ClaudeThreads>, mut hints: Query<(&TranscriptEmpty, &mut Node)>) {
    for (empty, mut node) in &mut hints {
        let lines = threads
            .get(empty.0)
            .map_or(0, |thread| thread.lines_from(0).1);
        let display = if lines == 0 {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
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

/// The fonts of the lines.
struct Fonts<'a> {
    assets: &'a AssetServer,
    mono: Handle<Font>,
}

impl<'a> Fonts<'a> {
    fn load(assets: &'a AssetServer) -> Self {
        Self {
            assets,
            mono: assets.load(MONO_FONT_PATH),
        }
    }

    /// The font that draws `content`, whatever its script.
    fn prose(&self, content: &str) -> Handle<Font> {
        self.assets.load(font_for(content))
    }
}

/// The box of a line.
fn place() -> Node {
    Node {
        column_gap: px(theme::space_s()),
        padding: UiRect::axes(px(theme::space_xs()), px(3.0)),
        align_items: AlignItems::FlexStart,
        flex_shrink: 0.0,
        // the layout also measures the words one letter a line, and the list would scroll as far
        // as that height if the row let it out
        overflow: Overflow::clip(),
        ..default()
    }
}

/// A dot of `colour` in `row`, level with the first line of its text.
fn spawn_dot(commands: &mut Commands, row: Entity, colour: Color) -> Entity {
    commands
        .spawn((
            Pickable::IGNORE,
            Node {
                width: px(DOT),
                height: px(DOT),
                margin: UiRect::top(px(theme::font_s() * 0.4)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(colour),
            ChildOf(row),
        ))
        .id()
}

/// Words that wrap in what `parent` leaves them.
fn spawn_words(
    commands: &mut Commands,
    parent: Entity,
    bundle: (Text, TextFont, TextColor),
) -> Entity {
    commands
        .spawn((
            Pickable::IGNORE,
            bundle,
            // the coordinates of a build are one long word
            TextLayout::linebreak(LineBreak::WordOrCharacter),
            Node {
                flex_grow: 1.0,
                min_width: px(0.0),
                ..default()
            },
            ChildOf(parent),
        ))
        .id()
}

/// Spawns the row of `line` at the end of `list`; `open` is the call shown last that waits for
/// its answer, `look` the thread and the number of the picture a call of `look` takes. Returns
/// the call that waits now.
fn spawn_line(
    commands: &mut Commands,
    list: Entity,
    line: &ThreadLine,
    (open, look): (Option<CallRow>, Option<(ThreadId, usize)>),
    fonts: &Fonts,
) -> Option<CallRow> {
    let size = theme::font_s();
    if let ThreadLine::Answered { ok, detail } = line {
        match open {
            Some(call) => answer(commands, call, *ok, detail, fonts),
            // its call went with the oldest lines
            None => {
                let row = commands.spawn((place(), ChildOf(list))).id();
                let colour = if *ok { theme::muted() } else { theme::danger() };
                spawn_dot(commands, row, colour);
                let words = tools::readable(detail);
                spawn_words(commands, row, text(words, fonts.mono.clone(), size, colour));
            }
        }
        return None;
    }
    let row = commands.spawn((place(), ChildOf(list))).id();
    match line {
        ThreadLine::Asked(message) => {
            commands.entity(row).insert((
                Node {
                    margin: UiRect::vertical(px(theme::space_xs())),
                    padding: UiRect::axes(px(theme::space_s()), px(theme::space_xs())),
                    border: UiRect::left(px(2.0)),
                    ..place()
                },
                BackgroundColor(theme::raise()),
                BorderColor::all(theme::accent()),
            ));
            let words = text(message.clone(), fonts.prose(message), size, theme::text());
            spawn_words(commands, row, words);
        }
        ThreadLine::Said(said) => {
            spawn_dot(commands, row, theme::text());
            let words = text(said.clone(), fonts.prose(said), size, theme::text());
            spawn_words(commands, row, words);
        }
        ThreadLine::Called { tool, detail } => {
            let call = spawn_call(commands, row, tool, detail, fonts);
            if let Some((thread, number)) = look {
                // the picture rather than where it was taken from, which it shows
                commands.entity(call.folded).despawn_related::<Children>();
                commands.entity(call.folded).insert(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::space_xs()),
                    ..default()
                });
                let name = tools::label(tool);
                let font = fonts.prose(&name);
                commands.spawn((
                    Pickable::IGNORE,
                    text(name, font, size * 0.85, theme::muted()),
                    ChildOf(call.folded),
                ));
                super::gallery::spawn_thumb(commands, call.folded, thread, number);
            }
            return Some(call);
        }
        ThreadLine::Answered { .. } => unreachable!("answered above"),
        ThreadLine::Ended { ms, turns } => {
            // the end of an answer closes it, a rule over a muted line
            commands.entity(row).insert(Node {
                margin: UiRect::bottom(px(theme::space_s())),
                padding: UiRect::axes(px(theme::space_xs()), px(theme::space_xs())),
                border: UiRect::top(px(1.0)),
                ..place()
            });
            commands
                .entity(row)
                .insert(BorderColor::all(theme::bevel_hi()));
            let time = time_text(Duration::from_millis(*ms));
            let ended = trf("claude.line.ended", &[("time", &time), ("turns", turns)]);
            let font = fonts.prose(&ended);
            spawn_words(
                commands,
                row,
                text(ended, font, size * 0.85, theme::muted()),
            );
        }
        ThreadLine::Failed(why) => {
            let why = tr_lang(why);
            spawn_dot(commands, row, theme::danger());
            let font = fonts.prose(&why);
            spawn_words(commands, row, text(why, font, size, theme::danger()));
        }
        ThreadLine::Stopped => {
            spawn_dot(commands, row, theme::muted());
            let stopped = tr("claude.state.stopped");
            let font = fonts.prose(stopped);
            spawn_words(commands, row, text(stopped, font, size, theme::muted()));
        }
        ThreadLine::AgentEnded { title, state } => {
            let key = match state {
                ThreadState::Failed => "claude.line.agent_failed",
                ThreadState::Stopped => "claude.line.agent_stopped",
                ThreadState::Done | ThreadState::Working => "claude.line.agent_done",
            };
            let ended = trf(key, &[("title", title)]);
            spawn_dot(commands, row, colour_of(*state));
            let font = fonts.prose(&ended);
            spawn_words(commands, row, text(ended, font, size, colour_of(*state)));
        }
    }
    None
}

/// The call of `tool` in `row`: one line, which a click unfolds.
fn spawn_call(
    commands: &mut Commands,
    row: Entity,
    tool: &str,
    detail: &str,
    fonts: &Fonts,
) -> CallRow {
    let size = theme::font_s();
    let dot = spawn_dot(commands, row, theme::accent());
    let column = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                flex_grow: 1.0,
                flex_basis: px(0.0),
                min_width: px(0.0),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let folded = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                column_gap: px(theme::space_s()),
                min_width: px(0.0),
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    let name = tools::label(tool);
    commands.spawn((
        Pickable::IGNORE,
        text(name.clone(), fonts.prose(&name), size, theme::text()),
        TextLayout::linebreak(LineBreak::NoWrap),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        ChildOf(folded),
    ));
    let words = tools::readable(detail);
    spawn_cut(
        commands,
        folded,
        &words,
        (&fonts.mono, size * 0.9, theme::muted()),
    );
    let unfolded = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                min_width: px(0.0),
                ..default()
            },
            ChildOf(column),
        ))
        .id();
    let whole = format!("{name} {words}");
    spawn_words(
        commands,
        unfolded,
        text(whole, fonts.mono.clone(), size * 0.9, theme::muted()),
    );
    let call = CallRow {
        dot,
        folded,
        unfolded,
        column,
    };
    commands.entity(row).insert(call).observe(unfold);
    call
}

/// A click on the call of a tool folds or unfolds it.
fn unfold(click: On<Pointer<Click>>, calls: Query<&CallRow>, mut nodes: Query<&mut Node>) {
    let Ok(call) = calls.get(click.entity) else {
        return;
    };
    let unfolding = nodes
        .get(call.unfolded)
        .is_ok_and(|node| node.display == Display::None);
    for (entity, shown) in [(call.folded, !unfolding), (call.unfolded, unfolding)] {
        if let Ok(mut node) = nodes.get_mut(entity) {
            node.display = if shown { Display::Flex } else { Display::None };
        }
    }
}

/// The answer to `call`: its dot, and what the call unfolds; a refusal shows under the line,
/// folded or not.
fn answer(commands: &mut Commands, call: CallRow, ok: bool, detail: &str, fonts: &Fonts) {
    let colour = if ok { theme::ok() } else { theme::danger() };
    commands.entity(call.dot).insert(BackgroundColor(colour));
    let words = match tools::readable(detail) {
        words if words.is_empty() => tr("claude.line.ok").to_string(),
        words => words,
    };
    let (parent, shade, edge) = match ok {
        true => (call.unfolded, theme::muted(), theme::bevel_hi()),
        false => (call.column, theme::danger(), theme::danger()),
    };
    let answered = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                padding: UiRect::left(px(theme::space_s())),
                border: UiRect::left(px(2.0)),
                min_width: px(0.0),
                ..default()
            },
            BorderColor::all(edge),
            ChildOf(parent),
        ))
        .id();
    let font = fonts.mono.clone();
    spawn_words(
        commands,
        answered,
        text(words, font, theme::font_s() * 0.85, shade),
    );
}
