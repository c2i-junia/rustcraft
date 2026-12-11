//! The thread of Claude (`/claude`, `shared::claude`). While Claude works for the player of a solo
//! world, a badge at the top right says so, with the time it has taken and what it does; a click
//! on it, or `/claude` alone, opens the thread, which shows the work as Claude Code's transcript
//! does: the messages of the player, Claude's text, each tool called with its answer, the end of
//! each answer. The thread fills as the server tells it, and its Stop stops Claude.

use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use bevy_renet::RenetClient;
use shared::claude::{ClaudeNews, ClaudeOrder, ThreadLine, CLAUDE_FEATURE};
use shared::features::FeatureCodec;
use shared::messages::ClientToServerMessage;
use web_time::{Duration, Instant};

use super::chat::font_for;
use super::corner::TopRightColumn;
use crate::i18n::{tr, tr_lang, trf};
use crate::network::{IncomingFeatureMessage, SendGameMessageExtension};
use crate::state::GameState;
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::UiDialog;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::dialog::{set_dialog_width, spawn_dialog, Dialog, DialogPanel};
use crate::ui::widgets::list::{spawn_scroll_list, WheelStep};

/// The most lines the thread keeps; the oldest go first.
pub const MAX_LINES: usize = 400;
/// How long the badge stays once Claude ended.
const LINGER: Duration = Duration::from_secs(4);
/// The width of the thread.
const THREAD_WIDTH: f32 = 680.0;
/// The height of the list of the thread, in % of the window's.
const THREAD_HEIGHT_VH: f32 = 55.0;
/// The width of the badge.
const BADGE_WIDTH: f32 = 260.0;
/// The most characters of what the badge says Claude does.
const BADGE_CHARS: usize = 34;
/// How far an answer stands in from its call.
const ANSWER_INDENT: f32 = 18.0;

/// The thread of Claude in this game, as the server told it.
#[derive(Resource, Default)]
pub struct ClaudeThread {
    lines: Vec<ThreadLine>,
    /// The lines dropped from the front, past `MAX_LINES`: the number of the first kept.
    dropped: usize,
    /// Since when Claude works, while it does.
    working: Option<Instant>,
    /// When Claude last ended, and whether it was stopped.
    ended: Option<(Instant, bool)>,
    /// Whether the run under way was told stopped.
    stopped: bool,
    /// Whether the thread is asked to open.
    show: bool,
}

impl ClaudeThread {
    /// Takes the news of the server, at `now`.
    pub fn receive(&mut self, news: ClaudeNews, now: Instant) {
        match news {
            ClaudeNews::Working(true) => {
                self.working = Some(now);
                self.ended = None;
                self.stopped = false;
            }
            ClaudeNews::Working(false) => {
                if self.working.take().is_some() {
                    self.ended = Some((now, std::mem::take(&mut self.stopped)));
                }
            }
            ClaudeNews::Line(line) => {
                self.stopped |= line == ThreadLine::Stopped;
                self.lines.push(line);
                let over = self.lines.len().saturating_sub(MAX_LINES);
                self.lines.drain(..over);
                self.dropped += over;
            }
            ClaudeNews::Show => self.show = true,
        }
    }

    /// The lines kept, the oldest first.
    #[cfg(test)]
    pub fn lines(&self) -> &[ThreadLine] {
        &self.lines
    }

    /// Whether Claude works.
    pub fn is_working(&self) -> bool {
        self.working.is_some()
    }

    /// Asks the thread to open.
    pub fn open(&mut self) {
        self.show = true;
    }

    /// What Claude does now, for the badge: the tool it called and is waiting for, else the
    /// text it wrote last, else that it thinks.
    pub fn doing(&self) -> String {
        let doing = match self.lines.last() {
            Some(ThreadLine::Called { tool, detail }) => format!("{tool} {detail}"),
            Some(ThreadLine::Said(text)) => text.clone(),
            _ => tr("claude.badge.thinking").to_string(),
        };
        short(doing.trim(), BADGE_CHARS)
    }
}

