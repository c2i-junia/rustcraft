//! The drawer of the threads, in the same drawer as the friends (`widgets::drawer`): the threads
//! as cards, Claude first, each with its dot, what it does and its Stop; then the one chosen,
//! with its transcript. Its foot holds a field that writes to the thread shown, and to Claude
//! from the list.
//!
//! `ClaudeThreads::show` opens it or changes what it shows, as its key does. Escape goes from a
//! thread back to the list it was chosen in, and else closes the drawer.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    ecs::system::SystemParam,
    input::{keyboard::KeyboardInput, ButtonState},
    input_focus::{tab_navigation::TabIndex, FocusCause, FocusedInput, InputFocus},
    prelude::*,
    text::EditableText,
    ui_widgets::{observe, Activate},
};
use bevy_renet::RenetClient;
use shared::claude::{ClaudeOrder, ThreadId, MAIN_THREAD, MESSAGE_CHARS};
use web_time::Instant;

use super::gallery::PictureView;
use super::threads::{time_text, ClaudeThreads, Thread, View};
use super::transcript::{Transcript, TranscriptEmpty};
use super::{send_order, spawn_cut, text, Words};
use crate::camera::ViewSettings;
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::session::SessionOrigin;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::{FONT_PATH, MONO_FONT_PATH};
use crate::ui::hud::{UIMode, UiDialog};
use crate::ui::menus::pause::PauseMenu;
use crate::ui::theme;
use crate::ui::widgets::button::{small_button, ButtonVariant};
use crate::ui::widgets::drawer::{
    motion_reduced, spawn_drawer, CloseDrawer, Drawer, DrawerSettings,
};
use crate::ui::widgets::focus::keep_focus_inside;
use crate::ui::widgets::hints::{hint_bar, Hint};
use crate::ui::widgets::list::{spawn_list_card_in_slot, spawn_scroll_list, WheelStep};
use crate::ui::widgets::progress::ProgressBar;
use crate::ui::widgets::text_field::{self, spawn_text_field, Cancel, Submit, TextField};

/// The width of the drawer, less in a window that is narrower: that of the friends, with more
/// room for the lines of a transcript.
const WIDTH: f32 = 480.0;
/// The side of the dot of a card.
const DOT_SIDE: f32 = 10.0;
/// How far a notch of the wheel scrolls the cards: about one of them.
const CARDS_STEP: f32 = 64.0;
/// The most characters of the line of a card, which is cut to its width.
const CARD_CHARS: usize = 80;

/// On the root of the drawer of the threads.
#[derive(Component)]
pub struct ClaudePanel {
    panel: Entity,
    pub view: View,
    /// Whether it opened on the thread it shows: Escape then closes it.
    direct: bool,
    hints: Entity,
}

/// The list of the cards, with the threads they show in their order.
#[derive(Component, Default)]
pub struct ThreadsList(Vec<ThreadId>);

/// The card of a thread.
#[derive(Component)]
pub struct ThreadCard(pub ThreadId);

/// What changes on a card.
#[derive(Component, Clone, Copy)]
struct CardParts {
    slot: Entity,
    dot: Entity,
    title: Entity,
    line: Entity,
    time: Entity,
    /// How far its work has gone, when it is known.
    bar: Entity,
}

/// The button that stops a thread, shown while it works.
#[derive(Component)]
pub struct StopThread(pub ThreadId);

/// The field that writes to a thread.
#[derive(Component)]
pub struct MessageField(pub ThreadId);

/// How many agents work, beside the title of the drawer.
#[derive(Component)]
struct AtWork;

/// The line of a thread that says where it is, over its transcript.
#[derive(Component)]
struct StatusLine(ThreadId);

/// What tells the player what the list is for, until Claude has an agent.
#[derive(Component)]
struct NoAgents;

