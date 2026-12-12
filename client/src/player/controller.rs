use crate::camera::staging::{SpectatorCamera, WatchMode};
use crate::camera::CameraController;
use crate::input::data::GameAction;
use crate::input::keyboard::*;
use crate::network::buffered_client::{
    CurrentFrameInputs, CurrentFrameInputsExt, PlayerTickInputsBuffer, SyncTime, SyncTimeExt,
};
use crate::state::KeyMap;
use crate::ui::hud::claude::pilot::ClaudePilot;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::UIMode;
use crate::world::{BlockChanged, ClientWorldMap};
use bevy::prelude::*;
use shared::fixed_step_ms;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::ether::lay_bridge;
use shared::players::movement::{is_player_terrain_loaded, simulate_player_movement};
use shared::players::{MovementState, Player, ViewMode};

use super::interpolation::RemoteClock;
use super::sim_clock::{LatchedInput, SimClock};
use super::smoothing::StepBack;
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
    // and how far behind it, which the cap of the rewind counts
    frame_inputs.0.interpolation_ms = (clock.interpolation_delay_secs() * 1000.0)
        .round()
        .clamp(0.0, u8::MAX as f64) as u8;
}

/// Starts the frame: its time, and the fixed steps it runs (`SimClock`), from the real time since
/// the frame before. Without a real clock (a test), none: the test gives the frame its steps. A
/// frame whose clock went back (the system's was set back, or a test holds the player) runs
/// none either.
pub fn pre_input_update_system(
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    mut sync_time: ResMut<SyncTime>,
    (mut clock, tick_buffer, real): (
        ResMut<SimClock>,
        Res<PlayerTickInputsBuffer>,
        Option<Res<Time<Real>>>,
    ),
) {
    sync_time.advance();
    let set_back = sync_time.curr_time_ms < sync_time.last_time_ms;
    let real_secs = real
        .filter(|_| !set_back)
        .map_or(0.0, |time| time.delta_secs_f64());
    clock.advance(real_secs);
    frame_inputs.reset(sync_time.curr_time_ms, clock.frame_ms(tick_buffer.last_seq));
}

/// Whether the local player is simulated this frame: it runs a fixed step or more (`SimClock`),
/// the player is alive and its terrain has arrived. A frame that is not simulated is not sent
/// either, so that the server only ever simulates the inputs the client predicted; what its keys
/// and buttons did is latched for the next step (`LatchedInput`).
pub fn local_player_is_simulated(
    frame_inputs: Res<CurrentFrameInputs>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world_map: Res<ClientWorldMap>,
) -> bool {
    frame_inputs.0.delta_ms != 0
        && player.single().is_ok_and(|player| {
            !player.is_dead() && is_player_terrain_loaded(player, &world_map.blocks)
        })
}

/// The movement keys, held down, and the action each of them sends to the server.
const HELD_ACTIONS: [(GameAction, NetworkAction); 9] = [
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
    // Held: a press of it turns the dampeners of the jetpack on or off
    (GameAction::ToggleDampeners, NetworkAction::ToggleDampeners),
];

/// The local player moved by one predicted fixed step. Replays of the reconciliation are not
/// reported: each step is reported once, as the player lives it.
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