/// `text` cut at `chars` characters.
fn short(text: &str, chars: usize) -> String {
    match text.char_indices().nth(chars) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_string(),
    }
}

/// The badge at the top right while Claude works.
#[derive(Component)]
pub struct ClaudeBadge;

/// The texts of the badge: its title, what Claude does.
#[derive(Component)]
struct BadgeTitle;
#[derive(Component)]
struct BadgeDoing;
/// The light of the badge, which beats while Claude works.
#[derive(Component)]
struct BadgeLight;

/// The thread, open: the lines it shows, by their number from the first ever.
#[derive(Component)]
pub struct ClaudeThreadView {
    shown: usize,
}

/// The list of the lines of the thread.
#[derive(Component)]
pub struct ThreadList;
/// The line of the thread that says whether Claude works.
#[derive(Component)]
struct ThreadStatus;
/// The button of the thread that stops Claude.
#[derive(Component)]
pub struct StopClaude;

pub fn claude_thread_plugin(app: &mut App) {
    app.init_resource::<ClaudeThread>()
        .add_systems(OnExit(GameState::Game), |mut commands: Commands| {
            commands.insert_resource(ClaudeThread::default());
        })
        .add_systems(
            Update,
            (
                receive_news,
                (show_badge, open_thread, fill_thread)
                    .chain()
                    .run_if(in_state(GameState::Game)),
            )
                .chain(),
        );
}

/// Takes what the server tells of Claude.
fn receive_news(
    mut incoming: MessageReader<IncomingFeatureMessage>,
    mut thread: ResMut<ClaudeThread>,
) {
    for IncomingFeatureMessage(msg) in incoming.read() {
        if msg.feature != CLAUDE_FEATURE {
            continue;
        }
        match ClaudeNews::decode(msg) {
            Ok(news) => thread.receive(news, Instant::now()),
            Err(err) => debug!("{err}"),
        }
    }
}

fn text(
    content: impl Into<String>,
    font: Handle<Font>,
    size: f32,
    color: Color,
) -> (Text, TextFont, TextColor) {
    (
        Text::new(content),
        TextFont {
            font: font.into(),
            font_size: px(size).into(),
            ..default()
        },
        TextColor(color),
    )
}

/// Shows the badge while Claude works and a little after, beating, with the time Claude took and
/// what it does; takes it away after.
#[allow(clippy::too_many_arguments)]
fn show_badge(
    thread: Res<ClaudeThread>,
    badges: Query<Entity, With<ClaudeBadge>>,
    mut titles: Query<&mut Text, (With<BadgeTitle>, Without<BadgeDoing>)>,
    mut doings: Query<&mut Text, (With<BadgeDoing>, Without<BadgeTitle>)>,
    mut lights: Query<&mut BackgroundColor, With<BadgeLight>>,
    column: Option<Single<Entity, With<TopRightColumn>>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let now = Instant::now();
    let lingering = thread
        .ended
        .filter(|(at, _)| now.saturating_duration_since(*at) < LINGER);
    let shown = thread.working.is_some() || lingering.is_some();
    if !shown {
        for badge in &badges {
            commands.entity(badge).despawn();
        }
        return;
    }
    let (title, doing) = match (thread.working, lingering) {
        (Some(since), _) => (
            trf(
                "claude.badge.working",
                &[("seconds", &now.saturating_duration_since(since).as_secs())],
            ),
            thread.doing(),
        ),
        (None, Some((_, true))) => (tr("claude.badge.stopped").to_string(), String::new()),
        _ => (tr("claude.badge.done").to_string(), String::new()),
    };
    if badges.is_empty() {
        let Some(column) = column else {
            return;
        };
        spawn_badge(&mut commands, *column, &assets);
        return;
    }
    for mut text in &mut titles {
        if text.0 != title {
            text.0 = title.clone();
        }
    }
    let doing = if doing.is_empty() {
        tr("claude.badge.open").to_string()
    } else {
        doing
    };
    for mut text in &mut doings {
        if text.0 != doing {
            text.0 = doing.clone();
        }
    }
    let beat = match thread.working {
        Some(since) => {
            0.55 + 0.45 * (now.saturating_duration_since(since).as_secs_f32() * 5.0).sin()
        }
        None => 1.0,
    };
    for mut light in &mut lights {
        light.0 = theme::accent().with_alpha(beat);
    }
}