const CLOSE_HINT: Hint = Hint {
    keys: "Esc",
    action: "Close",
};
const MOVE_HINT: Hint = Hint {
    keys: "Tab",
    action: "Move",
};
const LIST_HINTS: &[Hint] = &[
    Hint {
        keys: "↑↓",
        action: "Choose",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    MOVE_HINT,
    CLOSE_HINT,
];
const SEND_HINT: Hint = Hint {
    keys: "Enter",
    action: "Send",
};
const THREAD_HINTS: &[Hint] = &[
    SEND_HINT,
    MOVE_HINT,
    Hint {
        keys: "Esc",
        action: "Back",
    },
];
/// Those of a thread the drawer opened on.
const DIRECT_HINTS: &[Hint] = &[SEND_HINT, MOVE_HINT, CLOSE_HINT];

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            panel_keys.after(GameSet::UiMode),
            show_panel,
            (
                update_cards,
                update_texts,
                show_stops,
                super::plan::update_plan,
            )
                .chain()
                .run_if(any_with_component::<ClaudePanel>),
        )
            .chain()
            .after(super::receive_news)
            .run_if(in_state(GameState::Game)),
    );
}

/// The way out of what the drawer shows.
#[derive(SystemParam)]
struct Leaving<'w, 's> {
    panels: Query<'w, 's, (Entity, &'static ClaudePanel)>,
    threads: ResMut<'w, ClaudeThreads>,
    commands: Commands<'w, 's>,
}

impl Leaving<'_, '_> {
    /// Goes back to the list a thread was chosen in, else closes the drawer.
    fn back(&mut self) {
        let chosen = |panel: &ClaudePanel| matches!(panel.view, View::Thread(_)) && !panel.direct;
        if self.panels.iter().any(|(_, panel)| chosen(panel)) {
            self.threads.show = Some(View::List);
        } else {
            self.close();
        }
    }

    fn close(&mut self) {
        for (entity, _) in &self.panels {
            self.commands.trigger(CloseDrawer { entity });
        }
    }
}

/// The key of the threads opens their drawer in a world of the player's own, over the game or in
/// place of its pause menu, and closes it; Escape goes back.
#[allow(clippy::too_many_arguments)]
fn panel_keys(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Option<Res<UIMode>>,
    origin: Option<Res<SessionOrigin>>,
    typing: Query<(), With<EditableText>>,
    pictures: Query<(), With<PictureView>>,
    pause: Query<(), With<PauseMenu>>,
    menus: Query<Entity, With<PauseMenu>>,
    parents: Query<&ChildOf>,
    focus: Res<InputFocus>,
    mut leaving: Leaving,
) {
    // a field takes its keys, Escape included (`Cancel`), and so does a picture shown large
    if focus.get().is_some_and(|entity| typing.contains(entity)) || !pictures.is_empty() {
        return;
    }
    let key = is_action_just_pressed(GameAction::OpenThreads, &keys, &key_map);
    if !leaving.panels.is_empty() {
        if key {
            leaving.close();
        } else if is_action_just_pressed(GameAction::Escape, &keys, &key_map) {
            leaving.back();
        }
        return;
    }
    // Claude plays in the worlds of this computer only
    let own_world = origin.as_deref().is_none_or(SessionOrigin::is_world);
    if !key || !own_world {
        return;
    }
    // where the focus is: in the pause menu, and not in a screen opened over it
    let focused = focus.get();
    let in_pause_menu = std::iter::successors(focused, |&entity| {
        parents.get(entity).ok().map(ChildOf::parent)
    })
    .any(|entity| pause.contains(entity));
    if in_pause_menu || ui_mode.is_some_and(|mode| *mode == UIMode::Closed) {
        leaving.threads.show = Some(View::List);
        leaving.threads.opener = None;
        // the drawer takes the place of the pause menu, and stays over the game
        for menu in &menus {
            leaving.commands.entity(menu).despawn();
        }
    }
}

/// Shows what `ClaudeThreads::show` asks for, in the drawer open or in one that opens.
pub(super) fn show_panel(
    mut threads: ResMut<ClaudeThreads>,
    mut panels: Query<(Entity, &mut ClaudePanel, &Drawer)>,
    settings: Option<Res<ViewSettings>>,
    assets: Res<AssetServer>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    let Some(view) = threads.show else {
        return;
    };
    let font: Handle<Font> = assets.load(FONT_PATH);
    let bar = |hints| hint_bar(hints, font.clone(), assets.load(MONO_FONT_PATH));
    let (panel, came_from) = match panels.iter_mut().next() {
        // once it slid out
        Some((_, _, drawer)) if drawer.is_closing() => return,
        Some((root, mut shown, _)) => {
            let came_from = std::mem::replace(&mut shown.view, view);
            let hints = match view {
                View::List => LIST_HINTS,
                View::Thread(_) => THREAD_HINTS,
            };
            commands.entity(shown.hints).despawn();
            shown.hints = commands.spawn((bar(hints), ChildOf(root))).id();
            shown.direct = false;
            commands.entity(shown.panel).despawn_related::<Children>();
            (shown.panel, came_from)
        }
        None => {
            let (root, panel) = spawn_drawer(
                &mut commands,
                &DrawerSettings {
                    label: tr("claude.panel.title"),
                    width: WIDTH,
                    // over the game, nothing has the focus
                    restore_focus: threads.opener,
                    still: motion_reduced(settings.as_deref()),
                },
            );
            let direct = view != View::List;
            let hints = if direct { DIRECT_HINTS } else { LIST_HINTS };
            let hints = commands.spawn((bar(hints), ChildOf(root))).id();
            commands.entity(root).insert((
                ClaudePanel {
                    panel,
                    view,
                    direct,
                    hints,
                },
                // the cursor is free under it, and the HUD hides (`pause::Overlays`)
                UiDialog,
                DespawnOnExit(GameState::Game),
            ));
            keep_focus_inside(&mut commands, root, None);
            (panel, View::Thread(MAIN_THREAD))
        }
    };
    threads.show = None;
    threads.opener = None;
    let write = std::mem::take(&mut threads.write);
    spawn_title(&mut commands, panel, &font);
    let (card, field) = match view {
        View::List => spawn_list(&mut commands, panel, &threads, came_from, &font),
        View::Thread(id) => spawn_thread(&mut commands, panel, id, &threads, &font),
    };
    focus.set(if write { field } else { card }, FocusCause::Navigated);
}

/// A row of the drawer.
fn row(gap: f32) -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(gap),
        flex_shrink: 0.0,
        ..default()
    }
}

