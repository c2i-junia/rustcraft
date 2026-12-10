//! The waiting room of a mini-game of the official network, on the right of the screen in place
//! of the side panel (`ServerToClientMessage::WaitingRoom`): the game's name (translated when it
//! is a key of the language files), its players with a mark for those who are ready, how many
//! are, the countdown once it runs, the options of the rules (each a button that gives it its
//! next value, `/option <id>`, also the keys of `ROOM_OPTIONS`, Y, U, I, K and H by default), and two
//! buttons, Ready (`/start`, also the key of `GameAction::ToggleReady`) and Back to lobby
//! (`/lobby`, also the key of `GameAction::BackToLobby`, which works on the results of the round
//! too). Each button shows its key ("[G] Ready"). The keys work during gameplay, never while the
//! chat has the focus; the buttons take a click whenever the cursor is free, and a click on the
//! panel leaves the focus where it is, so that the chat open stays open with its text. The pause
//! menu has Ready and Back to lobby too.

use bevy::input_focus::{tab_navigation::TabIndex, AcquireFocus};
use bevy::prelude::*;
use bevy::ui_widgets::{observe, Activate};
use bevy_renet::RenetClient;
use shared::messages::{ChatMessageRequest, ClientToServerMessage, WaitingRoomView};

use crate::i18n::{tr, trf};
use crate::input::data::{GameAction, ROOM_OPTIONS};
use crate::input::keyboard::is_action_just_pressed;
use crate::input::touch::{shown_keys, ActiveInput};
use crate::network::extensions::SendGameMessageExtension;
use crate::state::{GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::UIMode;
use crate::ui::menus::round_results::RoundResultsRoot;
use crate::ui::menus::settings::controls::key_label;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};

/// How opaque the ground of the panel is, as the side panel's.
const GROUND_ALPHA: f32 = 0.6;

/// The mark of a player who is ready, and of one who is not: characters of the pixel font.
const READY_MARK: &str = "√";
const WAITING_MARK: &str = "•";

/// The waiting room the server sent last; `None` once taken away, as the round starts.
#[derive(Resource, Debug, Default, Clone, PartialEq)]
pub struct WaitingRoom(pub Option<WaitingRoomView>);

/// A command of the waiting room for the server, without its `/`: `start` or `lobby`. Sent as a
/// line of the chat by `send_waiting_room_commands`.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingRoomCommand(pub &'static str);

/// `/start`: the player says it is ready, or no longer is.
pub const READY_COMMAND: WaitingRoomCommand = WaitingRoomCommand("start");
/// `/lobby`: back to the lobby.
pub const LOBBY_COMMAND: WaitingRoomCommand = WaitingRoomCommand("lobby");

/// `/option <id>`: the option of the rules `id` takes its next value, for everyone in the room.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct WaitingRoomOption(pub String);

/// The button of an option of the rules, by its id.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
pub struct WaitingOptionButton(pub String);

/// The column at the right of the screen that holds the panel, spawned with the HUD; its
/// children are drawn again each time the room changes.
#[derive(Component)]
pub struct WaitingRoomRoot;

/// A button of the panel, and the command it runs.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct WaitingRoomButton(pub WaitingRoomCommand);

/// Forgets the room of an earlier session.
pub fn forget_waiting_room(mut room: ResMut<WaitingRoom>) {
    room.0 = None;
}

/// Whether the player waits in the room of a mini-game.
pub fn in_waiting_room(room: Res<WaitingRoom>) -> bool {
    room.0.is_some()
}

/// The label of the Ready button: Ready, or Not ready to take it back, after the key that
/// does it too ("[G] Ready").
pub fn ready_label(ready: bool, key_map: &KeyMap) -> String {
    let label = if ready {
        tr("waiting_room.unready")
    } else {
        tr("waiting_room.ready")
    };
    with_key(label, GameAction::ToggleReady, key_map)
}

/// The label of the Back to lobby button, after the key that does it too ("[L] Back to lobby").
pub fn lobby_label(key_map: &KeyMap) -> String {
    with_key(tr("waiting_room.lobby"), GameAction::BackToLobby, key_map)
}

