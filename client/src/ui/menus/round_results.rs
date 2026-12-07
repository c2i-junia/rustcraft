//! The results of a round of a mini-game of the official network
//! (`ServerToClientMessage::RoundResults`), in the middle of the screen with the cursor free: the
//! verdict and the game, the players in their order with their score, the shards (the coins of
//! the network) the hub credited, how long before the next step, and two buttons, Play again
//! (`/again`, with how many chose it, also the key of `GameAction::ToggleReady`, G by default) and
//! Back to lobby (`/lobby`, also the key of `GameAction::BackToLobby`,
//! `waiting_room::back_to_lobby_with_the_key`), each showing its key. The panel is built once; the
//! countdown, the shards and the count of Play again change in place, so that the keyboard's
//! focus stays where it is.
//!
//! On the official network, the experience of the round comes with the shards
//! (`RoundResultsView::progress`): the Braise level, its bar filling from the experience before
//! the round to the one after, the experience and the shards counting up, a flourish and a sound
//! when the bar passes a level, and a toast for each trophy unlocked and challenge done. While a
//! season runs, the tier of its track and its bar fill along, a toast telling each cosmetic of
//! the track reached; the featured mode of the week shows as a line of the experience.
//!
//! In a Game Night, the next game comes from the night: there is no Play again, and the
//! standings of the night (`game_night`) take the place of the results once they show, for the
//! rest of the round.
//!
//! In a series of rounds (`round_hud::RoundSeries`), the results show its score under the
//! verdict; between two of its rounds there is no Play again either, the next round coming by
//! itself, and the last results tell who took the series.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabGroup, AutoFocus, InputFocus},
    prelude::*,
    ui_widgets::{observe, Activate},
};
use rustcraft_protocol::progression::LevelProgress;
use rustcraft_protocol::season::{cosmetic_of_tier, tier_of, TierProgress, TIERS};
use shared::messages::{RoundProgressView, RoundResultsView, RoundSeriesView, RoundVerdict};

use crate::audio::{PlaySound, Sound};
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::state::GameState;
use crate::state::KeyMap;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::chat::ChatOpensOver;
use crate::ui::hud::round_hud::{rgb, spawn_series_line, RoundSeries};
use crate::ui::hud::round_intro::{EMBER, FROST, GOLD};
use crate::ui::hud::waiting_room::{lobby_label, with_key, WaitingRoomCommand, LOBBY_COMMAND};
use crate::ui::hud::UIMode;
use crate::ui::hud::UiDialog;
use crate::ui::menus::game_night::GameNight;
use crate::ui::menus::profile::{challenge_text, LEVEL_MARK};
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::focus::{keep_focus_inside, release_focus, ArrowNav};
use crate::ui::widgets::progress::{progress_bar_filled, ProgressBar};
use crate::ui::widgets::toast::{show_toast, ToastKind};

/// `/again`: the player chooses to play again, or no longer does.
pub const AGAIN_COMMAND: WaitingRoomCommand = WaitingRoomCommand("again");

/// The mark of a choice made: a character of the pixel font.
const CHOSEN_MARK: &str = "√";
/// The width of the panel.
const PANEL_WIDTH: f32 = 520.0;
/// The side of the square of a player's colour.
const SWATCH: f32 = 12.0;
/// How long the experience and the shards of a round take to roll in.
pub const ROLL_SECONDS: f32 = 1.6;
/// How long the flourish of a level up takes to settle.
const FLOURISH_SECONDS: f32 = 0.6;

/// The results the server sent last; `None` once taken away.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct RoundResults(pub Option<RoundResultsView>);

/// The root of the results.
#[derive(Component)]
pub struct RoundResultsRoot;

/// The text of the shards, of the countdown, and the Play again button: what changes in place.
#[derive(Component)]
pub struct ShardsText;
#[derive(Component)]
pub struct NextText;
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct ResultsButton(pub WaitingRoomCommand);

/// The section of the experience of the round, filled once the hub's progress came.
#[derive(Component)]
pub struct ProgressSection;

/// The experience and the shards of the round rolling in: from the experience before the round
/// to the one after, and that of the season's track (its number, before and after), the level
/// shown, how long ago the last level up was, and whether all of it settled.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct XpRoll {
    pub from: u64,
    pub to: u64,
    pub season: Option<(u32, u64, u64)>,
    pub elapsed: f32,
    pub level: u32,
    pub flourish: Option<f32>,
    pub settled: bool,
}

/// The texts of the section, and its bar.
#[derive(Component)]
pub struct LevelText;
#[derive(Component)]
pub struct XpGainText;
#[derive(Component)]
pub struct LevelUpText;
#[derive(Component)]
pub struct XpBar;
/// The tier of the season's track, and its bar.
#[derive(Component)]
pub struct SeasonTierText;
#[derive(Component)]
pub struct SeasonBar;

/// Forgets the results of an earlier session.
pub fn forget_round_results(mut results: ResMut<RoundResults>) {
    results.0 = None;
}