/// Completes the frame's inputs with the movement keys (those of the frames since the last step
/// too, `LatchedInput`), predicts their effect on the local player at each fixed step of the
/// frame (`SimClock`) and queues one input per step for the server: the first takes what happens
/// once (the presses of `ToggleFlyMode` and `Glide`, the inventory actions, a cast, the moment of
/// an instant action), each one the keys held. A stalled frame first runs the steps the server
/// made up meanwhile as it made them up, from the last input's keys (`SimClock::coasted`). A
/// frame given its time by hand (a test) runs one step. A player that went through a portal has
/// its camera turned with it, here only: a replay of the reconciliation does not turn it again.
pub fn player_movement_system(
    mut player_query: Query<
        (&mut Player, &mut Transform),
        (With<CurrentPlayerMarker>, Without<Camera>),
    >,
    (keyboard_input, ui_mode, key_map, spectator, pilot): (
        Res<ButtonInput<KeyCode>>,
        Res<UIMode>,
        Res<KeyMap>,
        Res<SpectatorCamera>,
        Option<Res<ClaudePilot>>,
    ),
    (mut clock, latched, mut step_back): (
        Option<ResMut<SimClock>>,
        Option<Res<LatchedInput>>,
        Option<ResMut<StepBack>>,
    ),
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    mut tick_buffer: ResMut<PlayerTickInputsBuffer>,
    mut world_map: ResMut<ClientWorldMap>,
    (mut moves, mut block_changes): (MessageWriter<LocalPlayerMoved>, MessageWriter<BlockChanged>),
    (mut sprinting, mut taps, mut jumps): (Local<bool>, Local<ForwardTaps>, Local<ForwardTaps>),
    mut cameras: Query<
        (&mut CameraController, &mut Transform),
        (With<Camera>, Without<CurrentPlayerMarker>),
    >,
    mut gravity_turn: Option<ResMut<crate::camera::GravityTurn>>,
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

    // The keys of this frame, and those of the frames since the last step
    let keyboard_input = &match latched {
        Some(latched) => latched.keys(&keyboard_input),
        None => keyboard_input.clone(),
    };
    // Gameplay keys are ignored while a dialog is open or something is being typed, and drive
    // the camera of a player who watches a round from elsewhere than its eyes
    // and while Claude holds the hand, which put its own in the frame (`ClaudePilot`)
    let piloted = pilot.is_some_and(|pilot| pilot.holds());
    let keys_move = *ui_mode == UIMode::Closed && spectator.mode == WatchMode::Own && !piloted;
    if keys_move {
        if is_action_just_pressed(GameAction::ToggleFlyMode, keyboard_input, &key_map) {
            frame_inputs.0.inputs.insert(NetworkAction::ToggleFlyMode);
        }
        // The press of the jump key, which opens the elytra in the air
        if is_action_just_pressed(GameAction::Jump, keyboard_input, &key_map) {
            frame_inputs.0.inputs.insert(NetworkAction::Glide);
        }
        for (key, action) in HELD_ACTIONS {
            if is_action_pressed(key, keyboard_input, &key_map) {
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
    if double_jump && player.game_mode.can_fly() && !piloted {
        frame_inputs.0.inputs.insert(NetworkAction::ToggleFlyMode);
    }
    // A double tap of the forward key starts a sprint as the sprint key does; the server sees
    // the same `Sprint` action
    let double_tap = taps.double_tapped(
        frame_inputs.0.is_pressed(NetworkAction::MoveForward),
        frame_inputs.0.time_ms,
    );
    let sprint_key = keys_move
        && (double_tap || is_action_pressed(GameAction::Sprint, keyboard_input, &key_map));
    *sprinting = keeps_sprinting(*sprinting, sprint_key, &frame_inputs.0, player.is_flying);
    // At the helm of a vehicle, the sprint key sinks it (`vehicles::Controls::rise`)
    let at_helm = shared::vehicles::aboard::helm_of(&player, &world_map.blocks).is_some();
    // while it is held alone: a sprint that lasts would go on sinking it
    let sinks = keys_move && is_action_pressed(GameAction::Sprint, keyboard_input, &key_map);
    if (at_helm && sinks) || (!at_helm && *sprinting) {
        frame_inputs.0.inputs.insert(NetworkAction::Sprint);
    }

    let steps = clock.as_deref().map_or(1, |clock| clock.steps().max(1));
    // The time a stalled frame overran by, whose inputs the server made up meanwhile from the
    // last one's keys, its own missing at their ticks: played first as the server played it, so
    // that the frame's own inputs come after those, not in their place, dropped as late
    let mut coasted: Vec<PlayerFrameInput> = (1..=clock.as_deref().map_or(0, SimClock::coasted))
        .map_while(|step| tick_buffer.made_up_after_last(step))
        .collect();
    let first_own = coasted.len() as u32;
    let frame_ms = frame_inputs.0.time_ms;
    let mut own = frame_inputs.0.clone();
    for step in 0..steps {
        let input = match coasted.get_mut(step as usize) {
            Some(made_up) => made_up,
            None => &mut own,
        };
        if step > first_own {
            // What happens once came with the first step, and what the clicks of the frame used
            // up of the inventory with it, where the server simulates them first
            input.inputs.retain(|action| {
                !matches!(action, NetworkAction::Glide | NetworkAction::ToggleFlyMode)
            });
            input.inventory_actions.clear();
            input.cast = None;
            input.subtick_frac = 0;
            input.consumed.clear();
        }
        // The cell the clicks of the frame changed is restated by the server once it simulated
        // the frame whole, after its last step (`world::prediction`), and the wait before the
        // next block placed checked there (`OwnMotion::place_wait_ms`)
        if step >= first_own {
            let last = step + 1 == steps;
            input.predicted_block = frame_inputs.0.predicted_block.filter(|_| last);
            input.predicted_place_wait = last.then_some(player.place_wait_ms);
        }
        // The vehicle the player is aboard, or near, as it is drawn: the move aboard is made
        // with its pose here and on the server (`vehicles::aboard`)
        if step >= first_own {
            input.deck_frame = shared::vehicles::aboard::frame_for(&player, &world_map.blocks);
        }
        let seq = tick_buffer.next_seq();
        input.delta_ms = fixed_step_ms(u64::from(seq));
        // simulated at the server's tick that will take it, where the movers push it
        input.sim_tick = tick_buffer.sim_tick(seq);
        if let Some(clock) = clock.as_deref_mut() {
            input.time_ms = clock.step_time_ms(frame_ms, input.delta_ms);
        }
        let from = player.movement_state();
        let epoch = player.teleport_epoch;
        // The slabs of an open ether bridge are laid under the feet before the move, as the
        // server lays them, and the rising column of a rune cast stands at once
        let laid = lay_bridge(&player, &mut world_map.blocks, input);
        block_changes.write_batch(laid.into_iter().map(|position| BlockChanged {
            position,
            before: None,
            after: world_map.blocks.get_block(position).copied(),
            by_local_player: true,
        }));
        let outcome = simulate_player_movement(&mut player, &world_map.blocks, input);
        // A blow of the duel, struck in this input under crossing blades, swings at once
        if outcome.swing.is_some() {
            swings.write(super::blows::LocalSwing {
                held: shared::players::blocks::held_item(&player, input),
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
            // `camera_control_system` places the camera from its yaw and pitch later in the
            // frame
            for (mut camera, _) in &mut cameras {
                // a portal's look is in the frame the player came out in
                camera.gravity = player.gravity;
                camera.angle_x = look.yaw;
                camera.angle_y = look.pitch;
            }
        }
        // Into another frame of the solar system, the view goes with the player
        if let Some(crossing) = outcome.crossed {
            for (mut controller, mut camera) in &mut cameras {
                if let Some(turn) = gravity_turn.as_deref_mut() {
                    turn.cross(&crossing, player.gravity, &mut controller, &mut camera);
                }
            }
        }
        // The body is drawn back along the step by the share of the next one not run yet
        // (`smoothing`), but across a teleport or a portal at once
        if let Some(step_back) = step_back.as_deref_mut() {
            let jumped = outcome.turned.is_some() || player.teleport_epoch != epoch;
            let start = outcome
                .crossed
                .map_or(from.position, |crossing| crossing.point(from.position));
            step_back.0 = match (from.deck, player.deck, input.deck_frame) {
                _ if jumped => Vec3::ZERO,
                // Aboard, the step is the one on the deck, which is drawn moving under it
                (Some(before), Some(after), Some(frame)) if before.vehicle == after.vehicle => {
                    frame.pose.dir_to_world(before.position - after.position)
                }
                _ => start - player.position,
            };
        }

        // The step is final: record what it predicts and queue it for the server, which takes
        // its inventory actions along
        input.predicted = player.movement_state();
        moves.write(LocalPlayerMoved {
            from,
            to: input.predicted,
            through_portal: outcome.turned.is_some(),
        });
        tick_buffer.queue(input.clone());
        // The frame's steps after a portal look the way the player came out of it, from its eyes
        // there, as the next frame's camera does: not on along the way it went in. Those the
        // server made up keep the last input's camera, as it does
        if outcome.turned.is_some() || outcome.crossed.is_some() {
            own.camera = player.camera_transform;
        }
    }
    frame_inputs.0.predicted = own.predicted;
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
