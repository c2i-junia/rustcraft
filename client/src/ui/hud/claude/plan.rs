//! Claude's plan at the head of the list of the threads (`ClaudeNews::Plan`): a box for each
//! step, empty, under way, ticked or failed, its words, and the time it took. Its steps follow
//! their agents (`ClaudeThreads::step_state`).
//!
//! Also the thin bar of the work of a thread on its card and its badge, shown only when the game
//! knows how far it has gone (`Thread::progress`).

use bevy::prelude::*;
use shared::claude::StepState;
use web_time::Instant;

use super::threads::{time_text, ClaudeThreads};
use super::{spawn_cut, text, Words};
use crate::i18n::{tr, trf};
use crate::ui::theme;
use crate::ui::widgets::progress::{progress_bar_filled, ProgressBar};

/// The side of the box of a step.
const BOX: f32 = 12.0;
/// The height of the bar of the work of a thread.
const BAR: f32 = 5.0;

/// The plan, in the drawer.
#[derive(Component)]
pub struct PlanView {
    /// The steps it shows, and where each is.
    shown: Vec<(String, StepState)>,
    /// How many are done, beside its title.
    count: Entity,
    rows: Entity,
}

/// A step of the plan, in the order of the plan.
#[derive(Component)]
pub struct PlanRow {
    pub index: usize,
    time: Entity,
}

/// Spawns the plan in `parent`, hidden while there is none.
pub fn spawn_plan(commands: &mut Commands, parent: Entity, font: &Handle<Font>) -> Entity {
    let view = commands
        .spawn((
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                padding: UiRect::all(px(theme::space_s())),
                border: UiRect::left(px(2.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme::raise()),
            BorderColor::all(theme::accent()),
            ChildOf(parent),
        ))
        .id();
    let head = commands
        .spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                margin: UiRect::bottom(px(theme::space_xs())),
                ..default()
            },
            ChildOf(view),
        ))
        .id();
    commands.spawn((
        text(
            tr("claude.plan.title"),
            font.clone(),
            theme::font_s(),
            theme::text(),
        ),
        ChildOf(head),
    ));
    let count = commands
        .spawn((
            text("", font.clone(), theme::font_s(), theme::muted()),
            ChildOf(head),
        ))
        .id();
    let rows = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_xs()),
                ..default()
            },
            ChildOf(view),
        ))
        .id();
    commands.entity(view).insert(PlanView {
        shown: Vec::new(),
        count,
        rows,
    });
    view
}

/// The look of the box of a step in `state`: its fill and its edge.
fn box_colours(state: StepState) -> (Color, Color) {
    match state {
        StepState::Todo => (Color::NONE, theme::muted()),
        StepState::Doing => (theme::accent().with_alpha(0.35), theme::accent()),
        StepState::Done => (theme::ok(), theme::ok()),
        StepState::Failed => (theme::danger(), theme::danger()),
    }
}

/// Keeps the plan in step with Claude's: its steps when they change, their times as they run.
pub(super) fn update_plan(
    threads: Res<ClaudeThreads>,
    mut views: Query<(&mut PlanView, &mut Node)>,
    rows: Query<&PlanRow>,
    assets: Res<AssetServer>,
    mut texts: Words,
    mut commands: Commands,
) {
    let now = Instant::now();
    let plan = threads.plan();
    let wanted: Vec<(String, StepState)> = plan
        .iter()
        .map(|entry| (entry.step.text.clone(), threads.step_state(entry)))
        .collect();
    for (mut view, mut node) in &mut views {
        let display = if plan.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
        }
        let done = wanted.iter().filter(|(_, state)| *state == StepState::Done);
        let count = trf(
            "claude.plan.count",
            &[("done", &done.count()), ("all", &wanted.len())],
        );
        texts.set(view.count, &count);
        if view.shown != wanted {
            let font: Handle<Font> = assets.load(crate::ui::assets::FONT_PATH);
            commands.entity(view.rows).despawn_related::<Children>();
            for (index, (words, state)) in wanted.iter().enumerate() {
                spawn_row(&mut commands, view.rows, index, words, *state, &font);
            }
            view.shown = wanted.clone();
            continue;
        }
        for row in &rows {
            let Some(entry) = plan.get(row.index) else {
                continue;
            };
            let time = threads.step_time(entry, now).map(time_text);
            texts.set(row.time, &time.unwrap_or_default());
        }
    }
}

fn spawn_row(
    commands: &mut Commands,
    rows: Entity,
    index: usize,
    words: &str,
    state: StepState,
    font: &Handle<Font>,
) {
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(rows),
        ))
        .id();
    let (fill, edge) = box_colours(state);
    commands.spawn((
        Node {
            width: px(BOX),
            height: px(BOX),
            flex_shrink: 0.0,
            border: UiRect::all(px(2.0)),
            ..default()
        },
        BackgroundColor(fill),
        BorderColor::all(edge),
        ChildOf(row),
    ));
    let holder = commands
        .spawn((
            Node {
                flex_grow: 1.0,
                flex_basis: px(0.0),
                min_width: px(0.0),
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let shade = match state {
        StepState::Done => theme::muted(),
        StepState::Failed => theme::danger(),
        StepState::Todo | StepState::Doing => theme::text(),
    };
    spawn_cut(commands, holder, words, (font, theme::font_s(), shade));
    let time = commands
        .spawn((
            text("", font.clone(), theme::font_s() * 0.85, theme::muted()),
            TextLayout::linebreak(LineBreak::NoWrap),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    commands.entity(row).insert(PlanRow { index, time });
}

/// The thin bar of the work of a thread, in `parent`, hidden until its progress is known.
pub fn spawn_bar(commands: &mut Commands, parent: Entity) -> Entity {
    let bar = commands
        .spawn((
            progress_bar_filled(tr("claude.progress"), theme::accent()),
            ChildOf(parent),
        ))
        .id();
    commands.entity(bar).entry::<Node>().and_modify(|mut node| {
        node.display = Display::None;
        node.height = px(BAR);
        node.border = UiRect::all(px(1.0));
        node.margin = UiRect::top(px(2.0));
    });
    bar
}

/// Shows `progress` on the bar `bar`, or hides it when it is not known.
pub fn show_bar(
    bars: &mut Query<(&mut ProgressBar, &mut Node)>,
    bar: Entity,
    progress: Option<f32>,
) {
    let Ok((mut value, mut node)) = bars.get_mut(bar) else {
        return;
    };
    let display = match progress {
        Some(part) => {
            if value.0 != part {
                value.0 = part;
            }
            Display::Flex
        }
        None => Display::None,
    };
    if node.display != display {
        node.display = display;
    }
}