fn spawn_badge(commands: &mut Commands, column: Entity, assets: &AssetServer) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let mono: Handle<Font> = assets.load(MONO_FONT_PATH);
    let badge = commands
        .spawn((
            ClaudeBadge,
            Name::new("Claude"),
            ChildOf(column),
            Node {
                width: px(BADGE_WIDTH),
                padding: UiRect::all(px(theme::space_s())),
                column_gap: px(theme::space_s()),
                align_items: AlignItems::Center,
                border: UiRect::left(px(3.0)),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.85)),
            BorderColor::all(theme::accent()),
        ))
        .observe(|_: On<Pointer<Click>>, mut thread: ResMut<ClaudeThread>| thread.open())
        .observe(
            |over: On<Pointer<Over>>, mut colours: Query<&mut BackgroundColor>| {
                if let Ok(mut colour) = colours.get_mut(over.entity) {
                    colour.0 = theme::raise_hover().with_alpha(0.95);
                }
            },
        )
        .observe(
            |out: On<Pointer<Out>>, mut colours: Query<&mut BackgroundColor>| {
                if let Ok(mut colour) = colours.get_mut(out.entity) {
                    colour.0 = theme::panel().with_alpha(0.85);
                }
            },
        )
        .id();
    commands.spawn((
        BadgeLight,
        Pickable::IGNORE,
        Node {
            width: px(10.0),
            height: px(10.0),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(theme::accent()),
        ChildOf(badge),
    ));
    let column = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                min_width: px(0.0),
                ..default()
            },
            ChildOf(badge),
        ))
        .id();
    commands.spawn((
        BadgeTitle,
        Pickable::IGNORE,
        text("Claude", font, theme::font_s(), theme::text()),
        ChildOf(column),
    ));
    commands.spawn((
        BadgeDoing,
        Pickable::IGNORE,
        text("", mono, theme::font_s() * 0.8, theme::muted()),
        ChildOf(column),
    ));
}

/// Opens the thread asked for, unless it is open.
fn open_thread(
    mut thread: ResMut<ClaudeThread>,
    open: Query<(), With<ClaudeThreadView>>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut commands: Commands,
) {
    if !std::mem::take(&mut thread.show) || !open.is_empty() {
        return;
    }
    let font: Handle<Font> = assets.load(FONT_PATH);
    let close = tr("claude.thread.close");
    let dialog = Dialog {
        title: tr("claude.thread.title"),
        body: "",
        actions: &[(close, ButtonVariant::Default)],
        focused: 0,
    };
    let root = spawn_dialog(&mut commands, &dialog, font.clone(), &focus);
    set_dialog_width(&mut commands, root, THREAD_WIDTH);
    commands.entity(root).insert((
        ClaudeThreadView {
            shown: thread.dropped,
        },
        Name::new(tr("claude.thread.title")),
        UiDialog,
        Visibility::Visible,
        DespawnOnExit(GameState::Game),
    ));

    let content = commands
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_s()),
            ..default()
        })
        .id();
    let status = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    commands.spawn((
        ThreadStatus,
        text("", font.clone(), theme::font_m(), theme::muted()),
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(status),
    ));
    commands
        .spawn((
            StopClaude,
            button(tr("claude.thread.stop"), ButtonVariant::Danger, font),
            ChildOf(status),
        ))
        .observe(|_: On<Activate>, client: Option<ResMut<RenetClient>>| {
            let Some(mut client) = client else {
                return;
            };
            match ClaudeOrder::Stop.encode() {
                Ok(msg) => client.send_game_message(ClientToServerMessage::Feature(msg)),
                Err(err) => error!("{err}"),
            }
        });
    let holder = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                height: Val::Vh(THREAD_HEIGHT_VH),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let scroll = spawn_scroll_list(&mut commands, WheelStep::Px(3.0 * theme::font_m()));
    commands.entity(scroll.frame).insert(ChildOf(holder));
    commands.entity(scroll.list).insert(ThreadList);
    // between the title and the actions of the dialog
    commands.queue(move |world: &mut World| {
        let panel = world.get::<Children>(root).and_then(|children| {
            children
                .iter()
                .find(|&child| world.get::<DialogPanel>(child).is_some())
        });
        if let Some(panel) = panel {
            world.entity_mut(panel).insert_children(1, &[content]);
        }
    });
}