/// The verdict as it reads, and its colour.
pub fn verdict(verdict: RoundVerdict) -> (&'static str, Color) {
    match verdict {
        RoundVerdict::Victory => (tr("minigame.victory"), GOLD),
        RoundVerdict::Defeat => (tr("minigame.defeat"), theme::danger()),
        RoundVerdict::Draw => (tr("minigame.draw"), FROST),
        RoundVerdict::Over => (tr("minigame.over"), theme::text()),
    }
}

/// The line of the shards: credited, or awaited from the hub.
pub fn shards_line(results: &RoundResultsView) -> String {
    match results.shards {
        Some(shards) => trf("minigame.shards", &[("shards", &shards)]),
        None => tr("minigame.shards_pending").to_string(),
    }
}

/// How long before the next round, for a player who chose to play again or in a series that
/// goes on, or the lobby.
pub fn next_line(results: &RoundResultsView, series: Option<&RoundSeriesView>) -> String {
    if let Some(series) = series.filter(|series| !series.over) {
        return trf(
            "minigame.series.next",
            &[
                ("round", &(series.round + 1)),
                ("seconds", &results.seconds),
            ],
        );
    }
    let key = if results.chosen {
        "minigame.next_in"
    } else {
        "minigame.lobby_in"
    };
    trf(key, &[("seconds", &results.seconds)])
}

/// The label of Play again, with how many chose it, marked once the player did, after its key
/// ("[G] Play again (0/2)").
pub fn again_label(results: &RoundResultsView, key_map: &KeyMap) -> String {
    let label = trf(
        "minigame.again",
        &[("again", &results.again), ("players", &results.players)],
    );
    let label = if results.chosen {
        format!("{CHOSEN_MARK} {label}")
    } else {
        label
    };
    with_key(&label, GameAction::ToggleReady, key_map)
}

/// The key of `GameAction::ToggleReady` plays again while the results show Play again, unless the
/// chat has the focus.
pub fn play_again_with_the_key(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    buttons: Query<(Entity, &ResultsButton)>,
    mut commands: MessageWriter<WaitingRoomCommand>,
) {
    if *ui_mode != UIMode::Typing
        && shows_again(&buttons)
        && is_action_just_pressed(GameAction::ToggleReady, &keys, &key_map)
    {
        commands.write(AGAIN_COMMAND);
    }
}

/// Opens the results when the server sends them, changes what changes in place, and closes them
/// when it takes them away, or once the standings of a Game Night took their place. A victory is
/// heard.
#[allow(clippy::too_many_arguments)]
pub fn show_round_results(
    results: Res<RoundResults>,
    series: Res<RoundSeries>,
    night: Res<GameNight>,
    mut replaced: Local<bool>,
    roots: Query<Entity, With<RoundResultsRoot>>,
    mut shards: Query<&mut Text, (With<ShardsText>, Without<NextText>)>,
    mut next: Query<&mut Text, (With<NextText>, Without<ShardsText>)>,
    buttons: Query<(Entity, &ResultsButton)>,
    assets: Res<AssetServer>,
    key_map: Res<KeyMap>,
    mut focus: ResMut<InputFocus>,
    parents: Query<&ChildOf>,
    mut sounds: MessageWriter<PlaySound>,
    mut commands: Commands,
) {
    let series_changed = series.is_changed();
    if !results.is_changed() && !night.is_changed() && !series_changed {
        return;
    }
    if results.0.is_none() {
        *replaced = false;
    } else if night.shows_standings() {
        *replaced = true;
    }
    let shown = results.0.as_ref().filter(|_| !*replaced);
    let series = series.0.as_ref();
    match (shown, roots.single()) {
        // the series ended under the results (the other side left): they tell it now
        (Some(view), Ok(root))
            if series_changed
                && series.is_some_and(|series| series.over)
                && night.0.is_none()
                && !shows_again(&buttons) =>
        {
            commands.entity(root).despawn();
            spawn_round_results(
                &mut commands,
                &assets,
                &key_map,
                view,
                series,
                night.0.is_some(),
            );
        }
        (Some(view), Err(_)) => {
            spawn_round_results(
                &mut commands,
                &assets,
                &key_map,
                view,
                series,
                night.0.is_some(),
            );
            if view.verdict == RoundVerdict::Victory {
                sounds.write(PlaySound::here(Sound::Victory));
            }
        }
        (Some(view), Ok(_)) => {
            // with the progress, the shards roll in (`roll_round_progress`)
            if view.progress.is_none() {
                for mut text in &mut shards {
                    text.0 = shards_line(view);
                }
            }
            for mut text in &mut next {
                text.0 = next_line(view, series);
            }
            for (entity, button) in &buttons {
                if *button == ResultsButton(AGAIN_COMMAND) {
                    commands
                        .entity(entity)
                        .queue(set_label(&again_label(view, &key_map)));
                }
            }
        }
        (None, Ok(root)) => {
            release_focus(root, &mut focus, &parents);
            commands.entity(root).despawn();
        }
        (None, Err(_)) => {}
    }
}

/// Whether the results show Play again.
fn shows_again(buttons: &Query<(Entity, &ResultsButton)>) -> bool {
    buttons
        .iter()
        .any(|(_, button)| *button == ResultsButton(AGAIN_COMMAND))
}

