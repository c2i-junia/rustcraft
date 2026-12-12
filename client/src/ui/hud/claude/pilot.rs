//! Claude holds the hand of the local player (`ClaudeNews::Piloting`), in a world of the player's
//! own: each fixed step plays the inputs of the last frame Claude sent (`ClaudeNews::Pilot`) in
//! place of the keys and the mouse, the camera turning as Claude looks and the hotbar following,
//! and a banner says so at the top of the screen.
//!
//! The input the client simulates is the one it sends, with its own numbers and times (`seq`,
//! `time_ms`, `sim_tick`...): the prediction plays Claude's moves as it plays the player's, with
//! no correction. What a frame does once (the inventory actions, a cast, the presses of `Glide`
//! and `ToggleFlyMode`) is played once, in the first step after it came; when no frame came for
//! `STALE_STEPS` steps, the player stands still rather than go on holding keys.
//!
//! The player takes the hand back with any input of its own, sent as `ClaudeOrder::TakeBack` and
//! applied at once, without waiting for the server (`takes_back`):
//! - a key pressed or a mouse button clicked over the game, Escape included, or the wheel turned;
//! - but not the keys that open Claude's drawer (`TalkToClaude`, `OpenThreads`) and the chat: the
//!   player may talk to Claude while it plays;
//! - nor anything while a dialog is open or a text field has the focus (`UIMode` not `Closed`, in
//!   this frame or the one before): the keys type and the clicks go to the dialog;
//! - a movement of the mouse only past `NUDGE_PX` pixels within about `NUDGE_FADE_SECS`: a nudge
//!   of the desk does not take it back.

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::claude::ClaudeOrder;
use shared::messages::{NetworkAction, PlayerFrameInput};
use shared::players::inventory::InventoryAction;
use shared::players::movement::Look;
use shared::players::spells::SpellCast;
use shared::players::ViewMode;

use super::builders::CLAUDE_ORANGE;
use super::text;
use crate::camera::frame_look;
use crate::camera::CameraController;
use crate::i18n::tr;
use crate::input::data::GameAction;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::sim_clock::SimClock;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::hotbar::Hotbar;
use crate::ui::hud::UIMode;
use crate::ui::theme;

/// The steps a frame of Claude's is played for, when no other came after it, before the player
/// stands still: a little more than the jitter of the frames, one per tick of the server.
pub const STALE_STEPS: u32 = 3;
/// How far the mouse moves, in pixels, within about `NUDGE_FADE_SECS`, before it takes the hand
/// back: a hand that turns the view, not a nudge of the desk.
pub const NUDGE_PX: f32 = 48.0;
/// How fast the movements of the mouse fade from the sum compared with `NUDGE_PX`.
pub const NUDGE_FADE_SECS: f32 = 0.25;

/// The actions of a frame that happen on a press, played once.
const PRESSES: [NetworkAction; 2] = [NetworkAction::Glide, NetworkAction::ToggleFlyMode];

/// The keys that do not take the hand back: those that open Claude's drawer and the chat.
const FREE_ACTIONS: [GameAction; 3] = [
    GameAction::TalkToClaude,
    GameAction::OpenThreads,
    GameAction::OpenChat,
];

/// Whether Claude holds the hand of the local player, and the last frame it played.
#[derive(Resource, Debug, Default)]
pub struct ClaudePilot {
    holds: bool,
    /// The last frame, without what it does once.
    last: Option<PlayerFrameInput>,
    /// What the frames since the last step do once.
    once: Once,
    /// The steps played since the last frame came.
    idle_steps: u32,
}

/// What the frames of Claude do once, until a step plays it.
#[derive(Debug, Default)]
struct Once {
    presses: HashSet<NetworkAction>,
    inventory_actions: Vec<InventoryAction>,
    cast: Option<SpellCast>,
}