/// Keeps the open thread up to date: whether Claude works, its Stop, and the lines that came,
/// the list then scrolled to its end.
#[allow(clippy::type_complexity)]
fn fill_thread(
    thread: Res<ClaudeThread>,
    mut views: Query<&mut ClaudeThreadView>,
    mut lists: Query<(Entity, &mut ScrollPosition), With<ThreadList>>,
    mut statuses: Query<&mut Text, With<ThreadStatus>>,
    mut stops: Query<&mut Node, With<StopClaude>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let Ok(mut view) = views.single_mut() else {
        return;
    };
    let now = Instant::now();
    let status = match thread.working {
        Some(since) => trf(
            "claude.thread.working",
            &[("seconds", &now.saturating_duration_since(since).as_secs())],
        ),
        None if thread.lines.is_empty() => tr("claude.thread.empty").to_string(),
        None => tr("claude.thread.idle").to_string(),
    };
    for mut text in &mut statuses {
        if text.0 != status {
            text.0 = status.clone();
        }
    }
    let display = if thread.is_working() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut stops {
        if node.display != display {
            node.display = display;
        }
    }
    let Ok((list, mut scroll)) = lists.single_mut() else {
        return;
    };
    let end = thread.dropped + thread.lines.len();
    if view.shown >= end {
        return;
    }
    let first = view.shown.max(thread.dropped) - thread.dropped;
    for line in &thread.lines[first..] {
        spawn_line(&mut commands, list, line, &assets);
    }
    view.shown = end;
    // the layout clamps a position past the end
    scroll.y = f32::MAX;
}