/// What a row leaves, for the texts that are cut rather than wrapped.
fn rest() -> Node {
    Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        min_width: px(0),
        overflow: Overflow::clip(),
        ..default()
    }
}

/// A text on one line.
fn line(content: &str, font: &Handle<Font>, size: f32, colour: Color) -> impl Bundle {
    (
        text(content, font.clone(), size, colour),
        TextLayout::linebreak(LineBreak::NoWrap),
    )
}

/// The title of the drawer, how many agents work, and Close.
fn spawn_title(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    let title = commands
        .spawn((
            row(theme::space_m()),
            ChildOf(panel),
            children![
                line(
                    tr("claude.panel.title"),
                    font,
                    theme::font_l(),
                    theme::text()
                ),
                (
                    rest(),
                    children![(AtWork, line("", font, theme::font_s(), theme::muted()))]
                ),
            ],
        ))
        .id();
    let close = small_button(
        commands,
        tr("claude.panel.close"),
        ButtonVariant::Default,
        font,
    );
    commands.entity(close).insert((
        ChildOf(title),
        observe(|_: On<Activate>, mut leaving: Leaving| leaving.close()),
    ));
}

/// The button that stops the thread `id`, after which `then` has the focus.
fn spawn_stop(
    commands: &mut Commands,
    row: Entity,
    id: ThreadId,
    then: Entity,
    font: &Handle<Font>,
) {
    let stop = small_button(
        commands,
        tr("claude.panel.stop"),
        ButtonVariant::Danger,
        font,
    );
    commands.entity(stop).insert((
        StopThread(id),
        ChildOf(row),
        observe(
            move |_: On<Activate>,
                  mut client: Option<ResMut<RenetClient>>,
                  mut focus: ResMut<InputFocus>| {
                send_order(client.as_deref_mut(), &ClaudeOrder::Stop(id));
                focus.set(then, FocusCause::Navigated);
            },
        ),
    ));
}

