//! The badges of the threads at work, at the top right of the game: the task, the time it has
//! taken and what it does. A badge stays a little once its thread ended; a click on it opens the
//! thread.

use bevy::prelude::*;
use shared::claude::{ThreadId, MAIN_THREAD};
use web_time::{Duration, Instant};

use super::panel::show_panel;
use super::threads::{time_text, ClaudeThreads, Thread, View};
use super::{spawn_cut, text, Words};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::corner::TopRightColumn;
use crate::ui::theme;
use crate::ui::widgets::progress::ProgressBar;

/// How long a badge stays once its thread ended.
const LINGER: Duration = Duration::from_secs(4);
/// The width of a badge.
const WIDTH: f32 = 260.0;
/// The most characters of what a badge says its thread does, which is cut to its width.
const CHARS: usize = 60;

/// The badge of a thread.
#[derive(Component)]
pub struct ClaudeBadge(pub ThreadId);

/// What changes on a badge.
#[derive(Component)]
struct BadgeParts {
    /// The light, which beats while the thread works.
    light: Entity,
    title: Entity,
    time: Entity,
    doing: Entity,
    /// How far its work has gone, when it is known.
    bar: Entity,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        show_badges
            .after(super::receive_news)
            .before(show_panel)
            .run_if(in_state(GameState::Game)),
    );
}

/// Whether a thread has a badge at `now`.
fn has_badge(thread: &Thread, now: Instant) -> bool {
    thread.is_working() || thread.ended_for(now).is_some_and(|ago| ago < LINGER)
}

/// Gives each thread at work its badge, keeps what it says, and takes it away a little after the
/// end.
fn show_badges(
    threads: Res<ClaudeThreads>,
    badges: Query<(Entity, &ClaudeBadge, &BadgeParts)>,
    mut texts: Words,
    mut lights: Query<&mut BackgroundColor>,
    mut bars: Query<(&mut ProgressBar, &mut Node)>,
    column: Option<Single<Entity, With<TopRightColumn>>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    let now = Instant::now();
    for (entity, badge, parts) in &badges {
        let Some(thread) = threads.get(badge.0).filter(|t| has_badge(t, now)) else {
            commands.entity(entity).despawn();
            continue;
        };
        let time = thread.took(now).map(time_text).unwrap_or_default();
        for (entity, words) in [
            (parts.title, thread.head.title.as_str()),
            (parts.time, time.as_str()),
            (parts.doing, thread.summary(CHARS).as_str()),
        ] {
            texts.set(entity, words);
        }
        if let Ok(mut light) = lights.get_mut(parts.light) {
            light.0 = thread.colour(now);
        }
        super::plan::show_bar(&mut bars, parts.bar, thread.progress());
    }
    let Some(column) = column else {
        return;
    };
    for thread in threads.iter().filter(|thread| has_badge(thread, now)) {
        let id = thread.head.id;
        if !badges.iter().any(|(_, badge, _)| badge.0 == id) {
            spawn_badge(&mut commands, *column, id, &assets);
        }
    }
}

fn spawn_badge(commands: &mut Commands, column: Entity, id: ThreadId, assets: &AssetServer) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let badge = commands
        .spawn((
            ClaudeBadge(id),
            ChildOf(column),
            Node {
                width: px(WIDTH),
                padding: UiRect::all(px(theme::space_s())),
                column_gap: px(theme::space_s()),
                align_items: AlignItems::Center,
                border: UiRect::left(px(3.0)),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.85)),
            // the edge of Claude's own badge stands out from those of its agents
            BorderColor::all(if id == MAIN_THREAD {
                theme::accent()
            } else {
                theme::bevel_hi()
            }),
        ))
        .observe(
            move |_: On<Pointer<Click>>, mut threads: ResMut<ClaudeThreads>| {
                threads.show = Some(View::Thread(id));
            },
        )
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
    let light = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                width: px(10.0),
                height: px(10.0),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(theme::accent()),
            ChildOf(badge),
        ))
        .id();
    let words = commands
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
            ChildOf(badge),
        ))
        .id();
    // the title is cut to what the time leaves it
    let row = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                column_gap: px(theme::space_s()),
                // the time at the right edge, whatever the length of the title
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            ChildOf(words),
        ))
        .id();
    let small = theme::font_s();
    let title = spawn_cut(commands, row, "", (&font, small, theme::text()));
    let time = commands
        .spawn((
            Pickable::IGNORE,
            text("", font.clone(), small, theme::muted()),
            TextLayout::linebreak(LineBreak::NoWrap),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(row),
        ))
        .id();
    let doing = spawn_cut(commands, words, "", (&font, small * 0.85, theme::muted()));
    let bar = super::plan::spawn_bar(commands, words);
    commands.entity(badge).insert(BadgeParts {
        light,
        title,
        time,
        doing,
        bar,
    });
}