/// Spawns the row of `line` at the end of `list`.
fn spawn_line(commands: &mut Commands, list: Entity, line: &ThreadLine, assets: &AssetServer) {
    let mono: Handle<Font> = assets.load(MONO_FONT_PATH);
    let prose = |content: &str| -> Handle<Font> { assets.load(font_for(content)) };
    let size = theme::font_s();
    let row = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                padding: UiRect::axes(px(theme::space_xs()), px(3.0)),
                align_items: AlignItems::FlexStart,
                ..default()
            },
            ChildOf(list),
        ))
        .id();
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
                // the rest of the row, where the words wrap
                Node {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_width: px(0.0),
                    ..default()
                },
                ChildOf(row),
            ))
            .id()
    };
    match line {
        ThreadLine::Asked(message) => {
            commands.entity(row).insert(Node {
                margin: UiRect::top(px(theme::space_s())),
                padding: UiRect::axes(px(theme::space_xs()), px(3.0)),
                column_gap: px(theme::space_s()),
                ..default()
            });
            words(
                commands,
                text(
                    format!("> {message}"),
                    prose(message),
                    size,
                    theme::accent(),
                ),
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
            commands.entity(row).insert(Node {
                margin: UiRect::left(px(ANSWER_INDENT)),
                padding: UiRect::left(px(theme::space_s())),
                border: UiRect::left(px(2.0)),
                ..default()
            });
            commands
                .entity(row)
                .insert(BorderColor::all(theme::bevel_hi()));
            let detail = if detail.is_empty() {
                tr("claude.thread.ok").to_string()
            } else {
                detail.clone()
            };
            let colour = if *ok { theme::muted() } else { theme::danger() };
            words(commands, text(detail, mono, size * 0.9, colour));
        }
        ThreadLine::Ended { ms, turns } => {
            let seconds = format!("{:.1}", *ms as f32 / 1000.0);
            let ended = trf(
                "claude.thread.ended",
                &[("seconds", &seconds), ("turns", turns)],
            );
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
            let stopped = tr("claude.thread.stopped");
            words(
                commands,
                text(stopped, prose(stopped), size * 0.9, theme::danger()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use shared::messages::LangText;

    use super::*;

    fn said(text: &str) -> ClaudeNews {
        ClaudeNews::Line(ThreadLine::Said(text.into()))
    }

    #[test]
    fn the_thread_works_from_its_start_to_its_end_and_tells_a_stop() {
        let mut thread = ClaudeThread::default();
        let now = Instant::now();
        thread.receive(ClaudeNews::Working(true), now);
        assert!(thread.is_working());
        thread.receive(said("on it"), now);
        thread.receive(ClaudeNews::Line(ThreadLine::Stopped), now);
        thread.receive(ClaudeNews::Working(false), now);
        assert!(!thread.is_working());
        assert_eq!(thread.ended.map(|(_, stopped)| stopped), Some(true));

        thread.receive(ClaudeNews::Working(true), now);
        assert_eq!(thread.ended, None, "a new run is not ended");
        thread.receive(ClaudeNews::Working(false), now);
        assert_eq!(thread.ended.map(|(_, stopped)| stopped), Some(false));
    }

    #[test]
    fn the_badge_tells_the_tool_waited_for_else_the_last_words_else_thinking() {
        let mut thread = ClaudeThread::default();
        let now = Instant::now();
        thread.receive(ClaudeNews::Line(ThreadLine::Asked("a house".into())), now);
        assert_eq!(thread.doing(), tr("claude.badge.thinking"));
        thread.receive(
            ClaudeNews::Line(ThreadLine::Called {
                tool: "command".into(),
                detail: "/fill 0 0 0 1 1 1 stone".into(),
            }),
            now,
        );
        assert!(thread.doing().starts_with("command /fill"));
        thread.receive(
            ClaudeNews::Line(ThreadLine::Answered {
                ok: true,
                detail: String::new(),
            }),
            now,
        );
        assert_eq!(thread.doing(), tr("claude.badge.thinking"));
        let long = "word ".repeat(BADGE_CHARS);
        thread.receive(said(&long), now);
        assert!(thread.doing().chars().count() <= BADGE_CHARS + 1);
    }

    #[test]
    fn the_thread_keeps_its_last_lines_and_counts_those_dropped() {
        let mut thread = ClaudeThread::default();
        let now = Instant::now();
        for index in 0..MAX_LINES + 5 {
            thread.receive(said(&index.to_string()), now);
        }
        assert_eq!(thread.lines().len(), MAX_LINES);
        assert_eq!(thread.dropped, 5);
        assert_eq!(thread.lines()[0], ThreadLine::Said("5".into()));
        // a failure keeps its words to translate
        let failed = ThreadLine::Failed(LangText {
            key: "claude.failed".into(),
            args: vec!["why".into()],
        });
        thread.receive(ClaudeNews::Line(failed.clone()), now);
        assert_eq!(thread.lines().last(), Some(&failed));
    }

    #[test]
    fn show_asks_the_thread_to_open_once() {
        let mut thread = ClaudeThread::default();
        thread.receive(ClaudeNews::Show, Instant::now());
        assert!(std::mem::take(&mut thread.show));
        assert!(!thread.show);
    }
}
