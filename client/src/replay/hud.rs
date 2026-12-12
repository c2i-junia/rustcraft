//! The panel of a replay, at the top of the screen while it plays: what it is, its pass, the
//! players it shows with their health in hearts at the moment shown, who saw enough of it, and
//! its buttons: the view (behind the player followed or through its eyes, also
//! `GameAction::ToggleViewMode`), the next player (`SpectateNext`), I saw enough (`ToggleReady`,
//! the command `/replayed`) and Save (`file`).
//!
//! The panel is a dialog: the cursor is free while it shows, and the game's keys are not the
//! player's. The chat opens over it (`ChatOpensOver`), and its keys are letters while the chat
//! has the focus.

use bevy::prelude::*;
use bevy::ui_widgets::{observe, Activate};
use shared::messages::PlayerId;
use shared::players::game_mode::MAX_HEALTH;
use shared::players::Player;

use super::{Eyes, ReplaySent, Replays};
use crate::i18n::{tr, tr_lang, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::chat::ChatOpensOver;
use crate::ui::hud::health::{HEART_CONTAINER_PATH, HEART_FULL_PATH, HEART_HALF_PATH};
use crate::ui::hud::waiting_room::{with_key, WaitingRoomCommand};
use crate::ui::hud::{UIMode, UiDialog};
use crate::ui::theme;
use crate::ui::widgets::button::{small_button, ButtonVariant};

/// The command of the vote of a replay (`minigame-kit`, `REPLAYED`).
pub const REPLAYED_COMMAND: WaitingRoomCommand = WaitingRoomCommand("replayed");

/// The side of a heart, in pixels.
const HEART: f32 = 14.0;

/// The root of the panel, while a replay plays.
#[derive(Component)]
pub struct ReplayPanel;

/// A button of the panel.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayButton {
    View,
    Next,
    Seen,
    Save,
    /// Leaves a saved replay watched from the menu.
    Leave,
}

/// What the panel shows, which it is drawn again for when it changed.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PanelView {
    caption: String,
    pass: u32,
    passes: u8,
    votes: (u32, u32, bool),
    eyes: Eyes,
    /// Each player shown: its name, its health, and whether the camera follows it.
    players: Vec<(String, u32, bool)>,
    saved: bool,
    /// A saved replay watched from the menu: no vote, no save, a way out.
    offline: bool,
}

/// What the replay that plays shows on its panel now.
fn panel_view(
    replays: &Replays,
    players: &Query<&Player, Without<CurrentPlayerMarker>>,
    offline: bool,
) -> Option<PanelView> {
    let playing = replays.playing.as_ref()?;
    let shown: Vec<PlayerId> = players.iter().map(|player| player.id).collect();
    let followed = playing.followed(&shown);
    let current = followed
        .get(playing.follow % followed.len().max(1))
        .copied();
    let rows = followed
        .iter()
        .filter_map(|&id| players.iter().find(|player| player.id == id))
        .map(|player| {
            let health = if player.death_cause.is_some() {
                0
            } else {
                player.health
            };
            (player.name.clone(), health, Some(player.id) == current)
        })
        .collect();
    Some(PanelView {
        caption: tr_lang(&playing.view.caption),
        pass: playing.pass % u32::from(playing.view.passes.max(1)) + 1,
        // a replay watched from the menu plays until it is left
        passes: if offline { 0 } else { playing.view.passes },
        votes: (playing.view.votes, playing.view.voters, playing.view.voted),
        eyes: playing.eyes,
        players: rows,
        saved: playing.saved.is_some(),
        offline,
    })
}