/// `label` after the first key of `action`, when it has one.
pub fn with_key(label: &str, action: GameAction, key_map: &KeyMap) -> String {
    match key_map.map.get(&action).and_then(|keys| keys.first()) {
        Some(&key) => format!("[{}] {label}", key_label(key)),
        None => label.to_string(),
    }
}

/// `label` after Escape, the key that closes every screen ("[Esc] Back"): its Back button.
pub fn with_escape(label: &str) -> String {
    format!("[Esc] {label}")
}

/// The label of the button of the option `index` of the rules, its choice `value` after its key
/// ("[Y] Best of 3"); past the keys, the choice alone.
pub fn option_label(index: usize, value: &str, key_map: &KeyMap) -> String {
    match ROOM_OPTIONS.get(index) {
        Some(&action) => with_key(tr(value), action, key_map),
        None => tr(value).to_string(),
    }
}

pub fn spawn_waiting_room(mut commands: Commands) {
    commands.spawn((
        WaitingRoomRoot,
        Name::new("Waiting room"),
        // at the bottom, clear of the minimap above it: the room is taller than most side panels
        Node {
            position_type: PositionType::Absolute,
            top: px(0.),
            bottom: px(theme::space_xl()),
            right: percent(1.),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::FlexEnd,
            ..default()
        },
        // under the panels, as the side panel
        GlobalZIndex(-1),
        Pickable::IGNORE,
        DespawnOnExit(GameState::Game),
        observe(leave_the_focus_where_it_is),
    ));
}

/// A press on the panel leaves the focus where it is: the buttons take no focus, and the press
/// would else clear it, which closes the chat open, losing what was typed.
pub fn leave_the_focus_where_it_is(mut acquire: On<AcquireFocus>) {
    acquire.propagate(false);
}

/// Draws the panel again when the server changed the room, when the keys changed, or when the
/// HUD was spawned again.
pub fn draw_waiting_room(
    mut commands: Commands,
    room: Res<WaitingRoom>,
    key_map: Res<KeyMap>,
    active: Option<Res<ActiveInput>>,
    roots: Query<(Entity, Ref<WaitingRoomRoot>)>,
    assets: Res<AssetServer>,
) {
    let keys_changed = key_map.is_changed() || active.as_ref().is_some_and(Res::is_changed);
    // the fingers tap the buttons: no key before their labels
    let key_map = shown_keys(&key_map, active.as_deref());
    for (root, marker) in &roots {
        if !room.is_changed() && !keys_changed && !marker.is_added() {
            continue;
        }
        commands.entity(root).despawn_children();
        let Some(room) = &room.0 else {
            continue;
        };
        let font = assets.load(FONT_PATH);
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
        let panel = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(theme::space_m())),
                    row_gap: px(theme::space_s()),
                    min_width: px(200.),
                    ..default()
                },
                BackgroundColor(theme::panel().with_alpha(GROUND_ALPHA)),
                ChildOf(root),
            ))
            .id();
        let centred = |commands: &mut Commands, bundle| {
            commands.spawn((
                Node {
                    align_self: AlignSelf::Center,
                    ..default()
                },
                bundle,
                ChildOf(panel),
            ));
        };
        centred(
            &mut commands,
            text(tr(&room.title), theme::font_m(), theme::accent()),
        );
        let ready = room.players.iter().filter(|player| player.ready).count();
        let count = trf(
            "waiting_room.count",
            &[("ready", &ready), ("players", &room.players.len())],
        );
        centred(&mut commands, text(&count, theme::font_s(), theme::muted()));
        match room.countdown {
            Some(seconds) => centred(
                &mut commands,
                text(&seconds.to_string(), theme::font_xl() * 2.0, theme::text()),
            ),
            None => centred(
                &mut commands,
                text(
                    tr("waiting_room.when_ready"),
                    theme::font_s(),
                    theme::muted(),
                ),
            ),
        }
        let list = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(theme::space_xs() / 2.0),
                    margin: UiRect::vertical(px(theme::space_xs())),
                    ..default()
                },
                Pickable::IGNORE,
                ChildOf(panel),
            ))
            .id();
        for player in &room.players {
            let (mark, color) = if player.ready {
                (READY_MARK, theme::ok())
            } else {
                (WAITING_MARK, theme::muted())
            };
            commands.spawn((
                text(&format!("{mark} {}", player.name), theme::font_s(), color),
                ChildOf(list),
            ));
        }
        if !room.options.is_empty() {
            commands.spawn((
                text(tr("waiting_room.options"), theme::font_s(), theme::muted()),
                ChildOf(panel),
            ));
        }
        for (index, option) in room.options.iter().enumerate() {
            let row = commands
                .spawn((
                    Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: px(theme::space_m()),
                        ..default()
                    },
                    ChildOf(panel),
                ))
                .id();
            commands.spawn((
                text(tr(&option.label), theme::font_s(), theme::text()),
                ChildOf(row),
            ));
            commands
                .spawn((
                    button(
                        &option_label(index, &option.value, key_map),
                        ButtonVariant::Default,
                        font.clone(),
                    ),
                    WaitingOptionButton(option.id.clone()),
                    observe(act_on_option_button),
                    ChildOf(row),
                ))
                // as the other buttons, a click does not focus it
                .remove::<TabIndex>();
        }
        let variant = if room.ready {
            ButtonVariant::Default
        } else {
            ButtonVariant::Primary
        };
        for (label, variant, command) in [
            (ready_label(room.ready, key_map), variant, READY_COMMAND),
            (lobby_label(key_map), ButtonVariant::Default, LOBBY_COMMAND),
        ] {
            commands
                .spawn((
                    button(&label, variant, font.clone()),
                    WaitingRoomButton(command),
                    observe(act_on_waiting_room_button),
                    ChildOf(panel),
                ))
                // a click does not focus it: the Space of a jump would press it again
                .remove::<TabIndex>();
        }
    }
}