/// The field that writes to the thread `id`, with its button, at the foot of the drawer. Returns
/// its input.
fn spawn_field(
    commands: &mut Commands,
    panel: Entity,
    id: ThreadId,
    font: &Handle<Font>,
) -> Entity {
    let foot = commands.spawn((row(theme::space_s()), ChildOf(panel))).id();
    let placeholder = tr(if id == MAIN_THREAD {
        "claude.panel.write_claude"
    } else {
        "claude.panel.write_agent"
    });
    let field = spawn_text_field(
        commands,
        &TextField {
            label: placeholder,
            placeholder,
            max_characters: Some(MESSAGE_CHARS),
            font: font.clone(),
            font_size: theme::font_s(),
            reserve_error: false,
        },
    );
    commands.entity(field.root).insert(ChildOf(foot));
    commands
        .entity(field.root)
        .entry::<Node>()
        .and_modify(|mut node| {
            // what the button leaves of the row
            node.flex_grow = 1.0;
            node.flex_basis = px(0);
            node.min_width = px(0);
        });
    let input = field.input;
    commands
        .entity(input)
        .insert(MessageField(id))
        .observe(|submit: On<Submit>, mut writing: Writing| {
            writing.send(submit.entity);
        })
        .observe(|_: On<Cancel>, mut leaving: Leaving| leaving.back());
    let send = small_button(
        commands,
        tr("claude.panel.send"),
        ButtonVariant::Default,
        font,
    );
    commands.entity(send).insert((
        ChildOf(foot),
        observe(move |_: On<Activate>, mut writing: Writing| writing.send(input)),
    ));
    input
}

/// What a message written in the drawer takes to be sent.
#[derive(SystemParam)]
struct Writing<'w, 's> {
    fields: Query<'w, 's, (&'static mut EditableText, &'static MessageField)>,
    panels: Query<'w, 's, &'static ClaudePanel>,
    threads: ResMut<'w, ClaudeThreads>,
    client: Option<ResMut<'w, RenetClient>>,
}

impl Writing<'_, '_> {
    /// Sends what the field `input` holds to its thread, and empties it. The list then gives way
    /// to the thread, where the answer comes.
    fn send(&mut self, input: Entity) {
        let Ok((mut text, field)) = self.fields.get_mut(input) else {
            return;
        };
        let message = text.value().to_string().trim().to_string();
        if message.is_empty() {
            return;
        }
        let thread = field.0;
        text_field::set_text(&mut text, "");
        send_order(
            self.client.as_deref_mut(),
            &ClaudeOrder::Tell { thread, message },
        );
        if self.panels.iter().any(|panel| panel.view == View::List) {
            self.threads.show = Some(View::Thread(thread));
        }
    }
}

/// The cards of the threads, over the field that writes to Claude. Returns the card that gets the
/// focus, that of the thread the player comes from, and the field.
fn spawn_list(
    commands: &mut Commands,
    panel: Entity,
    threads: &ClaudeThreads,
    came_from: View,
    font: &Handle<Font>,
) -> (Entity, Entity) {
    super::plan::spawn_plan(commands, panel, font);
    let scroll = spawn_scroll_list(commands, WheelStep::Px(CARDS_STEP));
    commands.entity(scroll.frame).insert(ChildOf(panel));
    let order = threads.ordered();
    let mut focused = scroll.list;
    for thread in order.iter().filter_map(|&id| threads.get(id)) {
        let (card, _) = spawn_card(commands, scroll.list, thread, font);
        if thread.head.id == MAIN_THREAD || came_from == View::Thread(thread.head.id) {
            focused = card;
        }
    }
    commands.entity(scroll.list).insert((
        // the role before the label: the label's default node must not win
        AccessibilityNode(accesskit::Node::new(Role::ListBox)),
        AccessibleLabel::new(tr("claude.panel.title")),
        ThreadsList(order),
    ));
    let hint = tr("claude.panel.no_agents");
    commands.spawn((
        NoAgents,
        text(hint, font.clone(), theme::font_s(), theme::muted()),
        ChildOf(panel),
    ));
    let field = spawn_field(commands, panel, MAIN_THREAD, font);
    (focused, field)
}

