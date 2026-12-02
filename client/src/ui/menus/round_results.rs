//! The results of a round of a mini-game of the official network
//! (`ServerToClientMessage::RoundResults`), in the middle of the screen with the cursor free: the
//! verdict and the game, the players in their order with their score, the shards (the coins of
//! the network) the hub credited, how long before the next step, and two buttons, Play again
//! (`/again`, with how many chose it) and Back to lobby (`/lobby`). The panel is built once; the
//! countdown, the shards and the count of Play again change in place, so that the keyboard's
//! focus stays where it is.
//!
//! In a Game Night, the next game comes from the night: there is no Play again, and the
//! standings of the night (`game_night`) take the place of the results once they show, for the
//! rest of the round.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabGroup, AutoFocus, InputFocus},
    prelude::*,
    ui_widgets::{observe, Activate},
};
use shared::messages::{RoundResultsView, RoundVerdict};

use crate::audio::{PlaySound, Sound};
use crate::i18n::{tr, trf};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::round_hud::rgb;
use crate::ui::hud::round_intro::{FROST, GOLD};
use crate::ui::hud::waiting_room::{WaitingRoomCommand, LOBBY_COMMAND};
use crate::ui::hud::UiDialog;
use crate::ui::menus::game_night::GameNight;
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::focus::{keep_focus_inside, ArrowNav};

/// `/again`: the player chooses to play again, or no longer does.
pub const AGAIN_COMMAND: WaitingRoomCommand = WaitingRoomCommand("again");

/// The mark of a choice made: a character of the pixel font.
const CHOSEN_MARK: &str = "√";
/// The width of the panel.
const PANEL_WIDTH: f32 = 520.0;
/// The side of the square of a player's colour.
const SWATCH: f32 = 12.0;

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

/// How long before the next round, for a player who chose to play again, or the lobby.
pub fn next_line(results: &RoundResultsView) -> String {
    let key = if results.chosen {
        "minigame.next_in"
    } else {
        "minigame.lobby_in"
    };
    trf(key, &[("seconds", &results.seconds)])
}

/// The label of Play again, with how many chose it, marked once the player did.
pub fn again_label(results: &RoundResultsView) -> String {
    let label = trf(
        "minigame.again",
        &[("again", &results.again), ("players", &results.players)],
    );
    if results.chosen {
        format!("{CHOSEN_MARK} {label}")
    } else {
        label
    }
}

/// Opens the results when the server sends them, changes what changes in place, and closes them
/// when it takes them away, or once the standings of a Game Night took their place. A victory is
/// heard.
#[allow(clippy::too_many_arguments)]
pub fn show_round_results(
    results: Res<RoundResults>,
    night: Res<GameNight>,
    mut replaced: Local<bool>,
    roots: Query<Entity, With<RoundResultsRoot>>,
    mut shards: Query<&mut Text, (With<ShardsText>, Without<NextText>)>,
    mut next: Query<&mut Text, (With<NextText>, Without<ShardsText>)>,
    buttons: Query<(Entity, &ResultsButton)>,
    assets: Res<AssetServer>,
    mut focus: ResMut<InputFocus>,
    mut sounds: MessageWriter<PlaySound>,
    mut commands: Commands,
) {
    if !results.is_changed() && !night.is_changed() {
        return;
    }
    if results.0.is_none() {
        *replaced = false;
    } else if night.shows_standings() {
        *replaced = true;
    }
    let shown = results.0.as_ref().filter(|_| !*replaced);
    match (shown, roots.single()) {
        (Some(view), Err(_)) => {
            spawn_round_results(&mut commands, &assets, view, night.0.is_some());
            if view.verdict == RoundVerdict::Victory {
                sounds.write(PlaySound::here(Sound::Victory));
            }
        }
        (Some(view), Ok(_)) => {
            for mut text in &mut shards {
                text.0 = shards_line(view);
            }
            for mut text in &mut next {
                text.0 = next_line(view);
            }
            for (entity, button) in &buttons {
                if *button == ResultsButton(AGAIN_COMMAND) {
                    commands.entity(entity).queue(set_label(&again_label(view)));
                }
            }
        }
        (None, Ok(root)) => {
            commands.entity(root).despawn();
            focus.clear();
        }
        (None, Err(_)) => {}
    }
}

/// The results, without Play again `in_night`.
fn spawn_round_results(
    commands: &mut Commands,
    assets: &AssetServer,
    view: &RoundResultsView,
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
        text(&next_line(view), theme::font_s(), theme::muted()),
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
        button(
            tr("waiting_room.lobby"),
            ButtonVariant::Default,
            font.clone(),
        ),
        ResultsButton(LOBBY_COMMAND),
        observe(act_on_results_button),
        ChildOf(actions),
    );
    if in_night {
        let lobby = commands.spawn((lobby, AutoFocus)).id();
        keep_focus_inside(commands, root, Some(lobby));
        return;
    }
    let again = commands
        .spawn((
            button(&again_label(view), ButtonVariant::Primary, font),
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
mod tests {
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
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<RoundResults>()
            .init_resource::<GameNight>()
            .init_resource::<InputFocus>()
            .add_message::<PlaySound>()
            .add_message::<WaitingRoomCommand>()
            .add_systems(Update, show_round_results);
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
        golden
            .world_mut()
            .insert_resource(RoundResults(Some(results(Some(12), 1, false))));
        golden.run_system(show_round_results);
        golden.wait_for_fonts();
        golden.assert_matches("round_results");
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
                "Play again (0/2)",
                "Back to lobby",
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
            texts.contains(&"√ Play again (1/2)".to_string()),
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
        let buttons: Vec<(Entity, ResultsButton)> = world
            .query::<(Entity, &ResultsButton)>()
            .iter(world)
            .map(|(entity, button)| (entity, *button))
            .collect();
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
        assert!(texts.contains(&"Back to lobby".to_string()), "{texts:?}");
        assert!(
            !texts.iter().any(|text| text.starts_with("Play again")),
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

    #[test]
    fn a_draw_and_a_defeat_read_as_such() {
        assert_eq!(verdict(RoundVerdict::Draw).0, "Draw");
        assert_eq!(verdict(RoundVerdict::Defeat).0, "Defeat");
        assert_eq!(verdict(RoundVerdict::Over).0, "Game over");
    }
}