fn act_on_waiting_room_button(
    event: On<Activate>,
    buttons: Query<&WaitingRoomButton>,
    mut commands: MessageWriter<WaitingRoomCommand>,
) {
    if let Ok(button) = buttons.get(event.entity) {
        commands.write(button.0);
    }
}

fn act_on_option_button(
    event: On<Activate>,
    buttons: Query<&WaitingOptionButton>,
    mut options: MessageWriter<WaitingRoomOption>,
) {
    if let Ok(button) = buttons.get(event.entity) {
        options.write(WaitingRoomOption(button.0.clone()));
    }
}

/// The key of `GameAction::ToggleReady`, during gameplay, says the player is ready, or no longer.
pub fn toggle_ready_with_the_key(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    mut commands: MessageWriter<WaitingRoomCommand>,
) {
    if *ui_mode == UIMode::Closed
        && is_action_just_pressed(GameAction::ToggleReady, &keys, &key_map)
    {
        commands.write(READY_COMMAND);
    }
}

/// The keys of the options of the rules (`ROOM_OPTIONS`), during gameplay in the waiting room,
/// give the option of their rank its next choice, as a click on it.
pub fn cycle_options_with_the_keys(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    room: Res<WaitingRoom>,
    mut options: MessageWriter<WaitingRoomOption>,
) {
    let Some(room) = &room.0 else {
        return;
    };
    if *ui_mode != UIMode::Closed {
        return;
    }
    for (option, action) in room.options.iter().zip(ROOM_OPTIONS) {
        if is_action_just_pressed(action, &keys, &key_map) {
            options.write(WaitingRoomOption(option.id.clone()));
        }
    }
}

/// The key of `GameAction::BackToLobby` goes back to the lobby: in the waiting room during
/// gameplay, as the key of Ready, and while the results of the round show, the cursor free.
pub fn back_to_lobby_with_the_key(
    keys: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    ui_mode: Res<UIMode>,
    room: Res<WaitingRoom>,
    results: Query<(), With<RoundResultsRoot>>,
    mut commands: MessageWriter<WaitingRoomCommand>,
) {
    let waiting = room.0.is_some() && *ui_mode == UIMode::Closed;
    let results = !results.is_empty() && *ui_mode != UIMode::Typing;
    if (waiting || results) && is_action_just_pressed(GameAction::BackToLobby, &keys, &key_map) {
        commands.write(LOBBY_COMMAND);
    }
}

