//! The death screen, over the game while the local player is dead, once its killcam played
//! (`player::killcam`): what killed it, Respawn, and the way out of the game that the pause
//! menu has, which cannot open over it. The server
//! decides: the screen goes once the player it sends is alive again. Respawn takes the key of
//! `GameAction::ToggleReady` (G by default, the main button of the screens of the game), and on a
//! server the way out that of `GameAction::BackToLobby` (L), each written on its button; not
//! while the chat has the focus.

use accesskit::Role;
use bevy::{
    a11y::AccessibilityNode,
    input_focus::{tab_navigation::TabGroup, AutoFocus, InputFocus},
    prelude::*,
    ui::InteractionDisabled,
    ui_widgets::{observe, Activate},
};
use bevy_renet::RenetClient;
use shared::messages::ClientToServerMessage;
use shared::players::{game_mode::DeathCause, Player};

use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::input::touch::{shown_keys, ActiveInput};
use crate::network::session::SessionOrigin;
use crate::network::SendGameMessageExtension;
use crate::player::killcam::Killcam;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::waiting_room::with_key;
use crate::ui::hud::{InventoryRoot, UIMode, UiDialog};
use crate::ui::menus::pause::{act_on_pause_button, pause_buttons, PauseButton};
use crate::ui::theme;
use crate::ui::widgets::button::{button, set_label, ButtonVariant};
use crate::ui::widgets::focus::{keep_focus_inside, release_focus, ArrowNav};

pub const DEATH_TITLE: &str = "death.title";
pub const RESPAWN: &str = "death.respawn";
/// The label of Respawn once clicked, until the server brings the player back.
pub const RESPAWNING: &str = "death.respawning";

/// The width of the buttons of the death screen.
const BUTTON_WIDTH: f32 = 320.0;

/// The root of the death screen.
#[derive(Component)]
pub struct DeathScreen;

/// The Respawn button.
#[derive(Component)]
pub struct RespawnButton;

/// The button that leaves the game, from the pause menu.
#[derive(Component)]
pub struct LeaveButton;

pub fn death_plugin(app: &mut App) {
    app.add_systems(
        Update,
        (show_death_screen, death_keys)
            .chain()
            .after(GameSet::Reconciliation)
            .run_if(in_state(GameState::Game)),
    );
}

/// The keys of the buttons of the death screen press them, unless the chat has the focus.
fn death_keys(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    respawn: Query<Entity, With<RespawnButton>>,
    leave: Query<Entity, (With<LeaveButton>, With<PauseButton>)>,
    mut commands: Commands,
) {
    if *ui_mode == UIMode::Typing {
        return;
    }
    let presses = [
        (GameAction::ToggleReady, respawn.single().ok()),
        (GameAction::BackToLobby, leave.single().ok()),
    ];
    for (action, button) in presses {
        if let Some(entity) = button.filter(|_| is_action_just_pressed(action, &keys, &key_map)) {
            commands.trigger(Activate { entity });
        }
    }
}

/// Opens the death screen when the local player dies, and closes it once it is alive again.
fn show_death_screen(
    player: Query<&Player, With<CurrentPlayerMarker>>,
    everyone: Query<&Player>,
    screens: Query<Entity, With<DeathScreen>>,
    mut inventory: Query<&mut Visibility, With<InventoryRoot>>,
    origin: Option<Res<SessionOrigin>>,
    assets: Res<AssetServer>,
    (key_map, active): (Res<KeyMap>, Option<Res<ActiveInput>>),
    mut focus: ResMut<InputFocus>,
    parents: Query<&ChildOf>,
    killcam: Option<Res<Killcam>>,
    mut commands: Commands,
) {
    let Ok(player) = player.single() else {
        return;
    };
    match (player.is_dead(), screens.single()) {
        // It comes once the killcam played (`player::killcam`)
        (true, Err(_)) if killcam.is_some_and(|killcam| killcam.plays()) => {}
        (true, Err(_)) => {
            if let Ok(mut inventory) = inventory.single_mut() {
                *inventory = Visibility::Hidden;
            }
            let cause = player.death_cause.map(|cause| {
                let shooter = everyone.iter().find(|other| {
                    (cause == DeathCause::Shot(other.id) || cause == DeathCause::Slain(other.id))
                        && other.id != player.id
                });
                crate::i18n::death_message(cause, shooter.map(|shooter| shooter.name.as_str()))
            });
            spawn_death_screen(
                &mut commands,
                &assets,
                // the fingers tap the buttons: no key before their labels
                shown_keys(&key_map, active.as_deref()),
                cause.as_deref(),
                origin.as_deref(),
            );
        }
        (false, Ok(screen)) => {
            release_focus(screen, &mut focus, &parents);
            commands.entity(screen).despawn();
        }
        _ => {}
    }
}