/// What a step plays of Claude's hand.
#[derive(Debug, Clone, PartialEq)]
pub struct Piloted {
    /// The actions held, and those that happen once with this step.
    pub inputs: HashSet<NetworkAction>,
    /// Where Claude looks, as the rotation of the look; none before its first frame.
    pub look: Option<Quat>,
    /// The hotbar slot; none before its first frame.
    pub hotbar_slot: Option<u32>,
    pub inventory_actions: Vec<InventoryAction>,
    pub cast: Option<SpellCast>,
}

impl ClaudePilot {
    /// Whether Claude holds the hand.
    pub fn holds(&self) -> bool {
        self.holds
    }

    /// Claude takes the hand (`true`) or gives it back.
    pub fn set(&mut self, holds: bool) {
        if holds != self.holds {
            *self = Self { holds, ..default() };
        }
    }

    /// Takes a frame of Claude's, ignored unless it holds the hand.
    pub fn receive(&mut self, mut frame: PlayerFrameInput) {
        if !self.holds {
            return;
        }
        for press in PRESSES {
            if frame.inputs.remove(&press) {
                self.once.presses.insert(press);
            }
        }
        self.once
            .inventory_actions
            .append(&mut frame.inventory_actions);
        // a cast not played yet stays the one played
        self.once.cast = self.once.cast.take().or(frame.cast.take());
        self.last = Some(frame);
        self.idle_steps = 0;
    }

    /// The player takes the hand back: the frames are no longer played, from now.
    pub fn take_back(&mut self) {
        self.set(false);
    }

    /// What the frame of the game, which runs `steps` fixed steps, plays of Claude's hand; none
    /// when Claude does not hold it. What happens once is given once.
    pub fn step(&mut self, steps: u32) -> Option<Piloted> {
        if !self.holds {
            return None;
        }
        let fresh = self.idle_steps < STALE_STEPS;
        let once = std::mem::take(&mut self.once);
        let mut inputs = match &self.last {
            Some(last) if fresh => last.inputs.clone(),
            // no frame yet, or none for a while: the player stands still
            _ => HashSet::default(),
        };
        inputs.extend(once.presses);
        self.idle_steps = self.idle_steps.saturating_add(steps.max(1));
        Some(Piloted {
            inputs,
            look: self.last.as_ref().map(|last| last.camera.rotation),
            hotbar_slot: self.last.as_ref().map(|last| last.hotbar_slot),
            inventory_actions: once.inventory_actions,
            cast: once.cast,
        })
    }
}

/// What the player did with its keys and mouse in a frame, as far as taking the hand back goes.
#[derive(Debug, Default, Clone, Copy)]
pub struct OwnInput {
    /// Whether no dialog was open nor any text field focused, in this frame and the one before.
    pub over_the_game: bool,
    /// Whether a key was pressed that is not one of the free ones (`FREE_ACTIONS`).
    pub key: bool,
    /// Whether a mouse button was pressed, or the wheel turned.
    pub click: bool,
    /// How far the mouse moved lately, faded (`fade_motion`), in pixels.
    pub motion_px: f32,
}

/// Whether the player's own input takes the hand back from Claude.
pub fn takes_back(own: OwnInput) -> bool {
    own.over_the_game && (own.key || own.click || own.motion_px > NUDGE_PX)
}

/// The sum of the movements of the mouse, `sum` faded over `dt_secs` and the movement of this
/// frame added.
pub fn fade_motion(sum: f32, moved_px: f32, dt_secs: f32) -> f32 {
    sum * (-dt_secs.max(0.0) / NUDGE_FADE_SECS).exp() + moved_px
}

/// The banner shown while Claude holds the hand.
#[derive(Component)]
pub struct PilotBanner;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<ClaudePilot>()
        .add_systems(OnExit(GameState::Game), |mut pilot: ResMut<ClaudePilot>| {
            pilot.set(false);
        })
        .add_systems(
            Update,
            (
                take_back_on_own_input
                    .after(super::receive_news)
                    .before(crate::player::update_frame_inputs_system),
                play_the_hand
                    .after(crate::player::update_frame_inputs_system)
                    .run_if(crate::player::local_player_is_simulated),
            )
                .in_set(GameSet::Input)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(
            Update,
            show_banner
                .after(take_back_on_own_input)
                .run_if(in_state(GameState::Game)),
        );
}