/// Draws the panel again when what it shows changed, and takes it away once the replay ended.
#[allow(clippy::too_many_arguments)]
pub fn draw_the_panel(
    mut commands: Commands,
    replays: Res<Replays>,
    players: Query<&Player, Without<CurrentPlayerMarker>>,
    roots: Query<Entity, With<ReplayPanel>>,
    mut drawn: Local<Option<PanelView>>,
    assets: Res<AssetServer>,
    key_map: Res<KeyMap>,
    watching: Option<Res<super::offline::Watching>>,
) {
    let view = panel_view(&replays, &players, watching.is_some());
    if view == *drawn && (view.is_none() || !roots.is_empty()) {
        return;
    }
    drawn.clone_from(&view);
    for root in &roots {
        commands.entity(root).despawn();
    }
    let Some(view) = view else {
        return;
    };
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
    let root = commands
        .spawn((
            ReplayPanel,
            UiDialog,
            ChatOpensOver,
            Visibility::Visible,
            Name::new("Replay"),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                top: px(theme::space_xl() * 2.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(theme::space_m()), px(theme::space_s())),
                row_gap: px(theme::space_xs()),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.8)),
            ChildOf(root),
        ))
        .id();
    let pass = if view.passes == 0 {
        String::new()
    } else {
        trf(
            "replay.pass",
            &[
                ("pass", &view.pass.to_string()),
                ("passes", &view.passes.to_string()),
            ],
        )
    };
    let title = if view.caption.is_empty() {
        tr("replay.title").to_string()
    } else {
        view.caption.clone()
    };
    commands.spawn((
        text(
            &if pass.is_empty() {
                title
            } else {
                format!("{title} · {pass}")
            },
            theme::font_m(),
            theme::text(),
        ),
        ChildOf(panel),
    ));
    // the players and their hearts, at the moment shown
    for (name, health, followed) in &view.players {
        let row = commands
            .spawn((
                Node {
                    column_gap: px(theme::space_s()),
                    align_items: AlignItems::Center,
                    ..default()
                },
                ChildOf(panel),
            ))
            .id();
        let color = if *followed {
            theme::accent()
        } else {
            theme::muted()
        };
        commands.spawn((
            text(name, theme::font_s(), color),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            Name::new("Replay player"),
            ChildOf(row),
        ));
        let hearts = commands
            .spawn((
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                Name::new("Replay hearts"),
                ChildOf(row),
            ))
            .id();
        for heart in 0..MAX_HEALTH.div_ceil(2) {
            let left = health.saturating_sub(heart * 2);
            let path = match left {
                0 => HEART_CONTAINER_PATH,
                1 => HEART_HALF_PATH,
                _ => HEART_FULL_PATH,
            };
            commands.spawn((
                ImageNode::new(assets.load(path)),
                Node {
                    width: px(HEART),
                    height: px(HEART),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(hearts),
            ));
        }
    }
    let (votes, voters, voted) = view.votes;
    if voters > 0 {
        commands.spawn((
            text(
                &trf(
                    "replay.votes",
                    &[
                        ("votes", &votes.to_string()),
                        ("voters", &voters.to_string()),
                    ],
                ),
                theme::font_s(),
                theme::muted(),
            ),
            ChildOf(panel),
        ));
    }
    let buttons = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    let eyes = match view.eyes {
        Eyes::Behind => "replay.view.behind",
        Eyes::Own => "replay.view.eyes",
    };
    let seen = if voted {
        "replay.unseen"
    } else {
        "replay.seen"
    };
    let save = if view.saved {
        "replay.saved"
    } else {
        "replay.save"
    };
    let mut shown = vec![
        (ReplayButton::View, eyes, Some(GameAction::ToggleViewMode)),
        (
            ReplayButton::Next,
            "replay.next",
            Some(GameAction::SpectateNext),
        ),
    ];
    if voters > 0 {
        shown.push((ReplayButton::Seen, seen, Some(GameAction::ToggleReady)));
    }
    if view.offline {
        shown.push((ReplayButton::Leave, "replay.leave", None));
    } else {
        shown.push((ReplayButton::Save, save, None));
    }
    for (button, label, action) in shown {
        let label = match action {
            Some(action) => with_key(tr(label), action, &key_map),
            None => tr(label).to_string(),
        };
        let variant = if button == ReplayButton::Seen {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Default
        };
        let entity = small_button(&mut commands, &label, variant, &font);
        commands
            .entity(entity)
            .insert((button, observe(press_a_button), ChildOf(buttons)));
    }
}

/// What a button or its key asks of the replay.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplayAsk(pub ReplayButton);

fn press_a_button(
    event: On<Activate>,
    buttons: Query<&ReplayButton>,
    mut asks: MessageWriter<ReplayAsk>,
) {
    if let Ok(&button) = buttons.get(event.entity) {
        asks.write(ReplayAsk(button));
    }
}

/// The keys of the panel.
pub fn replay_keys(
    replays: Res<Replays>,
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    mut asks: MessageWriter<ReplayAsk>,
) {
    // a letter typed in the chat is not a key of the panel
    if !replays.plays() || *ui_mode == UIMode::Typing {
        return;
    }
    for (action, button) in [
        (GameAction::ToggleViewMode, ReplayButton::View),
        (GameAction::SpectateNext, ReplayButton::Next),
        (GameAction::ToggleReady, ReplayButton::Seen),
    ] {
        if is_action_just_pressed(action, &keys, &key_map) {
            asks.write(ReplayAsk(button));
        }
    }
}

/// Does what was asked: turns the view, follows the next player, votes, saves.
pub fn answer_the_asks(
    mut asks: MessageReader<ReplayAsk>,
    mut replays: ResMut<Replays>,
    sent: Res<ReplaySent>,
    mut votes: MessageWriter<WaitingRoomCommand>,
    paths: Option<Res<shared::GameFolderPaths>>,
    map: Res<crate::world::ClientWorldMap>,
    mut commands: Commands,
) {
    for ask in asks.read() {
        let Some(playing) = replays.playing.as_mut() else {
            continue;
        };
        match ask.0 {
            ReplayButton::View => {
                playing.eyes = match playing.eyes {
                    Eyes::Behind => Eyes::Own,
                    Eyes::Own => Eyes::Behind,
                };
            }
            ReplayButton::Next => playing.follow = playing.follow.wrapping_add(1),
            ReplayButton::Seen => {
                // a replay watched alone, from the menu, has no one to tell
                if sent.0.is_some() && playing.view.voters > 0 {
                    votes.write(REPLAYED_COMMAND);
                }
            }
            ReplayButton::Save => {
                if playing.saved.is_some() {
                    continue;
                }
                let Some(paths) = paths.as_deref() else {
                    continue;
                };
                match super::file::save(playing, &map.blocks, &paths.game_folder_path) {
                    Ok(path) => {
                        info!("Saved the replay to {}", path.display());
                        playing.saved = Some(path);
                    }
                    Err(why) => warn!("The replay could not be saved: {why}"),
                }
            }
            ReplayButton::Leave => commands.trigger(crate::network::leave::LeaveGame),
        }
    }
}