fn spawn_death_screen(
    commands: &mut Commands,
    assets: &AssetServer,
    key_map: &KeyMap,
    cause: Option<&str>,
    origin: Option<&SessionOrigin>,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let root = commands
        .spawn((
            DeathScreen,
            UiDialog,
            AccessibilityNode(accesskit::Node::new(Role::Dialog)),
            AccessibleLabel::new(crate::i18n::tr(DEATH_TITLE)),
            TabGroup::modal(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: px(theme::space_l()),
                ..default()
            },
            BackgroundColor(Color::srgba(0.35, 0.02, 0.0, 0.6)),
            Visibility::Visible,
            // under the pause menu, which a player dying with it open closes first
            GlobalZIndex(4),
            DespawnOnExit(GameState::Game),
        ))
        .id();
    commands.spawn((
        Text::new(crate::i18n::tr(DEATH_TITLE)),
        TextFont {
            font: font.clone().into(),
            font_size: px(theme::font_xl() * 1.5).into(),
            ..default()
        },
        TextColor(theme::text()),
        TextShadow::default(),
        ChildOf(root),
    ));
    if let Some(cause) = cause {
        commands.spawn((
            Text::new(cause),
            TextFont {
                font: font.clone().into(),
                font_size: px(theme::font_l()).into(),
                ..default()
            },
            TextColor(theme::text()),
            TextShadow::default(),
            Node {
                margin: UiRect::bottom(px(theme::space_xl())),
                ..default()
            },
            ChildOf(root),
        ));
    }
    let column = commands
        .spawn((
            ArrowNav,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_s()),
                width: px(BUTTON_WIDTH),
                max_width: percent(90),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    let respawn = commands
        .spawn((
            button(
                &with_key(crate::i18n::tr(RESPAWN), GameAction::ToggleReady, key_map),
                ButtonVariant::Primary,
                font.clone(),
            ),
            RespawnButton,
            AutoFocus,
            observe(respawn_on_click),
            ChildOf(column),
        ))
        .id();
    // the pause menu's way out of a world or a server: "Saving..." while leaving, like there
    // on a server, with the key of Back to lobby; a world is left by a click or Enter only, so
    // that a key pressed by mistake never quits it
    if let Some(&leave) = pause_buttons(origin).iter().find(|action| action.leaves()) {
        let on_a_server = matches!(origin, Some(SessionOrigin::Server { .. }));
        let label = if on_a_server {
            with_key(leave.label(), GameAction::BackToLobby, key_map)
        } else {
            leave.label().to_string()
        };
        let button = commands
            .spawn((
                button(&label, ButtonVariant::Default, font),
                leave,
                observe(act_on_pause_button),
                ChildOf(column),
            ))
            .id();
        if on_a_server {
            commands.entity(button).insert(LeaveButton);
        }
    }
    keep_focus_inside(commands, root, Some(respawn));
}

/// Asks the server to bring the player back, once.
fn respawn_on_click(
    event: On<Activate>,
    mut client: ResMut<RenetClient>,
    disabled: Query<(), With<InteractionDisabled>>,
    mut commands: Commands,
) {
    if disabled.contains(event.entity) {
        return;
    }
    client.send_game_message(ClientToServerMessage::Respawn);
    commands
        .entity(event.entity)
        .queue(set_label(crate::i18n::tr(RESPAWNING)))
        .insert(InteractionDisabled);
}
