use crate::camera::staging::{SpectatorCamera, WatchMode};
use crate::camera::CameraController;
use crate::input::data::GameAction;
use crate::input::keyboard::*;
use crate::network::buffered_client::{
    CurrentFrameInputs, CurrentFrameInputsExt, PlayerTickInputsBuffer, SyncTime, SyncTimeExt,
};
use crate::state::KeyMap;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::UIMode;
use crate::world::{BlockChanged, ClientWorldMap};
use bevy::prelude::*;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::ether::lay_bridge;
use shared::players::movement::{is_terrain_loaded_toward, simulate_player_movement};
use shared::players::{MovementState, Player, ViewMode};

use super::interpolation::RemoteClock;
use super::{CurrentPlayerMarker, PlayerBody};
use crate::portal::BODY_LAYER;
use bevy::camera::visibility::RenderLayers;

pub fn update_frame_inputs_system(
    camera: Query<&Transform, With<CameraController>>,
    hotbar: Query<&Hotbar>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    view_mode: Res<ViewMode>,
    (clock, time): (Res<RemoteClock>, Res<Time<Real>>),
) {
    if frame_inputs.0.delta_ms == 0 {
        return;
    }

    let (Ok(camera), Ok(hotbar)) = (camera.single(), hotbar.single()) else {
        return;
    };
    // The player aims and walks the way it looks, which the camera in front of it does not
    frame_inputs.0.camera = view_mode.look(camera);
    frame_inputs.0.hotbar_slot = hotbar.selected;
    frame_inputs.0.view_mode = *view_mode;
    // The time the others are drawn at, where the server judges a blow on one of them
    frame_inputs.0.remote_tick = clock.render_tick(time.elapsed_secs_f64());
}

pub fn pre_input_update_system(
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    mut sync_time: ResMut<SyncTime>,
) {
    sync_time.advance();
    frame_inputs.reset(sync_time.curr_time_ms, sync_time.delta());
}

/// Whether the local player is simulated this frame: some time has passed since the last frame,
/// it is alive and its terrain has arrived. A frame that is not simulated is not sent either, so
/// that the server only ever simulates the inputs the client predicted.
pub fn local_player_is_simulated(
    frame_inputs: Res<CurrentFrameInputs>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world_map: Res<ClientWorldMap>,
) -> bool {
    frame_inputs.0.delta_ms != 0
        && player.single().is_ok_and(|player| {
            !player.is_dead()
                && is_terrain_loaded_toward(player.position, player.gravity, &world_map.blocks)
        })
}

/// The movement keys, held down, and the action each of them sends to the server.
const HELD_ACTIONS: [(GameAction, NetworkAction); 8] = [
    (GameAction::MoveBackward, NetworkAction::MoveBackward),
    (GameAction::MoveForward, NetworkAction::MoveForward),
    (GameAction::MoveLeft, NetworkAction::MoveLeft),
    (GameAction::MoveRight, NetworkAction::MoveRight),
    (GameAction::Jump, NetworkAction::JumpOrFlyUp),
    (GameAction::FlyDown, NetworkAction::SneakOrFlyDown),
    // Held: a slide lasts while it is, a roll comes of its press
    (GameAction::SlideOrRoll, NetworkAction::SlideOrRoll),
    // Held: a grapple holds while it is, a rune casts on its press (`accessories::ACTIVE_SLOT`)
    (GameAction::UseAccessory, NetworkAction::UseAccessory),
];

/// The local player moved by one predicted frame. Replays of the reconciliation are not
/// reported: each frame is reported once, as the player lives it.
#[derive(Message, Debug, Clone, Copy)]
pub struct LocalPlayerMoved {
    pub from: MovementState,
    pub to: MovementState,
    /// Whether the player went through a portal on the way.
    pub through_portal: bool,
}

/// The longest time between two presses of the forward key for the second to start a sprint:
/// 7 ticks, 350 ms, as in Minecraft.
pub(crate) const DOUBLE_TAP_MS: u64 = 350;

/// The presses of a key tapped twice quickly: the forward key, which sprints, or the jump key,
/// which toggles the flight.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ForwardTaps {
    /// Whether the key was down in the last frame.
    held: bool,
    /// When it was last pressed, in ms of the frames' clock, if that press may be the first of
    /// a double tap.
    pressed_at: Option<u64>,
}