/// The keys, buttons and moves of the mouse of the player.
#[derive(SystemParam)]
struct Hands<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    buttons: Res<'w, ButtonInput<MouseButton>>,
    motion: MessageReader<'w, 's, MouseMotion>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    key_map: Res<'w, KeyMap>,
    ui_mode: Res<'w, UIMode>,
    time: Res<'w, Time>,
}

/// Sends `ClaudeOrder::TakeBack` and stops playing Claude's frames at the first input of the
/// player's own (`takes_back`).
fn take_back_on_own_input(
    mut hands: Hands,
    mut pilot: ResMut<ClaudePilot>,
    mut client: Option<ResMut<RenetClient>>,
    mut closed_before: Local<bool>,
    mut motion_sum: Local<f32>,
) {
    let closed = *hands.ui_mode == UIMode::Closed;
    let over_the_game = closed && *closed_before;
    *closed_before = closed;
    let moved: f32 = hands
        .motion
        .read()
        .map(|motion| motion.delta.length())
        .sum();
    let scrolled = hands.wheel.read().count() > 0;
    if !pilot.holds() {
        *motion_sum = 0.0;
        return;
    }
    *motion_sum = if over_the_game {
        fade_motion(*motion_sum, moved, hands.time.delta_secs())
    } else {
        0.0
    };
    let free: Vec<KeyCode> = FREE_ACTIONS
        .iter()
        .filter_map(|action| hands.key_map.map.get(action))
        .flatten()
        .copied()
        .collect();
    let own = OwnInput {
        over_the_game,
        key: hands.keys.get_just_pressed().any(|key| !free.contains(key)),
        click: hands.buttons.get_just_pressed().next().is_some() || scrolled,
        motion_px: *motion_sum,
    };
    if takes_back(own) {
        pilot.take_back();
        *motion_sum = 0.0;
        super::send_order(client.as_deref_mut(), &ClaudeOrder::TakeBack);
    }
}

/// Puts Claude's hand in the input of the frame, in place of the player's keys (which
/// `player_movement_system` and `handle_block_interactions` leave out while it holds it), and
/// turns the camera and the hotbar as it does.
fn play_the_hand(
    mut pilot: ResMut<ClaudePilot>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    clock: Option<Res<SimClock>>,
    mut cameras: Query<(&mut CameraController, &mut Transform), With<Camera>>,
    mut hotbars: Query<&mut Hotbar>,
    view_mode: Res<ViewMode>,
) {
    let steps = clock.map_or(1, |clock| clock.steps().max(1));
    let Some(hand) = pilot.step(steps) else {
        return;
    };
    let input = &mut frame_inputs.0;
    input.inputs = hand.inputs;
    input.inventory_actions.extend(hand.inventory_actions);
    if hand.cast.is_some() {
        input.cast = hand.cast;
    }
    if let Some(look) = hand.look {
        // the camera stays where the player's eyes are; it looks where Claude does
        input.camera.rotation = look;
        let upright = Look::upright(look, false);
        for (mut controller, mut camera) in &mut cameras {
            let turned = frame_look(controller.gravity, upright);
            controller.angle_x = turned.yaw;
            controller.angle_y = turned.pitch;
            // the aim of this frame reads the camera before `camera_control_system` places it
            camera.rotation = view_mode.look(&Transform::from_rotation(look)).rotation;
        }
    }
    if let Some(slot) = hand.hotbar_slot {
        input.hotbar_slot = slot;
        for mut hotbar in &mut hotbars {
            if hotbar.selected != slot {
                hotbar.selected = slot;
            }
        }
    }
}

/// Shows the banner while Claude holds the hand, and takes it away once it gave it back.
fn show_banner(
    pilot: Res<ClaudePilot>,
    banners: Query<Entity, With<PilotBanner>>,
    assets: Res<AssetServer>,
    mut commands: Commands,
) {
    match (pilot.holds(), banners.iter().next()) {
        (true, None) => spawn_banner(&mut commands, &assets),
        (false, Some(_)) => {
            for banner in &banners {
                commands.entity(banner).despawn();
            }
        }
        _ => {}
    }
}