/// Spawns the card of `thread` at the end of `list`: a click or Enter shows the thread.
fn spawn_card(
    commands: &mut Commands,
    list: Entity,
    thread: &Thread,
    font: &Handle<Font>,
) -> (Entity, Entity) {
    let id = thread.head.id;
    let (slot, card) = spawn_list_card_in_slot(commands, list, &thread.head.title);
    commands
        .entity(card)
        .entry::<Node>()
        .and_modify(|mut node| {
            node.padding = UiRect::all(px(theme::space_s()));
            node.column_gap = px(theme::space_s());
        });
    let dot = commands
        .spawn((
            Node {
                width: px(DOT_SIDE),
                height: px(DOT_SIDE),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(Color::NONE),
            ChildOf(card),
        ))
        .id();
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..rest()
            },
            ChildOf(card),
        ))
        .id();
    let title = spawn_cut(
        commands,
        column,
        &thread.head.title,
        (font, theme::font_m(), theme::text()),
    );
    let words = spawn_cut(
        commands,
        column,
        "",
        (font, theme::font_s(), theme::muted()),
    );
    let bar = super::plan::spawn_bar(commands, column);
    let time = commands
        .spawn((
            line("", font, theme::font_s(), theme::muted()),
            ChildOf(card),
        ))
        .id();
    spawn_stop(commands, card, id, card, font);
    commands
        .entity(card)
        .insert((
            ThreadCard(id),
            CardParts {
                slot,
                dot,
                title,
                line: words,
                time,
                bar,
            },
        ))
        .observe(
            move |_: On<Pointer<Click>>, mut threads: ResMut<ClaudeThreads>| {
                threads.show = Some(View::Thread(id));
            },
        )
        .observe(
            move |mut event: On<FocusedInput<KeyboardInput>>,
                  mut threads: ResMut<ClaudeThreads>| {
                let input = &event.input;
                // the event bubbles: only the step on the card itself is handled
                if event.focused_entity == card
                    && input.state == ButtonState::Pressed
                    && !input.repeat
                    && matches!(input.key_code, KeyCode::Enter | KeyCode::NumpadEnter)
                {
                    threads.show = Some(View::Thread(id));
                    event.propagate(false);
                }
            },
        );
    (card, slot)
}

/// The thread `id`: the way back to the list, its title, where it is, its Stop, its transcript
/// and the field that writes to it. Returns the field twice: it gets the focus either way.
fn spawn_thread(
    commands: &mut Commands,
    panel: Entity,
    id: ThreadId,
    threads: &ClaudeThreads,
    font: &Handle<Font>,
) -> (Entity, Entity) {
    let head = commands.spawn((row(theme::space_s()), ChildOf(panel))).id();
    let back = small_button(
        commands,
        tr("claude.panel.back"),
        ButtonVariant::Default,
        font,
    );
    commands.entity(back).insert((
        ChildOf(head),
        observe(|_: On<Activate>, mut threads: ResMut<ClaudeThreads>| {
            threads.show = Some(View::List);
        }),
    ));
    let title = threads
        .get(id)
        .map(|thread| thread.head.title.as_str())
        .unwrap_or_default();
    let column = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..rest()
            },
            ChildOf(head),
        ))
        .id();
    let name = (font, theme::font_m(), theme::text());
    spawn_cut(commands, column, title, name);
    commands.spawn((
        StatusLine(id),
        line("", font, theme::font_s(), theme::muted()),
        ChildOf(column),
    ));
    let scroll = spawn_scroll_list(commands, WheelStep::Px(3.0 * theme::font_m()));
    commands.entity(scroll.frame).insert(ChildOf(panel));
    commands.entity(scroll.list).insert(Transcript::new(id));
    commands.spawn((
        TranscriptEmpty(id),
        Node {
            padding: UiRect::all(px(theme::space_s())),
            ..default()
        },
        ChildOf(scroll.list),
        children![(
            text(
                tr("claude.panel.empty"),
                font.clone(),
                theme::font_s(),
                theme::muted()
            ),
            TextLayout::linebreak(LineBreak::WordBoundary),
        )],
    ));
    let input = spawn_field(commands, panel, id, font);
    spawn_stop(commands, head, id, input, font);
    (input, input)
}