/// The results, with the score of `series`, without Play again `in_night` or while the series
/// goes on.
fn spawn_round_results(
    commands: &mut Commands,
    assets: &AssetServer,
    key_map: &KeyMap,
    view: &RoundResultsView,
    series: Option<&RoundSeriesView>,
    in_night: bool,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let text = |text: &str, size: f32, color: Color| {
        (
            Text::new(text),
            TextFont {
                font: font.clone().into(),
                font_size: px(size).into(),
                ..default()
            },
            TextColor(color),
            TextShadow {
                offset: Vec2::splat(2.0),
                color: theme::bevel_lo(),
            },
            Pickable::IGNORE,
        )
    };
    let (verdict, color) = verdict(view.verdict);
    let root = commands
        .spawn((
            RoundResultsRoot,
            ChatOpensOver,
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(verdict),
            TabGroup::modal(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(theme::bevel_lo().with_alpha(0.45)),
            Visibility::Visible,
            // under the death screen, which the last one out may see first
            GlobalZIndex(3),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                width: px(PANEL_WIDTH),
                max_width: percent(94),
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                padding: UiRect::all(px(theme::space_xl())),
                border: UiRect::all(px(2.0)),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.94)),
            BorderColor::all(theme::accent_lo()),
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        text(
            &format!("{verdict} · {}", tr(&view.title)),
            theme::font_xl(),
            color,
        ),
        ChildOf(panel),
    ));
    if let Some(series) = series {
        spawn_series_line(commands, panel, series, &font);
    }
    let rows = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    for row in &view.rows {
        let line = commands
            .spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: px(theme::space_s()),
                    padding: UiRect::vertical(px(theme::space_xs())),
                    border: UiRect::bottom(px(1.0)),
                    ..default()
                },
                BorderColor::all(theme::raise()),
                BackgroundColor(if row.you {
                    theme::raise().with_alpha(0.6)
                } else {
                    Color::NONE
                }),
                ChildOf(rows),
            ))
            .id();
        commands.spawn((
            text(
                &format!("{}.", row.placement),
                theme::font_m(),
                theme::muted(),
            ),
            Node {
                width: px(theme::font_m() * 2.0),
                ..default()
            },
            ChildOf(line),
        ));
        commands.spawn((
            Node {
                width: px(SWATCH),
                height: px(SWATCH),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(rgb(row.color)),
            ChildOf(line),
        ));
        let name_color = if row.you {
            theme::text()
        } else {
            theme::muted()
        };
        commands.spawn((
            text(&row.name, theme::font_m(), name_color),
            Node {
                flex_grow: 1.0,
                ..default()
            },
            ChildOf(line),
        ));
        let score = match tr(&row.stat) {
            "" => row.score.clone(),
            stat => format!("{} {stat}", row.score),
        };
        commands.spawn((text(&score, theme::font_m(), theme::text()), ChildOf(line)));
    }
    if view.verdict != RoundVerdict::Over {
        commands.spawn((
            text(&shards_line(view), theme::font_m(), GOLD),
            ShardsText,
            ChildOf(panel),
        ));
    }
    commands.spawn((
        ProgressSection,
        // shown once the progress came
        Node {
            display: Display::None,
            flex_direction: FlexDirection::Column,
            row_gap: px(theme::space_xs()),
            ..default()
        },
        ChildOf(panel),
    ));
    commands.spawn((
        text(&next_line(view, series), theme::font_s(), theme::muted()),
        NextText,
        ChildOf(panel),
    ));
    let actions = commands
        .spawn((
            ArrowNav,
            Node {
                column_gap: px(theme::space_s()),
                margin: UiRect::top(px(theme::space_s())),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let lobby = (
        button(&lobby_label(key_map), ButtonVariant::Default, font.clone()),
        ResultsButton(LOBBY_COMMAND),
        observe(act_on_results_button),
        ChildOf(actions),
    );
    if in_night || series.is_some_and(|series| !series.over) {
        let lobby = commands.spawn((lobby, AutoFocus)).id();
        keep_focus_inside(commands, root, Some(lobby));
        return;
    }
    let again = commands
        .spawn((
            button(&again_label(view, key_map), ButtonVariant::Primary, font),
            ResultsButton(AGAIN_COMMAND),
            AutoFocus,
            observe(act_on_results_button),
            ChildOf(actions),
        ))
        .id();
    // the widest, the call to play again
    commands
        .entity(again)
        .entry::<Node>()
        .and_modify(|mut node| node.flex_grow = 1.0);
    commands.spawn(lobby);
    keep_focus_inside(commands, root, Some(again));
}

/// The line of the level in the results: `♦ Level 7`.
pub fn level_line(level: u32) -> String {
    trf("profile.level", &[("mark", &LEVEL_MARK), ("level", &level)])
}

/// Where the experience of the round came from: `Participation +20 · Win +30`.
pub fn xp_lines(progress: &RoundProgressView) -> String {
    progress
        .lines
        .iter()
        .map(|(reason, xp)| format!("{} +{xp}", tr(reason)))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The line of the season in the results: `Season 1 · Tier 7 / 30`.
pub fn season_line(number: u32, xp: u64) -> String {
    trf(
        "progress.season_tier",
        &[
            ("number", &number),
            ("tier", &tier_of(xp)),
            ("tiers", &TIERS),
        ],
    )
}

/// Fills the section of the experience once the hub's progress came, and tells each trophy
/// unlocked, each challenge done and each cosmetic of the season's track reached in a toast.
pub fn show_round_progress(
    results: Res<RoundResults>,
    sections: Query<Entity, (With<ProgressSection>, Without<XpRoll>)>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    if !results.is_changed() {
        return;
    }
    let Some(progress) = results.0.as_ref().and_then(|view| view.progress.as_ref()) else {
        return;
    };
    let Ok(section) = sections.single() else {
        return;
    };
    let font: Handle<Font> = assets.load(FONT_PATH);
    let text = |text: String, size: f32, color: Color| {
        (
            Text::new(text),
            TextFont {
                font: font.clone().into(),
                font_size: px(size).into(),
                ..default()
            },
            TextColor(color),
            TextShadow {
                offset: Vec2::splat(2.0),
                color: theme::bevel_lo(),
            },
            Pickable::IGNORE,
        )
    };
    let level = LevelProgress::of(progress.xp_before);
    commands
        .entity(section)
        .entry::<Node>()
        .and_modify(|mut node| node.display = Display::Flex);
    commands.entity(section).insert(XpRoll {
        from: progress.xp_before,
        to: progress.xp_after.max(progress.xp_before),
        season: progress.season.as_ref().map(|season| {
            (
                season.number,
                season.xp_before,
                season.xp_after.max(season.xp_before),
            )
        }),
        elapsed: 0.0,
        level: level.level,
        flourish: None,
        settled: false,
    });
    let head = commands
        .spawn((
            Node {
                align_items: AlignItems::Baseline,
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(section),
        ))
        .id();
    commands.spawn((
        text(level_line(level.level), theme::font_m(), EMBER),
        LevelText,
        ChildOf(head),
    ));
    commands.spawn((
        text(tr("progress.level_up").to_string(), theme::font_m(), GOLD),
        LevelUpText,
        UiTransform::default(),
        Visibility::Hidden,
        ChildOf(head),
    ));
    commands.spawn((
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(head),
    ));
    commands.spawn((
        text(
            trf("progress.xp_gain", &[("xp", &0)]),
            theme::font_m(),
            GOLD,
        ),
        XpGainText,
        ChildOf(head),
    ));
    commands
        .spawn((
            progress_bar_filled(tr("profile.xp_bar"), theme::experience()),
            XpBar,
            ChildOf(section),
        ))
        .insert(ProgressBar(level.fraction()));
    commands.spawn((
        text(xp_lines(progress), theme::font_s(), theme::muted()),
        ChildOf(section),
    ));
    // the track of the season, filling along
    if let Some(season) = &progress.season {
        commands.spawn((
            text(
                season_line(season.number, season.xp_before),
                theme::font_s(),
                FROST,
            ),
            SeasonTierText,
            ChildOf(section),
        ));
        commands
            .spawn((
                progress_bar_filled(tr("profile.season.bar"), FROST),
                SeasonBar,
                ChildOf(section),
            ))
            .insert(ProgressBar(TierProgress::of(season.xp_before).fraction()));
        for tier in tier_of(season.xp_before) + 1..=tier_of(season.xp_after) {
            if let Some(cosmetic) = cosmetic_of_tier(season.number, tier) {
                let name = tr(&format!("cosmetic.{}", cosmetic.id)).to_string();
                let line = trf("progress.season_toast", &[("cosmetic", &name)]);
                show_toast(&mut commands, &line, ToastKind::Achievement, font.clone());
            }
        }
    }
    for trophy in &progress.trophies {
        let name = tr(&format!("trophy.{}", trophy.id)).to_string();
        let line = trf("progress.trophy_toast", &[("trophy", &name)]);
        show_toast(&mut commands, &line, ToastKind::Achievement, font.clone());
    }
    for challenge in progress
        .challenges
        .iter()
        .filter(|challenge| challenge.done)
    {
        let line = trf(
            "progress.challenge_toast",
            &[("challenge", &challenge_text(challenge))],
        );
        show_toast(&mut commands, &line, ToastKind::Achievement, font.clone());
    }
}

/// Rolls the experience and the shards of the round in: the bar fills, passing each level with
/// a flourish and a sound, and the experience and the shards count up.
#[allow(clippy::type_complexity)]
pub fn roll_round_progress(
    time: Res<Time>,
    results: Res<RoundResults>,
    mut rolls: Query<&mut XpRoll>,
    mut bars: Query<&mut ProgressBar, With<XpBar>>,
    mut season_bars: Query<&mut ProgressBar, (With<SeasonBar>, Without<XpBar>)>,
    mut texts: ParamSet<(
        Query<&mut Text, With<LevelText>>,
        Query<&mut Text, With<XpGainText>>,
        Query<&mut Text, With<ShardsText>>,
        Query<&mut Text, With<SeasonTierText>>,
    )>,
    mut flourish: Query<(&mut Visibility, &mut UiTransform), With<LevelUpText>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let Some(view) = results.0.as_ref() else {
        return;
    };
    for mut roll in &mut rolls {
        if roll.settled {
            continue;
        }
        roll.elapsed += time.delta_secs();
        let t = (roll.elapsed / ROLL_SECONDS).clamp(0.0, 1.0);
        // fast, then slower as it reaches its end
        let eased = 1.0 - (1.0 - t).powi(3);
        let xp = roll.from + ((roll.to - roll.from) as f32 * eased).round() as u64;
        let level = LevelProgress::of(xp);
        for mut bar in &mut bars {
            bar.0 = level.fraction();
        }
        if level.level > roll.level {
            roll.level = level.level;
            roll.flourish = Some(0.0);
            sounds.write(PlaySound::here(Sound::LevelUp));
            for mut text in &mut texts.p0() {
                text.0 = level_line(level.level);
            }
        }
        for mut text in &mut texts.p1() {
            text.0 = trf("progress.xp_gain", &[("xp", &(xp - roll.from))]);
        }
        if let Some((number, from, to)) = roll.season {
            let xp = from + ((to - from) as f32 * eased).round() as u64;
            for mut bar in &mut season_bars {
                bar.0 = TierProgress::of(xp).fraction();
            }
            for mut text in &mut texts.p3() {
                text.0 = season_line(number, xp);
            }
        }
        if let Some(shards) = view.shards {
            let shown = (shards as f32 * eased).round() as u32;
            for mut text in &mut texts.p2() {
                text.0 = trf("minigame.shards", &[("shards", &shown)]);
            }
        }
        if let Some(since) = roll.flourish.as_mut() {
            *since += time.delta_secs();
            // a pop that settles
            let settle = (*since / FLOURISH_SECONDS).clamp(0.0, 1.0);
            let scale = 1.0 + 0.5 * (1.0 - settle) * (1.0 - settle);
            for (mut visibility, mut transform) in &mut flourish {
                *visibility = Visibility::Inherited;
                transform.scale = Vec2::splat(scale);
            }
        }
        roll.settled = t >= 1.0 && roll.flourish.is_none_or(|since| since >= FLOURISH_SECONDS);
    }
}

fn act_on_results_button(
    event: On<Activate>,
    buttons: Query<&ResultsButton>,
    mut commands: MessageWriter<WaitingRoomCommand>,
) {
    if let Ok(button) = buttons.get(event.entity) {
        commands.write(button.0);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use bevy::ecs::message::MessageCursor;
    use shared::messages::ResultRowView;

    use super::*;

    pub(crate) fn results(shards: Option<u32>, again: u32, chosen: bool) -> RoundResultsView {
        let row = |placement: u32, name: &str, score: &str, color: u32, you: bool| ResultRowView {
            placement,
            name: name.to_string(),
            score: score.to_string(),
            stat: "minigame.results.survived".to_string(),
            color,
            you,
        };
        RoundResultsView {
            title: "floor.name".to_string(),
            verdict: RoundVerdict::Victory,
            rows: vec![
                row(1, "Camille", "1:12", 0x5FE1FF, true),
                row(2, "Audran", "0:58", 0xFF6A1A, false),
            ],
            shards,
            again,
            players: 2,
            chosen,
            seconds: 12,
            progress: None,
        }
    }

    /// The results of a round on the network, the experience passing level 10, with a trophy
    /// unlocked and a challenge done.
    pub(crate) fn with_progress() -> RoundResultsView {
        use crate::ui::menus::profile::tests::challenge;
        use shared::messages::{TrophyTierView, TrophyView};
        let lines = [
            ("progress.xp.participation", 20),
            ("progress.xp.placement", 20),
            ("progress.xp.win", 30),
            ("progress.xp.challenge", 60),
        ];
        RoundResultsView {
            progress: Some(RoundProgressView {
                xp_before: 1700,
                xp_after: 1830,
                lines: lines
                    .iter()
                    .map(|(reason, xp)| (reason.to_string(), *xp))
                    .collect(),
                trophies: vec![TrophyView {
                    id: "level_10".to_string(),
                    game: "network".to_string(),
                    tier: TrophyTierView::Silver,
                    unlocked: true,
                }],
                challenges: vec![challenge("wins", None, 2, 2)],
                season: None,
            }),
            ..results(Some(22), 1, false)
        }
    }

    /// The results of a round of the featured mode of the week, its experience doubled, which
    /// passes the fifth tier of Season 1 and its cosmetic.
    pub(crate) fn with_season() -> RoundResultsView {
        use shared::messages::SeasonProgressView;
        let lines = [
            ("progress.xp.participation", 20),
            ("progress.xp.placement", 20),
            ("progress.xp.win", 30),
            ("progress.xp.featured", 70),
        ];
        RoundResultsView {
            progress: Some(RoundProgressView {
                xp_before: 1_200,
                xp_after: 1_340,
                lines: lines
                    .iter()
                    .map(|(reason, xp)| (reason.to_string(), *xp))
                    .collect(),
                trophies: Vec::new(),
                challenges: Vec::new(),
                season: Some(SeasonProgressView {
                    number: 1,
                    xp_before: 920,
                    xp_after: 1_060,
                }),
            }),
            ..results(Some(22), 1, false)
        }
    }

    /// The roll of the experience brought to its end.
    fn end_the_roll(world: &mut World) {
        for mut roll in world.query::<&mut XpRoll>().iter_mut(world) {
            roll.elapsed = ROLL_SECONDS;
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<RoundResults>()
            .init_resource::<GameNight>()
            .init_resource::<RoundSeries>()
            .init_resource::<InputFocus>()
            .insert_resource(crate::input::keyboard::default_bindings())
            .add_message::<PlaySound>()
            .add_message::<WaitingRoomCommand>()
            .add_systems(
                Update,
                (show_round_results, show_round_progress, roll_round_progress).chain(),
            );
        crate::i18n::on_the_test_thread(&mut app);
        app.update();
        app
    }

    fn shown(app: &mut App) -> Vec<String> {
        crate::ui::hud::texts_under::<RoundResultsRoot>(app.world_mut())
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_results() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden.world_mut().init_resource::<Messages<PlaySound>>();
        golden.world_mut().init_resource::<GameNight>();
        golden.world_mut().init_resource::<RoundSeries>();
        golden
            .world_mut()
            .insert_resource(crate::input::keyboard::default_bindings());
        golden
            .world_mut()
            .insert_resource(RoundResults(Some(results(Some(12), 1, false))));
        golden.run_system(show_round_results);
        golden.wait_for_fonts();
        golden.assert_matches("round_results");
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_experience_bar() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden.world_mut().init_resource::<Messages<PlaySound>>();
        golden.world_mut().init_resource::<GameNight>();
        golden.world_mut().init_resource::<RoundSeries>();
        golden
            .world_mut()
            .insert_resource(crate::input::keyboard::default_bindings());
        golden
            .world_mut()
            .insert_resource(RoundResults(Some(with_progress())));
        golden.run_system(show_round_results);
        golden.run_system(show_round_progress);
        end_the_roll(golden.world_mut());
        golden.run_system(roll_round_progress);
        // the flourish of the level up settled
        let world = golden.world_mut();
        for mut roll in world.query::<&mut XpRoll>().iter_mut(world) {
            roll.flourish = Some(FLOURISH_SECONDS);
            roll.settled = false;
        }
        golden.run_system(roll_round_progress);
        golden.run_system(crate::ui::widgets::progress::fill_progress_bars);
        // the toasts are not part of the panel
        let world = golden.world_mut();
        let toasts: Vec<Entity> = world
            .query_filtered::<Entity, With<crate::ui::widgets::toast::Toast>>()
            .iter(world)
            .collect();
        for toast in toasts {
            world.entity_mut(toast).insert(Visibility::Hidden);
        }
        golden.wait_for_fonts();
        golden.assert_matches("round_results_progress");
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_season_on_the_results() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden.world_mut().init_resource::<Messages<PlaySound>>();
        golden.world_mut().init_resource::<GameNight>();
        golden.world_mut().init_resource::<RoundSeries>();
        golden
            .world_mut()
            .insert_resource(crate::input::keyboard::default_bindings());
        golden
            .world_mut()
            .insert_resource(RoundResults(Some(with_season())));
        golden.run_system(show_round_results);
        golden.run_system(show_round_progress);
        end_the_roll(golden.world_mut());
        golden.run_system(roll_round_progress);
        // the flourish of the level up settled
        let world = golden.world_mut();
        for mut roll in world.query::<&mut XpRoll>().iter_mut(world) {
            roll.flourish = Some(FLOURISH_SECONDS);
            roll.settled = false;
        }
        golden.run_system(roll_round_progress);
        golden.run_system(crate::ui::widgets::progress::fill_progress_bars);
        let world = golden.world_mut();
        let toasts: Vec<Entity> = world
            .query_filtered::<Entity, With<crate::ui::widgets::toast::Toast>>()
            .iter(world)
            .collect();
        for toast in toasts {
            world.entity_mut(toast).insert(Visibility::Hidden);
        }
        golden.wait_for_fonts();
        golden.assert_matches("round_results_season");
    }

    #[test]
    fn the_featured_mode_doubles_the_experience_and_the_season_climbs_a_tier() {
        let mut app = app();
        app.insert_resource(RoundResults(Some(with_season())));
        app.update();
        let texts = shown(&mut app);
        assert!(
            texts.contains(
                &"Participation +20 · Placement +20 · Win +30 · Featured mode ×2 +70".to_string()
            ),
            "{texts:?}"
        );
        assert!(
            texts.contains(&"Season 1 · Tier 4 / 30".to_string()),
            "{texts:?}"
        );
        let world = app.world_mut();
        let toasts: Vec<String> = world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect();
        assert!(
            toasts.contains(&"Season reward: Stoker".to_string()),
            "{toasts:?}"
        );
        end_the_roll(app.world_mut());
        app.update();
        let texts = shown(&mut app);
        assert!(
            texts.contains(&"Season 1 · Tier 5 / 30".to_string()),
            "{texts:?}"
        );
        let world = app.world_mut();
        let bar = world
            .query_filtered::<&ProgressBar, With<SeasonBar>>()
            .single(world)
            .unwrap();
        // 60 of the 200 of the tier
        assert!((bar.0 - 0.3).abs() < 1e-4, "{}", bar.0);
    }

    #[test]
    fn the_experience_rolls_in_with_a_level_up_a_trophy_and_a_challenge() {
        let mut app = app();
        app.insert_resource(RoundResults(Some(with_progress())));
        app.update();
        let texts = shown(&mut app);
        assert!(texts.contains(&"♦ Level 9".to_string()), "{texts:?}");
        assert!(
            texts.contains(
                &"Participation +20 · Placement +20 · Win +30 · Challenge +60".to_string()
            ),
            "{texts:?}"
        );
        // the toasts, among every text
        let world = app.world_mut();
        let toasts: Vec<String> = world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect();
        assert!(
            toasts.contains(&"Trophy unlocked: Kindled".to_string()),
            "{toasts:?}"
        );
        assert!(
            toasts.contains(&"Challenge done: Win 2 rounds".to_string()),
            "{toasts:?}"
        );
        end_the_roll(app.world_mut());
        app.update();
        let texts = shown(&mut app);
        for line in ["♦ Level 10", "Level up!", "+130 XP", "+22 shards"] {
            assert!(texts.contains(&line.to_string()), "{line}: {texts:?}");
        }
        let level_ups = app
            .world()
            .resource::<Messages<PlaySound>>()
            .iter_current_update_messages()
            .filter(|sound| sound.sound == Sound::LevelUp)
            .count();
        assert_eq!(level_ups, 1);
        let world = app.world_mut();
        let bar = world
            .query_filtered::<&ProgressBar, With<XpBar>>()
            .single(world)
            .unwrap();
        // 30 of the 325 of level 10
        assert!((bar.0 - 30.0 / 325.0).abs() < 1e-4, "{}", bar.0);
    }

    #[test]
    fn the_results_open_change_in_place_and_close() {
        let mut app = app();
        assert!(shown(&mut app).is_empty());
        app.insert_resource(RoundResults(Some(results(None, 0, false))));
        app.update();
        app.update();
        assert_eq!(
            shown(&mut app),
            [
                "Victory! · Collapse",
                "1.",
                "Camille",
                "1:12 survived",
                "2.",
                "Audran",
                "0:58 survived",
                "Shards...",
                "Back to the lobby in 12 s",
                "[G] Play again (0/2)",
                "[L] Back to lobby",
            ]
        );
        // a dialog: the cursor is free while it shows
        let world = app.world_mut();
        let dialog = world
            .query_filtered::<&Visibility, (With<UiDialog>, With<RoundResultsRoot>)>()
            .single(world)
            .unwrap();
        assert_eq!(*dialog, Visibility::Visible);
        let root = world
            .query_filtered::<Entity, With<RoundResultsRoot>>()
            .single(world)
            .unwrap();
        // the shards came, and the player chose to play again: the same panel
        app.insert_resource(RoundResults(Some(results(Some(12), 1, true))));
        app.update();
        app.update();
        let texts = shown(&mut app);
        assert!(texts.contains(&"+12 shards".to_string()), "{texts:?}");
        assert!(
            texts.contains(&"Next round in 12 s".to_string()),
            "{texts:?}"
        );
        assert!(
            texts.contains(&"[G] √ Play again (1/2)".to_string()),
            "{texts:?}"
        );
        let world = app.world_mut();
        let same = world
            .query_filtered::<Entity, With<RoundResultsRoot>>()
            .single(world)
            .unwrap();
        assert_eq!(same, root);
        app.insert_resource(RoundResults(None));
        app.update();
        assert!(shown(&mut app).is_empty());
    }

    #[test]
    fn the_key_of_ready_plays_again_while_play_again_shows_and_not_while_typing() {
        let mut app = app();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(UIMode::Opened)
            .add_systems(Update, play_again_with_the_key);
        let mut cursor = MessageCursor::default();
        let mut press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyG);
            keys.clear();
            keys.press(KeyCode::KeyG);
            app.update();
            let messages = app.world().resource::<Messages<WaitingRoomCommand>>();
            cursor.read(messages).copied().collect::<Vec<_>>()
        };
        // no results
        assert!(press(&mut app).is_empty());
        app.insert_resource(RoundResults(Some(results(None, 0, false))));
        app.update();
        assert_eq!(press(&mut app), [AGAIN_COMMAND]);
        app.insert_resource(UIMode::Typing);
        assert!(press(&mut app).is_empty());
    }

    #[test]
    fn a_click_on_a_button_runs_its_command_and_a_victory_is_heard() {
        let mut app = app();
        app.insert_resource(RoundResults(Some(results(None, 0, false))));
        app.update();
        let victories = app
            .world()
            .resource::<Messages<PlaySound>>()
            .iter_current_update_messages()
            .filter(|sound| sound.sound == Sound::Victory)
            .count();
        assert_eq!(victories, 1);
        let world = app.world_mut();
        let mut buttons: Vec<(Entity, ResultsButton)> = world
            .query::<(Entity, &ResultsButton)>()
            .iter(world)
            .map(|(entity, button)| (entity, *button))
            .collect();
        // a query goes through its archetypes in no set order
        buttons.sort_by_key(|(_, button)| button.0 .0);
        assert_eq!(
            buttons
                .iter()
                .map(|(_, button)| button.0)
                .collect::<Vec<_>>(),
            [AGAIN_COMMAND, LOBBY_COMMAND]
        );
        let mut cursor = MessageCursor::default();
        for (entity, button) in buttons {
            app.world_mut().trigger(Activate { entity });
            let messages = app.world().resource::<Messages<WaitingRoomCommand>>();
            assert_eq!(
                cursor.read(messages).copied().collect::<Vec<_>>(),
                [button.0]
            );
        }
    }

    #[test]
    fn in_a_game_night_there_is_no_play_again_and_its_standings_take_the_place_of_the_results() {
        use crate::ui::menus::game_night::tests::night;
        use shared::messages::GameNightStage;
        let mut app = app();
        app.insert_resource(GameNight(Some(night(GameNightStage::Playing, None, 0))));
        app.insert_resource(RoundResults(Some(results(Some(12), 0, false))));
        app.update();
        app.update();
        let texts = shown(&mut app);
        assert!(
            texts.contains(&"[L] Back to lobby".to_string()),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("Play again")),
            "{texts:?}"
        );
        // the standings show: the results close, and stay closed after them
        app.insert_resource(GameNight(Some(night(GameNightStage::Vote, None, 25))));
        app.update();
        assert!(shown(&mut app).is_empty());
        app.insert_resource(GameNight(Some(night(GameNightStage::Playing, None, 0))));
        app.insert_resource(RoundResults(Some(results(Some(12), 0, false))));
        app.update();
        assert!(shown(&mut app).is_empty());
        // the results of the next round show again
        app.insert_resource(RoundResults(None));
        app.update();
        app.insert_resource(RoundResults(Some(results(Some(12), 0, false))));
        app.update();
        app.update();
        assert!(!shown(&mut app).is_empty());
    }

    /// The last results of a best of 3 taken 2-1.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_results_of_a_series() {
        use crate::ui::hud::round_hud::tests::series;
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden.world_mut().init_resource::<Messages<PlaySound>>();
        golden.world_mut().init_resource::<GameNight>();
        golden
            .world_mut()
            .insert_resource(crate::input::keyboard::default_bindings());
        // Camille, first of these results, takes it 2-1
        let mut over = series(true);
        over.round = 3;
        over.sides[0].you = false;
        over.sides[1].wins = 2;
        over.sides[1].you = true;
        over.sides[1].won = true;
        golden.world_mut().insert_resource(RoundSeries(Some(over)));
        golden
            .world_mut()
            .insert_resource(RoundResults(Some(results(Some(12), 1, false))));
        golden.run_system(show_round_results);
        golden.wait_for_fonts();
        golden.assert_matches("round_results_series");
    }

    #[test]
    fn between_two_rounds_of_a_series_the_next_one_comes_by_itself() {
        use crate::ui::hud::round_hud::tests::series;
        let mut app = app();
        app.insert_resource(RoundSeries(Some(series(false))));
        app.insert_resource(RoundResults(Some(results(Some(12), 0, false))));
        app.update();
        let texts = shown(&mut app);
        assert!(
            texts.contains(&"Best of 3 · game 2".to_string()),
            "{texts:?}"
        );
        assert!(texts.contains(&"Game 3 in 12 s".to_string()), "{texts:?}");
        assert!(!texts.iter().any(|text| text.contains("Play again")));
        assert!(texts.contains(&"[L] Back to lobby".to_string()));
        // the other side left: the series is over, and the results tell it with Play again
        let mut over = series(true);
        over.sides[0].won = true;
        app.insert_resource(RoundSeries(Some(over)));
        app.update();
        let texts = shown(&mut app);
        assert!(
            texts.contains(&"Best of 3 · Audran takes the series".to_string()),
            "{texts:?}"
        );
        assert!(
            texts.contains(&"[G] Play again (0/2)".to_string()),
            "{texts:?}"
        );
        assert!(texts.contains(&"Back to the lobby in 12 s".to_string()));
        // as the next second comes, the same panel
        let roots = |app: &mut App| {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<RoundResultsRoot>>()
                .iter(world)
                .collect::<Vec<_>>()
        };
        let root = roots(&mut app);
        let mut view = results(Some(12), 0, false);
        view.seconds = 11;
        app.insert_resource(RoundResults(Some(view)));
        app.update();
        assert_eq!(roots(&mut app), root);
    }

    #[test]
    fn a_draw_and_a_defeat_read_as_such() {
        assert_eq!(verdict(RoundVerdict::Draw).0, "Draw");
        assert_eq!(verdict(RoundVerdict::Defeat).0, "Defeat");
        assert_eq!(verdict(RoundVerdict::Over).0, "Game over");
    }
}