/// Sends the commands of the waiting room to the server, as lines of the chat.
pub fn send_waiting_room_commands(
    mut commands: MessageReader<WaitingRoomCommand>,
    mut client: ResMut<RenetClient>,
) {
    for command in commands.read() {
        client.send_game_message(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: format!("/{}", command.0),
        }));
    }
}

/// Sends the options clicked in the waiting room to the server, as lines of the chat.
pub fn send_waiting_room_options(
    mut options: MessageReader<WaitingRoomOption>,
    mut client: ResMut<RenetClient>,
) {
    for option in options.read() {
        client.send_game_message(ClientToServerMessage::ChatMessage(ChatMessageRequest {
            content: format!("/option {}", option.0),
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use bevy::ecs::message::MessageCursor;
    use bevy::input_focus::InputFocus;
    use shared::messages::{WaitingOptionView, WaitingRoomPlayer};

    use super::*;

    fn room(ready: bool, countdown: Option<u32>) -> WaitingRoomView {
        WaitingRoomView {
            title: "arena.name".to_string(),
            players: vec![
                WaitingRoomPlayer {
                    name: "Alice".to_string(),
                    ready: true,
                },
                WaitingRoomPlayer {
                    name: "Bob".to_string(),
                    ready,
                },
            ],
            ready,
            countdown,
            options: vec![
                WaitingOptionView {
                    id: "match".to_string(),
                    label: "minigame.option.match".to_string(),
                    value: "minigame.option.match.bo3".to_string(),
                },
                WaitingOptionView {
                    id: "length".to_string(),
                    label: "arena.option.length".to_string(),
                    value: "arena.option.length.short".to_string(),
                },
            ],
        }
    }

    fn key_map() -> KeyMap {
        KeyMap {
            map: BTreeMap::from([
                (GameAction::ToggleReady, vec![KeyCode::KeyG]),
                (GameAction::BackToLobby, vec![KeyCode::KeyL]),
                (GameAction::RoomOption1, vec![KeyCode::KeyY]),
                (GameAction::RoomOption2, vec![KeyCode::KeyU]),
            ]),
        }
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Font>()
            .init_resource::<WaitingRoom>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(key_map())
            .insert_resource(UIMode::Closed)
            .add_message::<WaitingRoomCommand>()
            .add_message::<WaitingRoomOption>()
            .add_systems(Startup, spawn_waiting_room)
            .add_systems(
                Update,
                (
                    draw_waiting_room,
                    toggle_ready_with_the_key,
                    back_to_lobby_with_the_key,
                    cycle_options_with_the_keys,
                ),
            );
        crate::i18n::on_the_test_thread(&mut app);
        app.update();
        app
    }

    /// Every text of the panel, in order.
    fn shown(app: &mut App) -> Vec<String> {
        let world = app.world_mut();
        let root = world
            .query_filtered::<Entity, With<WaitingRoomRoot>>()
            .single(world)
            .unwrap();
        let mut texts = Vec::new();
        let mut stack = vec![root];
        while let Some(entity) = stack.pop() {
            if let Some(text) = world.get::<Text>(entity) {
                texts.push(text.0.clone());
            }
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter().rev());
            }
        }
        texts
    }

    /// The room of two friends in The Cage, one of them ready, the countdown running, a best of
    /// 3 of short games chosen.
    #[test]
    #[cfg_attr(not(target_os = "linux"), ignore = "needs lavapipe")]
    fn the_golden_of_the_panel() {
        let mut golden = crate::ui::golden::UiGolden::new();
        golden
            .world_mut()
            .insert_resource(WaitingRoom(Some(room(false, Some(3)))));
        golden.world_mut().insert_resource(key_map());
        golden.run_system(spawn_waiting_room);
        golden.run_system(draw_waiting_room);
        golden.wait_for_fonts();
        golden.assert_matches("waiting_room");
    }

    #[test]
    fn the_panel_shows_the_room_the_server_sent_last_and_goes_with_it() {
        let mut app = app();
        assert!(shown(&mut app).is_empty());
        app.insert_resource(WaitingRoom(Some(room(false, None))));
        app.update();
        assert_eq!(
            shown(&mut app),
            [
                "The Cage",
                "1/2 ready",
                "The game starts when everyone is ready",
                "√ Alice",
                "• Bob",
                "Rules",
                "Match",
                "[Y] Best of 3",
                "Length",
                "[U] Short: first to 2",
                "[G] Ready",
                "[L] Back to lobby",
            ]
        );
        app.insert_resource(WaitingRoom(Some(room(true, Some(3)))));
        app.update();
        let texts = shown(&mut app);
        assert_eq!(texts[1..4], ["2/2 ready", "3", "√ Alice"]);
        assert!(texts.contains(&"[G] Not ready".to_string()), "{texts:?}");
        app.insert_resource(WaitingRoom(None));
        app.update();
        assert!(shown(&mut app).is_empty());
    }

    /// The commands written since `cursor` last read them: the buffers of the messages are
    /// swapped only on the frames a fixed step ran, so those of the frame are not enough.
    fn written(
        app: &App,
        cursor: &mut MessageCursor<WaitingRoomCommand>,
    ) -> Vec<WaitingRoomCommand> {
        let messages = app.world().resource::<Messages<WaitingRoomCommand>>();
        cursor.read(messages).copied().collect()
    }

    #[test]
    fn the_key_says_ready_during_gameplay_only() {
        let mut app = app();
        let mut cursor = MessageCursor::default();
        let mut press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyG);
            keys.clear();
            keys.press(KeyCode::KeyG);
            app.update();
            written(app, &mut cursor)
        };
        assert_eq!(press(&mut app), [READY_COMMAND]);
        app.insert_resource(UIMode::Typing);
        assert!(press(&mut app).is_empty());
    }

    /// Presses `key` for a frame: the commands it wrote.
    fn press_key(
        app: &mut App,
        key: KeyCode,
        cursor: &mut MessageCursor<WaitingRoomCommand>,
    ) -> Vec<WaitingRoomCommand> {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        keys.press(key);
        app.update();
        written(app, cursor)
    }

    #[test]
    fn the_key_of_the_lobby_works_in_the_room_and_on_the_results_only() {
        let mut app = app();
        let mut cursor = MessageCursor::default();
        // nowhere to go back from
        assert!(press_key(&mut app, KeyCode::KeyL, &mut cursor).is_empty());
        app.insert_resource(WaitingRoom(Some(room(false, None))));
        assert_eq!(
            press_key(&mut app, KeyCode::KeyL, &mut cursor),
            [LOBBY_COMMAND]
        );
        // the chat open, or the inventory, the key is theirs
        app.insert_resource(UIMode::Typing);
        assert!(press_key(&mut app, KeyCode::KeyL, &mut cursor).is_empty());
        app.insert_resource(UIMode::Opened);
        assert!(press_key(&mut app, KeyCode::KeyL, &mut cursor).is_empty());
        // the results of the round free the cursor: the key works over them
        app.insert_resource(WaitingRoom(None));
        app.world_mut().spawn(RoundResultsRoot);
        assert_eq!(
            press_key(&mut app, KeyCode::KeyL, &mut cursor),
            [LOBBY_COMMAND]
        );
        app.insert_resource(UIMode::Typing);
        assert!(press_key(&mut app, KeyCode::KeyL, &mut cursor).is_empty());
    }

    #[test]
    fn a_click_on_a_button_runs_its_command() {
        let mut app = app();
        app.insert_resource(WaitingRoom(Some(room(false, None))));
        app.update();
        let world = app.world_mut();
        let buttons: Vec<(Entity, WaitingRoomButton)> = world
            .query::<(Entity, &WaitingRoomButton)>()
            .iter(world)
            .map(|(entity, button)| (entity, *button))
            .collect();
        assert_eq!(buttons.len(), 2);
        let mut cursor = MessageCursor::default();
        for (entity, button) in buttons {
            app.world_mut().trigger(Activate { entity });
            assert_eq!(written(&app, &mut cursor), [button.0]);
            // neither takes the focus of a click
            assert!(app.world().get::<TabIndex>(entity).is_none());
        }
    }

    #[test]
    fn a_click_on_an_option_asks_for_its_next_value() {
        let mut app = app();
        app.insert_resource(WaitingRoom(Some(room(false, None))));
        app.update();
        let world = app.world_mut();
        let buttons: Vec<(Entity, WaitingOptionButton)> = world
            .query::<(Entity, &WaitingOptionButton)>()
            .iter(world)
            .map(|(entity, button)| (entity, button.clone()))
            .collect();
        let ids: Vec<&str> = buttons
            .iter()
            .map(|(_, button)| button.0.as_str())
            .collect();
        assert_eq!(ids, ["match", "length"]);
        let mut cursor = MessageCursor::default();
        for (entity, button) in buttons {
            app.world_mut().trigger(Activate { entity });
            let messages = app.world().resource::<Messages<WaitingRoomOption>>();
            let written: Vec<_> = cursor.read(messages).cloned().collect();
            assert_eq!(written, [WaitingRoomOption(button.0)]);
            assert!(app.world().get::<TabIndex>(entity).is_none());
        }
    }

    /// The options written since `cursor` last read them.
    fn options_written(
        app: &App,
        cursor: &mut MessageCursor<WaitingRoomOption>,
    ) -> Vec<WaitingRoomOption> {
        let messages = app.world().resource::<Messages<WaitingRoomOption>>();
        cursor.read(messages).cloned().collect()
    }

    #[test]
    fn the_keys_of_the_options_ask_for_their_next_value_during_gameplay_only() {
        let mut app = app();
        let mut commands = MessageCursor::default();
        let mut cursor = MessageCursor::default();
        // no room, no option
        press_key(&mut app, KeyCode::KeyY, &mut commands);
        assert!(options_written(&app, &mut cursor).is_empty());
        app.insert_resource(WaitingRoom(Some(room(false, None))));
        press_key(&mut app, KeyCode::KeyY, &mut commands);
        assert_eq!(
            options_written(&app, &mut cursor),
            [WaitingRoomOption("match".to_string())]
        );
        press_key(&mut app, KeyCode::KeyU, &mut commands);
        assert_eq!(
            options_written(&app, &mut cursor),
            [WaitingRoomOption("length".to_string())]
        );
        // the chat has the focus: the letters are typed, not keys
        app.insert_resource(UIMode::Typing);
        press_key(&mut app, KeyCode::KeyY, &mut commands);
        assert!(options_written(&app, &mut cursor).is_empty());
        app.insert_resource(UIMode::Opened);
        press_key(&mut app, KeyCode::KeyU, &mut commands);
        assert!(options_written(&app, &mut cursor).is_empty());
        assert!(written(&app, &mut commands).is_empty());
    }

    #[test]
    fn a_press_on_the_panel_leaves_the_focus_where_it_is() {
        let mut app = app();
        app.insert_resource(WaitingRoom(Some(room(false, None))));
        app.init_resource::<InputFocus>();
        app.add_observer(clear_the_focus_at_the_window);
        app.update();
        let world = app.world_mut();
        let button = world
            .query_filtered::<Entity, With<WaitingOptionButton>>()
            .iter(world)
            .next()
            .unwrap();
        // the chat's field, focused
        let field = app.world_mut().spawn_empty().id();
        app.insert_resource(InputFocus::from_entity(field));
        let window = app.world_mut().spawn(Window::default()).id();
        app.world_mut().trigger(AcquireFocus {
            focused_entity: button,
            window,
        });
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(field));
        // elsewhere, the press reaches the window, which clears the focus
        let elsewhere = app.world_mut().spawn_empty().id();
        app.world_mut().trigger(AcquireFocus {
            focused_entity: elsewhere,
            window,
        });
        assert_eq!(app.world().resource::<InputFocus>().get(), None);
    }

    /// As bevy's `acquire_focus`, which clears the focus when a press reaches the window.
    fn clear_the_focus_at_the_window(
        acquire: On<AcquireFocus>,
        windows: Query<(), With<Window>>,
        mut focus: ResMut<InputFocus>,
    ) {
        if windows.contains(acquire.focused_entity) {
            focus.clear();
        }
    }
}
