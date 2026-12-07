//! The standings of a Game Night (`ServerToClientMessage::GameNight`), between two of its games,
//! in the middle of the screen with the cursor free, in the style of the results of a round,
//! which it takes the place of: the members by points, each in its colour with the points of
//! the last game, then what the stage asks: the vote for the next game (three buttons,
//! `/night vote <n>`, with their votes and the multiplier the game is worth), the finale and its
//! two players, or the winner of the night on its podium. Under them, how long before it goes
//! on, and Ready (`/start`): once every member is, it goes on at once. The keys 1 to 3 vote for
//! the options, the key of `GameAction::ToggleReady` (G by default) says Ready, each button
//! showing its key; never while the chat has the focus.
//!
//! The panel is built again when what it shows changes, but for its countdown, which changes in
//! place. Outside the standings, a night shows nothing here: only Play again leaves the results
//! of a round (`round_results`), since the next game comes from the night.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabGroup, AutoFocus, InputFocus},
    prelude::*,
    ui_widgets::{observe, Activate},
};
use shared::messages::{GameNightStage, GameNightView};

use crate::audio::{PlaySound, Sound};
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::state::GameState;
use crate::state::KeyMap;
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::chat::ChatOpensOver;
use crate::ui::hud::hotbar::hotbar_key_index;
use crate::ui::hud::round_hud::rgb;
use crate::ui::hud::round_intro::GOLD;
use crate::ui::hud::waiting_room::{with_key, WaitingRoomCommand, READY_COMMAND};
use crate::ui::hud::UIMode;
use crate::ui::hud::UiDialog;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::focus::{keep_focus_inside, release_focus, ArrowNav};

/// The votes for the options of a vote, by their number.
pub const VOTE_COMMANDS: [WaitingRoomCommand; 3] = [
    WaitingRoomCommand("night vote 1"),
    WaitingRoomCommand("night vote 2"),
    WaitingRoomCommand("night vote 3"),
];

/// The mark of a choice made: a character of the pixel font.
const CHOSEN_MARK: &str = "√";
/// The crown before the name of the winner: a glyph of the accents font.
pub const CROWN: &str = "\u{265B}";
/// The width of the panel.
const PANEL_WIDTH: f32 = 660.0;
/// The side of the square of a player's colour.
const SWATCH: f32 = 12.0;

/// The night the server sent last; `None` once its group plays none.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct GameNight(pub Option<GameNightView>);

impl GameNight {
    /// Whether the standings show now.
    pub fn shows_standings(&self) -> bool {
        self.0.as_ref().is_some_and(|night| {
            matches!(
                night.stage,
                GameNightStage::Vote | GameNightStage::Finale | GameNightStage::Podium
            )
        })
    }
}

/// The root of the standings.
#[derive(Component)]
pub struct GameNightRoot;

/// The text of the countdown, which changes in place.
#[derive(Component)]
pub struct GameNightCountdown;

/// A button of the standings and the command it sends.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct GameNightButton(pub WaitingRoomCommand);

/// The standings drawn last, the countdown aside: they are built again when it changes.
#[derive(Default)]
pub struct Drawn(Option<GameNightView>);

/// Forgets the night of an earlier session.
pub fn forget_game_night(mut night: ResMut<GameNight>) {
    night.0 = None;
}

/// A multiplier as it reads, `×1.5`, from its hundredths.
pub fn times(multiplier: u32) -> String {
    tr(&format!("game_night.x{multiplier}")).to_string()
}

/// The title of the standings.
pub fn title(night: &GameNightView) -> String {
    match night.stage {
        GameNightStage::Finale => tr("game_night.panel.finale").to_string(),
        GameNightStage::Podium => tr("game_night.panel.podium").to_string(),
        _ => trf(
            "game_night.panel.after",
            &[("game", &night.game), ("games", &night.games)],
        ),
    }
}

/// How long before the standings go on.
pub fn countdown(night: &GameNightView) -> String {
    let key = match night.stage {
        GameNightStage::Finale => "game_night.panel.finale_in",
        GameNightStage::Podium => "game_night.panel.end_in",
        _ => "game_night.panel.next_in",
    };
    trf(key, &[("seconds", &night.seconds)])
}

/// The label of the option `at` of the vote, after its key, with its votes, marked when it is the
/// player's ("[2] √ The Wall (1)").
pub fn option_label(night: &GameNightView, at: usize) -> String {
    let Some(option) = night.options.get(at) else {
        return String::new();
    };
    let label = trf(
        "game_night.panel.option",
        &[("game", &tr(&option.game)), ("votes", &option.votes)],
    );
    let key = at + 1;
    if night.vote == Some(at as u8 + 1) {
        format!("[{key}] {CHOSEN_MARK} {label}")
    } else {
        format!("[{key}] {label}")
    }
}