/// Keeps the cards of the list in step with the threads: a new agent gets its card, and the order
/// follows those that start and end. The cards stay, and with them the focus.
fn update_cards(
    threads: Res<ClaudeThreads>,
    mut lists: Query<(Entity, &mut ThreadsList)>,
    cards: Query<(&ThreadCard, &CardParts)>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    for (list, mut shown) in &mut lists {
        let order = threads.ordered();
        if shown.0 == order {
            continue;
        }
        let font: Handle<Font> = assets.load(FONT_PATH);
        let slots: Vec<Entity> = order
            .iter()
            .filter_map(|&id| {
                let card = cards.iter().find(|(card, _)| card.0 == id);
                match card {
                    Some((_, parts)) => Some(parts.slot),
                    None => {
                        let thread = threads.get(id)?;
                        Some(spawn_card(&mut commands, list, thread, &font).1)
                    }
                }
            })
            .collect();
        commands.entity(list).replace_children(&slots);
        shown.0 = order;
    }
}

/// Keeps what the drawer says of the threads up to date.
#[allow(clippy::type_complexity)]
fn update_texts(
    threads: Res<ClaudeThreads>,
    cards: Query<(&ThreadCard, &CardParts)>,
    at_work: Query<Entity, With<AtWork>>,
    statuses: Query<(Entity, &StatusLine)>,
    mut hints: Query<&mut Node, (With<NoAgents>, Without<ProgressBar>)>,
    mut texts: Words,
    mut dots: Query<&mut BackgroundColor>,
    mut bars: Query<(&mut ProgressBar, &mut Node)>,
) {
    let now = Instant::now();
    for (card, parts) in &cards {
        let Some(thread) = threads.get(card.0) else {
            continue;
        };
        texts.set(parts.title, &thread.head.title);
        texts.set(parts.line, &thread.summary(CARD_CHARS));
        let time = thread.took(now).map(time_text).unwrap_or_default();
        texts.set(parts.time, &time);
        if let Ok(mut dot) = dots.get_mut(parts.dot) {
            dot.0 = thread.colour(now);
        }
        super::plan::show_bar(&mut bars, parts.bar, thread.progress());
    }
    for (entity, status) in &statuses {
        if let Some(thread) = threads.get(status.0) {
            texts.set(entity, &thread.status(now));
        }
    }
    let count = threads.agents_at_work();
    let words = match count {
        0 => String::new(),
        _ => trf("claude.panel.at_work", &[("count", &count)]),
    };
    for entity in &at_work {
        texts.set(entity, &words);
    }
    for mut node in &mut hints {
        show(&mut node, threads.iter().count() == 1);
    }
}

/// Shows `node`, or takes it out of the layout.
fn show(node: &mut Mut<Node>, shown: bool) {
    let display = if shown { Display::Flex } else { Display::None };
    if node.display != display {
        node.display = display;
    }
}

/// Shows the Stop of the threads at work only.
fn show_stops(
    threads: Res<ClaudeThreads>,
    mut stops: Query<(&StopThread, &mut Node, &mut TabIndex)>,
) {
    for (stop, mut node, mut index) in &mut stops {
        let working = threads.get(stop.0).is_some_and(Thread::is_working);
        show(&mut node, working);
        // a hidden button would still take Tab
        let wanted = if working { 0 } else { -1 };
        if index.0 != wanted {
            index.0 = wanted;
        }
    }
}