impl ForwardTaps {
    /// Takes the forward key, `held` or not in the frame at `now_ms`, and tells whether it was
    /// just tapped a second time within `DOUBLE_TAP_MS` of the first press.
    fn double_tapped(&mut self, held: bool, now_ms: u64) -> bool {
        let pressed = held && !self.held;
        self.held = held;
        if !pressed {
            return false;
        }
        match self.pressed_at.take() {
            Some(first) if now_ms.saturating_sub(first) <= DOUBLE_TAP_MS => true,
            _ => {
                self.pressed_at = Some(now_ms);
                false
            }
        }
    }
}

/// Whether the player sprints after this frame. As in Minecraft, the sprint key starts a sprint
/// while moving forward, as does a double tap of the forward key (`ForwardTaps`), and the sprint
/// lasts until the player stops moving forward, or sneaks on foot: the key need not be held.
fn keeps_sprinting(
    was_sprinting: bool,
    sprint_key: bool,
    inputs: &PlayerFrameInput,
    flying: bool,
) -> bool {
    inputs.is_pressed(NetworkAction::MoveForward)
        && (flying || !inputs.is_pressed(NetworkAction::SneakOrFlyDown))
        && (was_sprinting || sprint_key)
}

/// Completes the frame's inputs with the movement keys, predicts their effect on the local
/// player and queues the frame for the server. A player that went through a portal has its
/// camera turned with it, here only: a replay of the reconciliation does not turn it again.
pub fn player_movement_system(
    mut player_query: Query<
        (&mut Player, &mut Transform),
        (With<CurrentPlayerMarker>, Without<Camera>),
    >,
    (keyboard_input, ui_mode, key_map, spectator): (
        Res<ButtonInput<KeyCode>>,
        Res<UIMode>,
        Res<KeyMap>,
        Res<SpectatorCamera>,
    ),
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    mut tick_buffer: ResMut<PlayerTickInputsBuffer>,
    mut world_map: ResMut<ClientWorldMap>,
    (mut moves, mut block_changes): (MessageWriter<LocalPlayerMoved>, MessageWriter<BlockChanged>),
    (mut sprinting, mut taps, mut jumps): (Local<bool>, Local<ForwardTaps>, Local<ForwardTaps>),
    mut cameras: Query<&mut CameraController>,
    (mut casts, mut swings): (
        MessageWriter<crate::spells::LocalCast>,
        MessageWriter<super::blows::LocalSwing>,
    ),
) {
    shared::perf_scope!("client.player.movement");
    if frame_inputs.0.delta_ms == 0 {
        return;
    }
    // The player has not been spawned yet
    let Ok((mut player, mut player_transform)) = player_query.single_mut() else {
        return;
    };

    // Gameplay keys are ignored while a dialog is open or something is being typed, and drive
    // the camera of a player who watches a round from elsewhere than its eyes
    let keys_move = *ui_mode == UIMode::Closed && spectator.mode == WatchMode::Own;
    if keys_move {
        if is_action_just_pressed(GameAction::ToggleFlyMode, &keyboard_input, &key_map) {
            frame_inputs.0.inputs.insert(NetworkAction::ToggleFlyMode);
        }
        // The press of the jump key, which opens the elytra in the air
        if is_action_just_pressed(GameAction::Jump, &keyboard_input, &key_map) {
            frame_inputs.0.inputs.insert(NetworkAction::Glide);
        }
        for (key, action) in HELD_ACTIONS {
            if is_action_pressed(key, &keyboard_input, &key_map) {
                frame_inputs.0.inputs.insert(action);
            }
        }
    }
    // A double tap of the jump key toggles the flight, as in Minecraft, for a player who may
    // fly: the server sees the same `ToggleFlyMode` as from its key
    let double_jump = jumps.double_tapped(
        frame_inputs.0.is_pressed(NetworkAction::JumpOrFlyUp),
        frame_inputs.0.time_ms,
    );
    if double_jump && player.game_mode.can_fly() {
        frame_inputs.0.inputs.insert(NetworkAction::ToggleFlyMode);
    }
    // A double tap of the forward key starts a sprint as the sprint key does; the server sees
    // the same `Sprint` action
    let double_tap = taps.double_tapped(
        frame_inputs.0.is_pressed(NetworkAction::MoveForward),
        frame_inputs.0.time_ms,
    );
    let sprint_key = keys_move
        && (double_tap || is_action_pressed(GameAction::Sprint, &keyboard_input, &key_map));
    *sprinting = keeps_sprinting(*sprinting, sprint_key, &frame_inputs.0, player.is_flying);
    if *sprinting {
        frame_inputs.0.inputs.insert(NetworkAction::Sprint);
    }

    let from = player.movement_state();
    // The slabs of an open ether bridge are laid under the feet before the move, as the server
    // lays them, and the rising column of a rune cast stands at once
    let laid = lay_bridge(&player, &mut world_map.blocks, &frame_inputs.0);
    block_changes.write_batch(laid.into_iter().map(|position| BlockChanged {
        position,
        before: None,
        after: world_map.blocks.get_block(position).copied(),
        by_local_player: true,
    }));
    let outcome = simulate_player_movement(&mut player, &world_map.blocks, &frame_inputs.0);
    // A blow of the duel, struck in this input under crossing blades, swings at once
    if outcome.swing.is_some() {
        swings.write(super::blows::LocalSwing {
            held: shared::players::blocks::held_item(&player, &frame_inputs.0),
        });
    }
    if let Some(column) = outcome.cast.and_then(|cast| cast.raised) {
        world_map.blocks.ether_columns_mut().raise(column);
    }
    // and the updraft of a spell, which the caster's shadow step or flight follows at once
    if let Some(casting) = outcome.spell {
        if let Some(column) = casting.raised {
            world_map.blocks.ether_columns_mut().raise(column);
        }
        casts.write(crate::spells::LocalCast(casting));
    }
    if let Some(look) = outcome.turned {
        // `camera_control_system` places the camera from its yaw and pitch later in the frame
        for mut camera in &mut cameras {
            // a portal's look is in the frame the player came out in
            camera.gravity = player.gravity;
            camera.angle_x = look.yaw;
            camera.angle_y = look.pitch;
        }
    }

    // The frame is final: record what it predicts and queue it for the server, which takes its
    // inventory actions along
    frame_inputs.0.predicted = player.movement_state();
    moves.write(LocalPlayerMoved {
        from,
        to: frame_inputs.0.predicted,
        through_portal: outcome.turned.is_some(),
    });
    tick_buffer.buffer.push(frame_inputs.0.clone());
    frame_inputs.0.inventory_actions.clear();

    player_transform.translation = player.position;
}