/// The keys 1 to 3 vote for the options of the vote, the key of `GameAction::ToggleReady` says
/// Ready, while the standings show and the chat has not the focus.
pub fn game_night_keys(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    night: Res<GameNight>,
    roots: Query<(), With<GameNightRoot>>,
    mut commands: MessageWriter<WaitingRoomCommand>,
) {
    let Some(view) = night.0.as_ref().filter(|_| night.shows_standings()) else {
        return;
    };
    if roots.is_empty() || *ui_mode == UIMode::Typing {
        return;
    }
    if view.stage == GameNightStage::Vote {
        if let Some(index) = hotbar_key_index(&keys) {
            if let Some(&vote) = VOTE_COMMANDS
                .get(index as usize)
                .filter(|_| (index as usize) < view.options.len())
            {
                commands.write(vote);
            }
        }
    }
    if is_action_just_pressed(GameAction::ToggleReady, &keys, &key_map) {
        commands.write(READY_COMMAND);
    }
}

/// The night without its countdown: what rebuilds the panel when it changes.
fn without_countdown(night: &GameNightView) -> GameNightView {
    GameNightView {
        seconds: 0,
        ..night.clone()
    }
}

/// Opens the standings when they show, builds them again when they change, changes their
/// countdown in place, and closes them. The podium of a night is heard, for everyone.
#[allow(clippy::too_many_arguments)]
pub fn show_game_night(
    night: Res<GameNight>,
    roots: Query<Entity, With<GameNightRoot>>,
    mut countdowns: Query<&mut Text, With<GameNightCountdown>>,
    assets: Res<AssetServer>,
    key_map: Res<KeyMap>,
    mut focus: ResMut<InputFocus>,
    parents: Query<&ChildOf>,
    mut sounds: MessageWriter<PlaySound>,
    mut drawn: Local<Drawn>,
    mut commands: Commands,
) {
    if !night.is_changed() {
        return;
    }
    let shown = night.0.as_ref().filter(|_| night.shows_standings());
    let Some(view) = shown else {
        drawn.0 = None;
        for root in &roots {
            release_focus(root, &mut focus, &parents);
            commands.entity(root).despawn();
        }
        return;
    };
    let same = drawn.0.as_ref() == Some(&without_countdown(view));
    if same && !roots.is_empty() {
        for mut text in &mut countdowns {
            text.0 = countdown(view);
        }
        return;
    }
    if view.stage == GameNightStage::Podium
        && drawn
            .0
            .as_ref()
            .is_none_or(|before| before.stage != GameNightStage::Podium)
    {
        sounds.write(PlaySound::here(Sound::Victory));
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    drawn.0 = Some(without_countdown(view));
    spawn_game_night(&mut commands, &assets, &key_map, view);
}

fn spawn_game_night(
    commands: &mut Commands,
    assets: &AssetServer,
    key_map: &KeyMap,
    view: &GameNightView,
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
    let heading = title(view);
    let root = commands
        .spawn((
            GameNightRoot,
            ChatOpensOver,
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(heading.clone()),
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
            // over the results of the round it takes the place of, under the death screen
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
            &format!("{} · {heading}", tr("game_night.name")),
            theme::font_xl(),
            GOLD,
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
    for (at, row) in view.rows.iter().enumerate() {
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
            text(&format!("{}.", at + 1), theme::font_m(), theme::muted()),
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
        let winner = view.winner.as_deref() == Some(row.name.as_str());
        let (name, name_color) = if winner {
            (format!("{CROWN} {}", row.name), GOLD)
        } else if row.you {
            (row.name.clone(), theme::text())
        } else {
            (row.name.clone(), theme::muted())
        };
        commands.spawn((
            text(&name, theme::font_m(), name_color),
            Node {
                flex_grow: 1.0,
                ..default()
            },
            ChildOf(line),
        ));
        if row.gained > 0 && view.stage != GameNightStage::Podium {
            commands.spawn((
                text(
                    &trf("game_night.panel.gained", &[("points", &row.gained)]),
                    theme::font_s(),
                    GOLD,
                ),
                ChildOf(line),
            ));
        }
        commands.spawn((
            text(
                &trf("game_night.panel.points", &[("points", &row.points)]),
                theme::font_m(),
                rgb(row.color),
            ),
            ChildOf(line),
        ));
    }
    match view.stage {
        GameNightStage::Vote => {
            commands.spawn((
                text(
                    &trf(
                        "game_night.panel.vote",
                        &[
                            ("game", &(view.game + 1)),
                            ("times", &times(view.multiplier)),
                        ],
                    ),
                    theme::font_m(),
                    theme::text(),
                ),
                ChildOf(panel),
            ));
        }
        GameNightStage::Finale => {
            let finalist = |at: usize| view.finalists.get(at).cloned().unwrap_or_default();
            commands.spawn((
                text(
                    &trf(
                        "game_night.panel.finale_line",
                        &[
                            ("game", &tr(&view.finale)),
                            ("first", &finalist(0)),
                            ("second", &finalist(1)),
                        ],
                    ),
                    theme::font_m(),
                    theme::text(),
                ),
                ChildOf(panel),
            ));
        }
        _ => {
            if let Some(winner) = &view.winner {
                commands.spawn((
                    text(
                        &trf("game_night.panel.winner", &[("name", winner)]),
                        theme::font_l(),
                        GOLD,
                    ),
                    ChildOf(panel),
                ));
            }
        }
    }
    // the options of the vote, side by side, then the countdown and Ready
    let mut first = None;
    if view.stage == GameNightStage::Vote {
        let options = commands
            .spawn((
                ArrowNav,
                Node {
                    column_gap: px(theme::space_s()),
                    ..default()
                },
                ChildOf(panel),
            ))
            .id();
        for (at, command) in VOTE_COMMANDS.iter().enumerate().take(view.options.len()) {
            let variant = if view.vote == Some(at as u8 + 1) {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Default
            };
            let option = commands
                .spawn((
                    button(&option_label(view, at), variant, font.clone()),
                    GameNightButton(*command),
                    observe(act_on_night_button),
                    ChildOf(options),
                ))
                .id();
            commands
                .entity(option)
                .entry::<Node>()
                .and_modify(|mut node| {
                    node.flex_grow = 1.0;
                    node.flex_basis = px(0.0);
                });
            first.get_or_insert(option);
        }
    }
    let footer = commands
        .spawn((
            ArrowNav,
            Node {
                column_gap: px(theme::space_s()),
                align_items: AlignItems::Center,
                margin: UiRect::top(px(theme::space_s())),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    commands.spawn((
        text(&countdown(view), theme::font_s(), theme::muted()),
        GameNightCountdown,
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(footer),
    ));
    let ready_label = if view.ready {
        format!("{CHOSEN_MARK} {}", tr("game_night.panel.ready"))
    } else {
        tr("game_night.panel.ready").to_string()
    };
    let ready_label = with_key(&ready_label, GameAction::ToggleReady, key_map);
    let ready = commands
        .spawn((
            button(&ready_label, ButtonVariant::Primary, font),
            GameNightButton(READY_COMMAND),
            observe(act_on_night_button),
            ChildOf(footer),
        ))
        .id();
    let focused = first.unwrap_or(ready);
    commands.entity(focused).insert(AutoFocus);
    keep_focus_inside(commands, root, Some(focused));
}

fn act_on_night_button(
    event: On<Activate>,
    buttons: Query<&GameNightButton>,
    mut commands: MessageWriter<WaitingRoomCommand>,
) {
    if let Ok(button) = buttons.get(event.entity) {
        commands.write(button.0);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use bevy::ecs::message::MessageCursor;
    use shared::messages::{GameNightOption, GameNightRow};

    use super::*;

    pub(crate) fn night(stage: GameNightStage, vote: Option<u8>, seconds: u32) -> GameNightView {
        let row = |name: &str, points, gained, color, you| GameNightRow {
            name: name.to_string(),
            points,
            gained,
            color,
            you,
        };
        let option = |game: &str, votes| GameNightOption {
            game: game.to_string(),
            votes,
        };
        GameNightView {
            stage,
            game: 2,
            games: 5,
            multiplier: 150,
            rows: vec![
                row("Camille", 250, 100, 0x5FE1FF, true),
                row("Audran", 200, 50, 0xFF6A1A, false),
            ],
            options: if stage == GameNightStage::Vote {
                vec![
                    option("replica.name", 0),
                    option("wall.name", 1),
                    option("floor.name", 0),
                ]
            } else {
                Vec::new()
            },
            vote,
            ready: false,
            players: 2,
            seconds,
            finale: if stage == GameNightStage::Finale {
                "floor.name".to_string()
            } else {
                String::new()
            },
            finalists: if stage == GameNightStage::Finale {
                vec!["Camille".to_string(), "Audran".to_string()]
            } else {
                Vec::new()
            },
            winner: (stage == GameNightStage::Podium).then(|| "Camille".to_string()),
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<GameNight>()
            .init_resource::<InputFocus>()
            .insert_resource(crate::input::keyboard::default_bindings())
            .add_message::<PlaySound>()
            .add_message::<WaitingRoomCommand>()
            .add_systems(Update, show_game_night);
        crate::i18n::on_the_test_thread(&mut app);
        app.update();
        app
    }

    fn shown(app: &mut App) -> Vec<String> {
        crate::ui::hud::texts_under::<GameNightRoot>(app.world_mut())
    }

    fn root(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<GameNightRoot>>()
            .single(world)
            .unwrap()
    }

    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_standings_and_the_vote() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden.world_mut().init_resource::<InputFocus>();
        golden.world_mut().init_resource::<Messages<PlaySound>>();
        golden
            .world_mut()
            .insert_resource(crate::input::keyboard::default_bindings());
        golden.world_mut().insert_resource(GameNight(Some(night(
            GameNightStage::Vote,
            Some(2),
            18,
        ))));
        golden.run_system(show_game_night);
        golden.wait_for_fonts();
        golden.assert_matches("game_night");
    }

    #[test]
    fn the_vote_shows_the_standings_the_options_and_the_countdown_in_place() {
        let mut app = app();
        // a game being played shows nothing here
        app.insert_resource(GameNight(Some(night(GameNightStage::Playing, None, 0))));
        app.update();
        assert!(shown(&mut app).is_empty());
        app.insert_resource(GameNight(Some(night(GameNightStage::Vote, None, 25))));
        app.update();
        app.update();
        assert_eq!(
            shown(&mut app),
            [
                "Game Night · after game 2 of 5",
                "1.",
                "Camille",
                "+100",
                "250 pts",
                "2.",
                "Audran",
                "+50",
                "200 pts",
                "Vote for game 3, worth ×1.5",
                "[1] Replica (0)",
                "[2] The Wall (1)",
                "[3] Collapse (0)",
                "Next game in 25 s",
                "[G] Ready",
            ]
        );
        let before = root(&mut app);
        // the countdown changes in place
        app.insert_resource(GameNight(Some(night(GameNightStage::Vote, None, 24))));
        app.update();
        assert!(shown(&mut app).contains(&"Next game in 24 s".to_string()));
        assert_eq!(root(&mut app), before);
        // a vote builds it again, the player's marked
        app.insert_resource(GameNight(Some(night(GameNightStage::Vote, Some(2), 24))));
        app.update();
        app.update();
        assert!(shown(&mut app).contains(&"[2] √ The Wall (1)".to_string()));
        // the next game: it closes
        app.insert_resource(GameNight(Some(night(GameNightStage::Playing, None, 0))));
        app.update();
        assert!(shown(&mut app).is_empty());
    }

    #[test]
    fn the_finale_and_the_podium_name_their_players_and_the_winner_is_heard() {
        let mut app = app();
        app.insert_resource(GameNight(Some(night(GameNightStage::Finale, None, 15))));
        app.update();
        app.update();
        let texts = shown(&mut app);
        assert!(
            texts.contains(&"Game Night · the finale".to_string()),
            "{texts:?}"
        );
        assert!(
            texts.contains(&"Collapse: Camille against Audran".to_string()),
            "{texts:?}"
        );
        assert!(texts.contains(&"Finale in 15 s".to_string()), "{texts:?}");
        app.insert_resource(GameNight(Some(night(GameNightStage::Podium, None, 30))));
        app.update();
        let victories = app
            .world()
            .resource::<Messages<PlaySound>>()
            .iter_current_update_messages()
            .filter(|sound| sound.sound == Sound::Victory)
            .count();
        assert_eq!(victories, 1);
        app.update();
        let texts = shown(&mut app);
        assert!(texts.contains(&format!("{CROWN} Camille")), "{texts:?}");
        assert!(
            texts.contains(&"Camille wins the night and wears its crown for a week!".to_string()),
            "{texts:?}"
        );
    }

    #[test]
    fn a_click_on_an_option_votes_for_it_and_ready_says_so() {
        let mut app = app();
        app.insert_resource(GameNight(Some(night(GameNightStage::Vote, None, 25))));
        app.update();
        let world = app.world_mut();
        let buttons: Vec<(Entity, GameNightButton)> = world
            .query::<(Entity, &GameNightButton)>()
            .iter(world)
            .map(|(entity, button)| (entity, *button))
            .collect();
        let mut commands: Vec<&str> = buttons.iter().map(|(_, button)| button.0 .0).collect();
        commands.sort();
        assert_eq!(
            commands,
            ["night vote 1", "night vote 2", "night vote 3", "start"]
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
}