fn spawn_banner(commands: &mut Commands, assets: &AssetServer) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    // across the top of the screen, clear of the badges at the right
    let holder = commands
        .spawn((
            Pickable::IGNORE,
            DespawnOnExit(GameState::Game),
            PilotBanner,
            Node {
                position_type: PositionType::Absolute,
                top: px(theme::space_l() * 2.0),
                width: percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .id();
    let banner = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                padding: UiRect::axes(px(theme::space_m()), px(theme::space_s())),
                column_gap: px(theme::space_s()),
                align_items: AlignItems::Center,
                border: UiRect::left(px(3.0)),
                ..default()
            },
            BackgroundColor(theme::panel().with_alpha(0.85)),
            BorderColor::all(CLAUDE_ORANGE),
            ChildOf(holder),
        ))
        .id();
    commands.spawn((
        Pickable::IGNORE,
        Node {
            width: px(10.0),
            height: px(10.0),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(CLAUDE_ORANGE),
        ChildOf(banner),
    ));
    let words = commands
        .spawn((
            Pickable::IGNORE,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(2.0),
                ..default()
            },
            ChildOf(banner),
        ))
        .id();
    commands.spawn((
        Pickable::IGNORE,
        text(
            tr("claude.pilot.title"),
            font.clone(),
            theme::font_s(),
            theme::text(),
        ),
        ChildOf(words),
    ));
    commands.spawn((
        Pickable::IGNORE,
        text(
            tr("claude.pilot.take_back"),
            font,
            theme::font_s() * 0.85,
            theme::muted(),
        ),
        ChildOf(words),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(actions: &[NetworkAction], yaw: f32, slot: u32) -> PlayerFrameInput {
        PlayerFrameInput {
            inputs: actions.iter().cloned().collect(),
            camera: Transform::from_rotation(Quat::from_rotation_y(yaw)),
            hotbar_slot: slot,
            ..default()
        }
    }

    fn holding() -> ClaudePilot {
        let mut pilot = ClaudePilot::default();
        pilot.set(true);
        pilot
    }

    #[test]
    fn frames_are_played_only_while_claude_holds_the_hand() {
        let mut pilot = ClaudePilot::default();
        pilot.receive(frame(&[NetworkAction::MoveForward], 0.0, 0));
        assert_eq!(pilot.step(1), None, "a frame before the hand is ignored");

        pilot.set(true);
        pilot.receive(frame(&[NetworkAction::MoveForward], 1.0, 3));
        let hand = pilot.step(1).unwrap();
        assert!(hand.inputs.contains(&NetworkAction::MoveForward));
        assert_eq!(hand.look, Some(Quat::from_rotation_y(1.0)));
        assert_eq!(hand.hotbar_slot, Some(3));

        pilot.set(false);
        assert_eq!(pilot.step(1), None);
        pilot.receive(frame(&[NetworkAction::MoveForward], 0.0, 0));
        pilot.set(true);
        let hand = pilot.step(1).unwrap();
        assert!(hand.inputs.is_empty(), "a frame given back is forgotten");
    }

    #[test]
    fn what_a_frame_does_once_is_played_once() {
        let mut pilot = holding();
        let mut first = frame(&[NetworkAction::MoveForward, NetworkAction::Glide], 0.0, 0);
        first.inventory_actions = vec![InventoryAction::Close];
        pilot.receive(first);
        let hand = pilot.step(1).unwrap();
        assert!(hand.inputs.contains(&NetworkAction::Glide));
        assert_eq!(hand.inventory_actions.len(), 1);

        let again = pilot.step(1).unwrap();
        assert!(again.inputs.contains(&NetworkAction::MoveForward), "held");
        assert!(!again.inputs.contains(&NetworkAction::Glide));
        assert!(again.inventory_actions.is_empty());
    }

    #[test]
    fn the_inventory_actions_of_frames_between_two_steps_are_all_played() {
        let mut pilot = holding();
        for _ in 0..2 {
            let mut f = frame(&[], 0.0, 0);
            f.inventory_actions = vec![InventoryAction::Close];
            pilot.receive(f);
        }
        assert_eq!(pilot.step(1).unwrap().inventory_actions.len(), 2);
    }

    #[test]
    fn the_player_stands_still_when_the_frames_stop() {
        let mut pilot = holding();
        pilot.receive(frame(&[NetworkAction::MoveForward], 0.5, 2));
        for _ in 0..STALE_STEPS {
            assert!(!pilot.step(1).unwrap().inputs.is_empty());
        }
        let stale = pilot.step(1).unwrap();
        assert!(stale.inputs.is_empty(), "no key held without frames");
        assert_eq!(
            stale.look,
            Some(Quat::from_rotation_y(0.5)),
            "it keeps looking"
        );

        // and moves again with the next frame
        pilot.receive(frame(&[NetworkAction::MoveForward], 0.5, 2));
        assert!(!pilot.step(1).unwrap().inputs.is_empty());
    }

    #[test]
    fn a_frame_of_several_steps_counts_them_all_towards_standing_still() {
        let mut pilot = holding();
        pilot.receive(frame(&[NetworkAction::MoveForward], 0.0, 0));
        assert!(!pilot.step(STALE_STEPS).unwrap().inputs.is_empty());
        assert!(pilot.step(1).unwrap().inputs.is_empty());
    }

    #[test]
    fn the_player_stands_still_before_the_first_frame() {
        let mut pilot = holding();
        let hand = pilot.step(1).unwrap();
        assert!(hand.inputs.is_empty());
        assert_eq!(hand.look, None, "the camera stays the player's");
    }

    #[test]
    fn taking_the_hand_back_stops_the_frames_at_once() {
        let mut pilot = holding();
        pilot.receive(frame(&[NetworkAction::MoveForward], 0.0, 0));
        pilot.take_back();
        assert!(!pilot.holds());
        assert_eq!(pilot.step(1), None);
        pilot.receive(frame(&[NetworkAction::MoveForward], 0.0, 0));
        assert_eq!(pilot.step(1), None, "frames still on the way are ignored");
    }

    #[test]
    fn a_key_a_click_or_a_hand_on_the_mouse_takes_the_hand_back_over_the_game_only() {
        let over = OwnInput {
            over_the_game: true,
            ..default()
        };
        assert!(!takes_back(over), "nothing done");
        assert!(takes_back(OwnInput { key: true, ..over }));
        assert!(takes_back(OwnInput {
            click: true,
            ..over
        }));
        assert!(takes_back(OwnInput {
            motion_px: NUDGE_PX * 2.0,
            ..over
        }));
        assert!(!takes_back(OwnInput {
            motion_px: NUDGE_PX / 4.0,
            ..over
        }));
        // typing in a field, or clicking in a dialog
        let in_a_dialog = OwnInput {
            over_the_game: false,
            key: true,
            click: true,
            motion_px: NUDGE_PX * 2.0,
        };
        assert!(!takes_back(in_a_dialog));
    }

    #[test]
    fn small_nudges_of_the_mouse_fade_instead_of_adding_up() {
        let frame = 1.0 / 60.0;
        let mut sum = 0.0;
        // a pixel now and then, for a long while
        for _ in 0..600 {
            sum = fade_motion(sum, 0.2, frame);
        }
        assert!(sum < NUDGE_PX, "{sum}");
        // a hand turning the view
        let mut sum = 0.0;
        for _ in 0..10 {
            sum = fade_motion(sum, NUDGE_PX / 5.0, frame);
        }
        assert!(sum > NUDGE_PX, "{sum}");
    }

    #[test]
    fn the_keys_of_claude_and_of_the_chat_are_free_and_bound() {
        let map = crate::input::keyboard::default_bindings();
        for action in FREE_ACTIONS {
            assert!(map.map.get(&action).is_some_and(|keys| !keys.is_empty()));
        }
    }
}