/// Cycles the views with the view mode key: behind the player, in front of it, then back at its
/// eyes (`ViewMode::next`). In first person the body of
/// the local player is drawn by the portal cameras only (`BODY_LAYER`): the player sees itself
/// through a portal, but its camera, inside the body, does not draw it. In third person the
/// player's camera draws it too.
pub fn first_and_third_person_view_system(
    mut view_mode: ResMut<ViewMode>,
    players: Query<&Children, With<CurrentPlayerMarker>>,
    bodies: Query<Entity, With<PlayerBody>>,
    descendants: Query<&Children>,
    current_layers: Query<Option<&RenderLayers>>,
    away: Res<crate::camera::staging::CameraAway>,
    key_map: Res<KeyMap>,
    keyboard_input: Res<ButtonInput<KeyCode>>,
    ui_mode: Res<UIMode>,
    mut commands: Commands,
) {
    if *ui_mode == UIMode::Closed
        && is_action_just_pressed(GameAction::ToggleViewMode, &keyboard_input, &key_map)
    {
        view_mode.toggle();
    }

    // a camera away from the eyes sees the body, as in third person
    let layers = if view_mode.is_first_person() && !away.0 {
        RenderLayers::layer(BODY_LAYER)
    } else {
        RenderLayers::layer(0)
    };
    for children in &players {
        // The body and every part of its model, which each draw a mesh
        for body in bodies.iter_many(children) {
            for entity in std::iter::once(body).chain(descendants.iter_descendants(body)) {
                if current_layers.get(entity).ok().flatten() != Some(&layers) {
                    commands.entity(entity).try_insert(layers.clone());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(actions: &[NetworkAction]) -> PlayerFrameInput {
        PlayerFrameInput {
            inputs: actions.iter().cloned().collect(),
            ..default()
        }
    }

    /// The layers of the local player's body and of a part of its model, after a frame in
    /// `view`, with the view mode key pressed if `toggle`.
    fn body_in(view: ViewMode, toggle: bool) -> (Option<RenderLayers>, Option<RenderLayers>) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(view)
            .insert_resource(UIMode::Closed)
            .init_resource::<crate::camera::staging::CameraAway>()
            .insert_resource(crate::input::keyboard::default_bindings())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, first_and_third_person_view_system);
        let part = app.world_mut().spawn(Transform::default()).id();
        let root = app
            .world_mut()
            .spawn(Transform::default())
            .add_child(part)
            .id();
        let body = app.world_mut().spawn(PlayerBody).add_child(root).id();
        app.world_mut()
            .spawn(CurrentPlayerMarker {})
            .add_child(body);
        if toggle {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::F5);
        }
        app.update();
        let layers = |entity| app.world().get::<RenderLayers>(entity).cloned();
        (layers(body), layers(part))
    }

    #[test]
    fn in_first_person_the_body_is_seen_through_the_portals_only() {
        let (layers, part) = body_in(ViewMode::FirstPerson, false);
        assert_eq!(layers, Some(RenderLayers::layer(BODY_LAYER)));
        assert_eq!(
            part, layers,
            "every part of the model is on the body's layer"
        );
        // The player's camera does not draw that layer
        assert!(
            !RenderLayers::from_layers(&[0, crate::portal::SURFACE_LAYER])
                .intersects(&RenderLayers::layer(BODY_LAYER))
        );
    }

    #[test]
    fn in_third_person_the_body_is_seen_by_the_players_camera() {
        let (layers, part) = body_in(ViewMode::ThirdPerson, false);
        assert_eq!(layers, Some(RenderLayers::layer(0)));
        assert_eq!(part, layers);
        // The key goes in front of the player, who is still seen, then back to its eyes
        let (layers, _) = body_in(ViewMode::ThirdPerson, true);
        assert_eq!(layers, Some(RenderLayers::layer(0)));
        let (layers, _) = body_in(ViewMode::ThirdPersonFront, true);
        assert_eq!(layers, Some(RenderLayers::layer(BODY_LAYER)));
    }

    #[test]
    fn the_sprint_key_starts_a_sprint_that_lasts_while_moving_forward() {
        let forward = inputs(&[NetworkAction::MoveForward]);
        assert!(!keeps_sprinting(false, false, &forward, false));
        assert!(keeps_sprinting(false, true, &forward, false));
        // The key may be released
        assert!(keeps_sprinting(true, false, &forward, false));
        // Without moving forward, the key does nothing and the sprint stops
        assert!(!keeps_sprinting(false, true, &inputs(&[]), false));
        assert!(!keeps_sprinting(true, false, &inputs(&[]), false));
    }

    #[test]
    fn two_quick_taps_of_the_forward_key_start_a_sprint() {
        let mut taps = ForwardTaps::default();
        // Pressed at 1000, released, pressed again 300 ms after the first press
        assert!(!taps.double_tapped(true, 1_000));
        assert!(!taps.double_tapped(true, 1_100), "held is not a tap");
        assert!(!taps.double_tapped(false, 1_200));
        assert!(taps.double_tapped(true, 1_300));
        // The second tap does not count as the first of another
        assert!(!taps.double_tapped(false, 1_400));
        assert!(!taps.double_tapped(true, 1_500));
    }

    #[test]
    fn taps_further_apart_than_350_ms_do_not_sprint() {
        let mut taps = ForwardTaps::default();
        assert!(!taps.double_tapped(true, 0));
        assert!(!taps.double_tapped(false, 100));
        assert!(!taps.double_tapped(true, 351));
        // That late press may be the first of a quick pair
        assert!(!taps.double_tapped(false, 400));
        assert!(taps.double_tapped(true, 700));
    }

    #[test]
    fn sneaking_stops_a_sprint_on_foot_but_not_in_flight() {
        let sneak = inputs(&[NetworkAction::MoveForward, NetworkAction::SneakOrFlyDown]);
        assert!(!keeps_sprinting(true, true, &sneak, false));
        assert!(keeps_sprinting(true, true, &sneak, true));
    }
}
