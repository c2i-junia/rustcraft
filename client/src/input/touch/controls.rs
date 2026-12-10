//! The fingers on the screen and what each one does: in the game, the joystick, the look with
//! its taps and long presses, and the buttons; in a dialog, the mouse; over a list, its scroll.
//!
//! A finger presses the keys the `KeyMap` binds to its actions and the mouse buttons, in
//! `ButtonInput`, turns the camera by `MouseMotion`, and moves the mouse of picking by
//! `PointerInput`: the game reads it as it reads a keyboard and a mouse. It never writes the
//! messages of a key or a button, which picking would read too: a finger already presses what it
//! touches through picking. What a finger held is let go when it lifts, when a dialog opens or
//! closes, when the game is left and when the keyboard and the mouse take over.

use bevy::{
    camera::RenderTarget,
    ecs::system::SystemParam,
    input::{
        mouse::MouseMotion,
        touch::{TouchInput, TouchPhase},
    },
    math::bounding::Aabb3d,
    picking::pointer::{Location, PointerAction, PointerId, PointerInput},
    prelude::*,
    ui_widgets::{Button as UiButton, ScrollArea, Scrollbar, Slider},
    window::{PrimaryWindow, WindowRef},
};
use shared::players::{blocks::aim, inventory::OFFHAND_SLOT, melee, Player, ViewMode};
use shared::world::{aabb_ray_hit, ItemId};
use web_time::Duration;

use super::gesture::{self, Press, SLOP_VH, STICK_RADIUS_VH};
use super::overlay::{Press as ButtonPress, TouchButton};
use super::{ActiveInput, Mode, TouchCursor};
use crate::camera::CameraController;
use crate::constants::MAX_HOTBAR_SLOTS;
use crate::input::data::GameAction;
use crate::mob::Mob;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameState, KeyMap};
use crate::ui::hud::active_accessory::ActiveAccessorySlot;
use crate::ui::hud::hotbar::{Hotbar, HOTBAR_KEYS};
use crate::ui::hud::{InventoryCell, UIMode};
use crate::world::ClientWorldMap;

/// How far the camera turns for a finger dragged over the look side: pixels of the motion of the
/// mouse for a logical pixel of the window, which the mouse sensitivity of the settings then
/// turns into an angle, as for a mouse.
const LOOK_SCALE: f32 = 1.6;
/// The share of the window's width, from its left edge, where a thumb that lands holds the
/// joystick; elsewhere a finger looks.
const STICK_ZONE: f32 = 0.4;

/// The fingers on the screen, what each does, and what they hold down.
#[derive(Resource, Default)]
pub struct Fingers {
    fingers: Vec<Finger>,
    mode: Mode,
    /// Whether the player sneaks, Sneak tapped once on foot.
    sneaking: bool,
    /// Whether the group of More shows.
    more_open: bool,
    /// The keys and the buttons the fingers held down in the last frame.
    keys: Vec<KeyCode>,
    buttons: Vec<MouseButton>,
    /// Where the finger that plays the mouse in a dialog put it last.
    pointer: Option<Vec2>,
}

impl Fingers {
    /// Where the fingers play, as of this frame.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Whether Sneak is on.
    pub fn sneaking(&self) -> bool {
        self.sneaking
    }

    /// Whether the group of More shows.
    pub fn more_open(&self) -> bool {
        self.more_open
    }

    /// Where the thumb on the joystick landed, its middle, and where it is now, in logical
    /// pixels of the window.
    pub fn stick(&self) -> Option<(Vec2, Vec2)> {
        self.fingers
            .iter()
            .find(|finger| finger.role == Role::Stick)
            .map(|finger| (finger.start, finger.position))
    }

    /// Whether a finger holds `button`.
    pub fn holds(&self, button: TouchButton) -> bool {
        self.fingers
            .iter()
            .any(|finger| finger.role == Role::Button(button))
    }

    fn has(&self, wanted: impl Fn(&Role) -> bool) -> bool {
        self.fingers.iter().any(|finger| wanted(&finger.role))
    }
}

/// A finger on the screen.
struct Finger {
    id: u64,
    /// Where it landed, and where it is, in logical pixels of the window.
    start: Vec2,
    position: Vec2,
    /// When it landed, on the real clock, and the frames it was seen down in.
    landed: Duration,
    frames: u32,
    /// How far from where it landed it went at most.
    travel: f32,
    role: Role,
    /// Whether it pressed a mouse button in this frame: the mouse stays where it landed for it.
    pressed_now: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// Does nothing until let go: it landed before the mode changed, on a widget that picking
    /// presses, on the hotbar, or beyond the fingers its mode takes.
    Idle,
    /// The joystick, its middle where the thumb landed.
    Stick,
    /// The look: a drag turns the camera, a tap clicks, a long press holds a button.
    Look {
        press: Press,
        held: Option<MouseButton>,
    },
    Button(TouchButton),
    /// The mouse, in a dialog: a tap is a left click, a long press holds the right button, a
    /// drag holds the left one, or scrolls the list it landed on, `scroll`, when along it.
    Pointer {
        press: Press,
        held: Option<MouseButton>,
        scroll: Option<Entity>,
        scrolling: bool,
    },
    /// Out of the game: a drag along the list it landed on scrolls it.
    Scroll {
        area: Option<Entity>,
        scrolling: bool,
    },
}

/// What a finger needs to know of the game to decide what it does.
#[derive(SystemParam)]
pub(super) struct Context<'w, 's> {
    active: Res<'w, ActiveInput>,
    state: Option<Res<'w, State<GameState>>>,
    ui_mode: Option<Res<'w, UIMode>>,
    time: Res<'w, Time<Real>>,
    window: Query<'w, 's, (Entity, &'static Window), With<PrimaryWindow>>,
    ui_scale: Res<'w, UiScale>,
    key_map: Option<Res<'w, KeyMap>>,
}

impl Context<'_, '_> {
    /// The key of `action`: the first the player bound it to.
    fn key(&self, action: GameAction) -> Option<KeyCode> {
        self.key_map.as_ref()?.map.get(&action)?.first().copied()
    }
}

/// What a finger lands on, in physical pixels of the window.
#[derive(SystemParam)]
pub(super) struct Targets<'w, 's> {
    buttons: Query<
        'w,
        's,
        (
            &'static TouchButton,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
    accessory: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        With<ActiveAccessorySlot>,
    >,
    cells: Query<
        'w,
        's,
        (
            &'static InventoryCell,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
    widgets: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        With<UiButton>,
    >,
    areas: Query<
        'w,
        's,
        (
            Entity,
            &'static Node,
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        With<ScrollArea>,
    >,
    grips: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
        ),
        Or<(With<Slider>, With<Scrollbar>)>,
    >,
}

/// Whether the shown node holds `point`.
fn holds(
    (node, transform, visible): (&ComputedNode, &UiGlobalTransform, &InheritedVisibility),
    point: Vec2,
) -> bool {
    visible.get() && node.contains_point(*transform, point)
}

impl Targets<'_, '_> {
    /// The button of the touch controls shown at `point`, the slot of the active accessory being
    /// its button.
    fn button(&self, point: Vec2) -> Option<TouchButton> {
        self.buttons
            .iter()
            .find(|(_, node, transform, visible)| holds((node, transform, visible), point))
            .map(|(kind, ..)| *kind)
            .or_else(|| {
                self.accessory
                    .iter()
                    .any(|node| holds(node, point))
                    .then_some(TouchButton::Accessory)
            })
    }

    /// The slot of the hotbar at `point`.
    fn hotbar_slot(&self, point: Vec2) -> Option<u32> {
        self.cells
            .iter()
            .find(|(cell, node, transform, visible)| {
                cell.id < MAX_HOTBAR_SLOTS && holds((node, transform, visible), point)
            })
            .map(|(cell, ..)| cell.id)
    }

    /// Whether a widget that picking presses is at `point`: a button of a panel over the game.
    fn widget(&self, point: Vec2) -> bool {
        self.widgets.iter().any(|node| holds(node, point))
    }

    /// The innermost list that scrolls up and down at `point`; none on a slider or a scrollbar,
    /// which a drag moves.
    fn scroll_area(&self, point: Vec2) -> Option<Entity> {
        if self.grips.iter().any(|node| holds(node, point)) {
            return None;
        }
        self.areas
            .iter()
            .filter(|(_, style, node, transform, visible)| {
                style.overflow.y == OverflowAxis::Scroll && holds((node, transform, visible), point)
            })
            .min_by(|a, b| {
                let area = |node: &ComputedNode| node.size().x * node.size().y;
                area(a.2).total_cmp(&area(b.2))
            })
            .map(|(entity, ..)| entity)
    }
}

/// What the local player holds, and what it aims at.
#[derive(SystemParam)]
pub(super) struct Aim<'w, 's> {
    player: Query<'w, 's, (&'static Player, &'static Transform), With<CurrentPlayerMarker>>,
    camera:
        Query<'w, 's, &'static Transform, (With<CameraController>, Without<CurrentPlayerMarker>)>,
    mobs: Query<
        'w,
        's,
        (&'static Mob, &'static Transform),
        (Without<CameraController>, Without<CurrentPlayerMarker>),
    >,
    others: Query<'w, 's, &'static Player, Without<CurrentPlayerMarker>>,
    hotbar: Query<'w, 's, &'static Hotbar>,
    world: Option<Res<'w, ClientWorldMap>>,
    view_mode: Option<Res<'w, ViewMode>>,
    viewfinder: Option<Res<'w, crate::photo::Viewfinder>>,
}

impl Aim<'_, '_> {
    /// The items in the main hand and in the off hand.
    fn hands(&self) -> (Option<ItemId>, Option<ItemId>) {
        let Ok((player, _)) = self.player.single() else {
            return (None, None);
        };
        let selected = self.hotbar.single().map_or(0, |hotbar| hotbar.selected);
        let item = |slot| player.inventory.inner.get(&slot).map(|stack| stack.item_id);
        (item(selected), item(OFFHAND_SLOT))
    }

    fn flying(&self) -> bool {
        self.player
            .single()
            .is_ok_and(|(player, _)| player.is_flying)
    }

    fn viewfinder_raised(&self) -> bool {
        self.viewfinder
            .as_ref()
            .is_some_and(|viewfinder| viewfinder.raised())
    }

    /// The button a tap clicks now (`gesture::tap_button`).
    fn tap_button(&self) -> MouseButton {
        gesture::tap_button(self.aims_creature(), self.viewfinder_raised())
    }

    /// The button a long press holds now (`gesture::long_press_button`).
    fn long_press_button(&self) -> MouseButton {
        let (main, off) = self.hands();
        gesture::long_press_button(
            gesture::used_by_holding(main, off),
            self.viewfinder_raised(),
        )
    }

    /// Whether the crosshair is on a mob or another player within the reach of a blow, before
    /// the block aimed at: what a left click strikes (`player::interactions`).
    fn aims_creature(&self) -> bool {
        let (Ok((player, at)), Ok(camera), Some(world), Some(view_mode)) = (
            self.player.single(),
            self.camera.single(),
            self.world.as_deref(),
            self.view_mode.as_deref(),
        ) else {
            return false;
        };
        let look = view_mode.look(camera);
        let eye = match *view_mode {
            ViewMode::FirstPerson => look.translation,
            ViewMode::ThirdPerson | ViewMode::ThirdPersonFront => at.translation,
        };
        let (main, _) = self.hands();
        let block =
            aim(&world.blocks, &look, &at.translation, *view_mode, main).map(|target| target.bbox);
        let (origin, direction) = (eye, look.forward().as_vec3());
        let distance = |hitbox: &Aabb3d| {
            aabb_ray_hit(hitbox, &origin, &direction, &direction.recip())
                .map(|(hit, _)| hit.distance(origin))
        };
        let block = block.as_ref().and_then(distance);
        let reach = melee::reach(main);
        let riding = player.riding.as_ref().map(|riding| riding.mob);
        self.mobs
            .iter()
            .filter(|(mob, _)| !mob.kind.is_projectile() && Some(mob.id) != riding)
            .map(|(mob, at)| (at.translation, mob.kind.size() * mob.scale))
            .chain(
                self.others
                    .iter()
                    .filter(|other| !other.is_dead())
                    .map(|other| {
                        let size = Vec3::new(other.width, other.height, other.width);
                        (other.position, size)
                    }),
            )
            .filter_map(|(centre, size)| distance(&Aabb3d::new(centre, size / 2.0)))
            .any(|hit| hit <= reach && block.is_none_or(|block| hit < block))
    }
}

/// What the game reads of the fingers.
#[derive(SystemParam)]
pub(super) struct Outputs<'w> {
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    mouse: ResMut<'w, ButtonInput<MouseButton>>,
    motion: MessageWriter<'w, MouseMotion>,
    pointer: MessageWriter<'w, PointerInput>,
    cursor: ResMut<'w, TouchCursor>,
}

/// What the fingers press for this frame only, then let go.
#[derive(Default)]
struct Taps {
    keys: Vec<KeyCode>,
    buttons: Vec<MouseButton>,
    /// Where the mouse goes for a tap in a dialog, its finger lifted.
    pointer: Option<Vec2>,
}

/// Follows the fingers: gives each one landing its role, moves them, lets them go, and presses
/// what they hold. Runs after Bevy read the inputs of the frame, and before picking reads the
/// mouse a finger moved in a dialog.
pub(super) fn drive_fingers(
    mut touches: MessageReader<TouchInput>,
    mut fingers: ResMut<Fingers>,
    context: Context,
    targets: Targets,
    aim: Aim,
    mut scrolls: Query<(&Node, &ComputedNode, &mut ScrollPosition), With<ScrollArea>>,
    mut out: Outputs,
) {
    let fingers = &mut *fingers;
    let mode = Mode::of(
        *context.active,
        context.state.as_deref(),
        context.ui_mode.as_deref(),
    );
    if mode != fingers.mode {
        // what the fingers did belongs to the mode they landed in
        for finger in &mut fingers.fingers {
            finger.role = Role::Idle;
        }
        fingers.mode = mode;
        fingers.pointer = None;
        if mode != Mode::Play {
            fingers.more_open = false;
        }
        if matches!(mode, Mode::Off | Mode::Menu) {
            fingers.sneaking = false;
        }
        // what follows the cursor follows the mouse again, or nothing
        if mode != Mode::Dialog && out.cursor.0.is_some() {
            out.cursor.0 = None;
        }
    }
    let Ok((window_entity, window)) = context.window.single() else {
        touches.clear();
        return;
    };
    let height = window.height();
    let slop = SLOP_VH / 100.0 * height;
    let ui_scale = context.ui_scale.0.max(0.01);
    let now = context.time.elapsed();
    let mut taps = Taps::default();
    let mut look = Vec2::ZERO;
    // the fingers that began to scroll a list in this frame: picking forgets their press
    let mut scrolled: Vec<(u64, Vec2)> = Vec::new();
    let mut scroll = |area: Option<Entity>, by: Vec2| {
        if let Some(Ok((node, computed, mut position))) = area.map(|area| scrolls.get_mut(area)) {
            let visible = computed.size() * computed.inverse_scale_factor();
            let content = computed.content_size() * computed.inverse_scale_factor();
            let max = (content - visible).max(Vec2::ZERO);
            if node.overflow.y == OverflowAxis::Scroll {
                let y = (position.y - by.y / ui_scale).clamp(0.0, max.y);
                if position.y != y {
                    position.y = y;
                }
            }
        }
    };

    for finger in &mut fingers.fingers {
        finger.pressed_now = false;
    }
    for touch in touches.read() {
        let index = fingers
            .fingers
            .iter()
            .position(|finger| finger.id == touch.id);
        if touch.phase == TouchPhase::Started {
            if let Some(index) = index {
                fingers.fingers.remove(index);
            }
            let role = land(
                fingers,
                mode,
                touch.position,
                window,
                &targets,
                &aim,
                &context,
                &mut taps,
            );
            fingers.fingers.push(Finger {
                id: touch.id,
                start: touch.position,
                position: touch.position,
                landed: now,
                frames: 0,
                travel: 0.0,
                role,
                pressed_now: false,
            });
            continue;
        }
        let Some(index) = index else {
            continue;
        };
        let finger = &mut fingers.fingers[index];
        let delta = touch.position - finger.position;
        finger.position = touch.position;
        finger.travel = finger.travel.max(finger.position.distance(finger.start));
        let along = finger.position - finger.start;
        match &mut finger.role {
            Role::Look { press, .. } => {
                look += delta;
                *press = press.advance(Duration::ZERO, 0, finger.travel, slop);
            }
            Role::Pointer {
                press,
                held,
                scroll: area,
                scrolling,
            } => {
                if *scrolling {
                    scroll(*area, delta);
                } else if *press == Press::Pending && finger.travel > slop {
                    *press = Press::Dragged;
                    if area.is_some() && along.y.abs() >= along.x.abs() {
                        // the list follows the finger from where it landed
                        *scrolling = true;
                        scroll(*area, along);
                        scrolled.push((touch.id, touch.position));
                    } else {
                        *held = Some(MouseButton::Left);
                        finger.pressed_now = true;
                    }
                }
            }
            Role::Scroll { area, scrolling } => {
                if *scrolling {
                    scroll(*area, delta);
                } else if finger.travel > slop && along.y.abs() >= along.x.abs() {
                    *scrolling = true;
                    scroll(*area, along);
                    scrolled.push((touch.id, touch.position));
                }
            }
            _ => {}
        }
        if matches!(touch.phase, TouchPhase::Ended | TouchPhase::Canceled) {
            let finger = fingers.fingers.remove(index);
            if touch.phase == TouchPhase::Ended {
                lift(&finger, &aim, &mut taps);
            }
        }
    }

    // A finger held still long enough holds a button
    for finger in &mut fingers.fingers {
        finger.frames += 1;
        let held_for = now.saturating_sub(finger.landed);
        match &mut finger.role {
            Role::Look { press, held } => {
                let was = *press;
                *press = press.advance(held_for, finger.frames, finger.travel, slop);
                if was != Press::Long && *press == Press::Long {
                    *held = Some(aim.long_press_button());
                }
            }
            Role::Pointer {
                press,
                held,
                scrolling: false,
                ..
            } => {
                let was = *press;
                *press = press.advance(held_for, finger.frames, finger.travel, slop);
                if was != Press::Long && *press == Press::Long {
                    *held = Some(MouseButton::Right);
                    finger.pressed_now = true;
                }
            }
            _ => {}
        }
    }

    // What the fingers hold down
    let flying = aim.flying();
    if flying {
        fingers.sneaking = false;
    }
    let radius = STICK_RADIUS_VH / 100.0 * height;
    let mut keys: Vec<GameAction> = Vec::new();
    let mut buttons: Vec<MouseButton> = Vec::new();
    for finger in &fingers.fingers {
        match finger.role {
            Role::Stick => {
                let offset = finger.position - finger.start;
                keys.extend(gesture::stick_actions(offset, radius));
                if gesture::stick_sprints(offset, radius) {
                    keys.push(GameAction::Sprint);
                }
            }
            Role::Look {
                held: Some(button), ..
            }
            | Role::Pointer {
                held: Some(button), ..
            } => buttons.push(button),
            Role::Button(kind) => match kind.press() {
                ButtonPress::Held(action) => keys.push(action),
                // in flight, Sneak is held to fly down
                ButtonPress::Own if kind == TouchButton::Sneak && flying => {
                    keys.push(GameAction::FlyDown);
                }
                _ => {}
            },
            _ => {}
        }
    }
    if mode == Mode::Play && fingers.sneaking {
        keys.push(GameAction::FlyDown);
    }
    let keys: Vec<KeyCode> = keys
        .into_iter()
        .filter_map(|action| context.key(action))
        .collect();
    press(&mut fingers.keys, keys, &taps.keys, &mut out.keys);
    press(&mut fingers.buttons, buttons, &taps.buttons, &mut out.mouse);

    if look != Vec2::ZERO {
        out.motion.write(MouseMotion {
            delta: look * LOOK_SCALE,
        });
    }

    let target =
        RenderTarget::Window(WindowRef::Entity(window_entity)).normalize(Some(window_entity));
    // A finger that scrolls a list clicks nothing: picking would click the button it landed on
    // when it lifts over it, the list having followed it
    for (id, position) in scrolled {
        if let Some(target) = target.clone() {
            out.pointer.write(PointerInput::new(
                PointerId::Touch(id),
                Location { target, position },
                PointerAction::Cancel,
            ));
        }
    }

    // The mouse of a dialog, where its finger is; where it landed while it may still tap, and
    // in the frame it presses
    let pointer = taps.pointer.or_else(|| {
        fingers.fingers.iter().find_map(|finger| match finger.role {
            Role::Pointer {
                press, scrolling, ..
            } => Some(
                if press == Press::Pending || scrolling || finger.pressed_now {
                    finger.start
                } else {
                    finger.position
                },
            ),
            _ => None,
        })
    });
    if let Some(at) = pointer.filter(|_| mode == Mode::Dialog) {
        if fingers.pointer != Some(at) {
            if let Some(target) = target {
                let delta = fingers.pointer.map_or(Vec2::ZERO, |last| at - last);
                out.pointer.write(PointerInput::new(
                    PointerId::Mouse,
                    Location {
                        target,
                        position: at,
                    },
                    PointerAction::Move { delta },
                ));
            }
            fingers.pointer = Some(at);
        }
        if out.cursor.0 != Some(at) {
            out.cursor.0 = Some(at);
        }
    }
}

/// The role of a finger landing at `position`, in logical pixels of the window, in `mode`, and
/// what its landing presses at once.
#[allow(clippy::too_many_arguments)]
fn land(
    fingers: &mut Fingers,
    mode: Mode,
    position: Vec2,
    window: &Window,
    targets: &Targets,
    aim: &Aim,
    context: &Context,
    taps: &mut Taps,
) -> Role {
    let point = position * window.scale_factor();
    if mode == Mode::Off {
        return Role::Idle;
    }
    if mode == Mode::Menu {
        return Role::Scroll {
            area: targets.scroll_area(point),
            scrolling: false,
        };
    }
    if let Some(kind) = targets.button(point) {
        match kind.press() {
            ButtonPress::Tap(action) => taps.keys.extend(context.key(action)),
            ButtonPress::Held(_) => {}
            ButtonPress::Own => match kind {
                TouchButton::More => fingers.more_open = !fingers.more_open,
                TouchButton::Sneak if !aim.flying() => fingers.sneaking = !fingers.sneaking,
                _ => {}
            },
        }
        return Role::Button(kind);
    }
    if mode == Mode::Dialog {
        if fingers.has(|role| matches!(role, Role::Pointer { .. })) {
            return Role::Idle;
        }
        return Role::Pointer {
            press: Press::Pending,
            held: None,
            scroll: targets.scroll_area(point),
            scrolling: false,
        };
    }
    if let Some(slot) = targets.hotbar_slot(point) {
        taps.keys.extend(HOTBAR_KEYS.get(slot as usize).copied());
        return Role::Idle;
    }
    if targets.widget(point) {
        return Role::Idle;
    }
    if position.x < window.width() * STICK_ZONE && !fingers.has(|role| *role == Role::Stick) {
        return Role::Stick;
    }
    if !fingers.has(|role| matches!(role, Role::Look { .. })) {
        return Role::Look {
            press: Press::Pending,
            held: None,
        };
    }
    Role::Idle
}

/// What a finger lifted from the screen does: a tap on the look side clicks the button of
/// `Aim::tap_button`, a tap in a dialog clicks the left button where it landed.
fn lift(finger: &Finger, aim: &Aim, taps: &mut Taps) {
    match finger.role {
        Role::Look { press, .. } if press.taps() => taps.buttons.push(aim.tap_button()),
        Role::Pointer {
            press,
            scrolling: false,
            ..
        } if press.taps() => {
            taps.buttons.push(MouseButton::Left);
            taps.pointer = Some(finger.start);
        }
        _ => {}
    }
}

/// Presses in `input` what the fingers hold, `held`, and for this frame only `taps`; lets go of
/// what they held in the last frame, `last`, and hold no more. A tap of what is down already is
/// let go and pressed again, so that it is pressed in this frame.
fn press<T>(last: &mut Vec<T>, held: Vec<T>, taps: &[T], input: &mut ButtonInput<T>)
where
    T: Copy + Eq + std::hash::Hash + Send + Sync + 'static,
{
    for &key in last.iter() {
        if !held.contains(&key) && !taps.contains(&key) {
            input.release(key);
        }
    }
    for &key in taps {
        if input.pressed(key) {
            input.release(key);
        }
        input.press(key);
    }
    for &key in &held {
        if !input.pressed(key) {
            input.press(key);
        }
    }
    last.clear();
    for key in held.into_iter().chain(taps.iter().copied()) {
        if !last.contains(&key) {
            last.push(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of `ButtonInput`: what was just pressed or released in the last one is cleared.
    fn next_frame(input: &mut ButtonInput<KeyCode>) {
        input.clear();
    }

    #[test]
    fn a_key_no_finger_holds_any_more_is_released() {
        let (mut last, mut input) = (Vec::new(), ButtonInput::default());
        press(
            &mut last,
            vec![KeyCode::KeyW, KeyCode::KeyA],
            &[],
            &mut input,
        );
        assert!(input.pressed(KeyCode::KeyW) && input.pressed(KeyCode::KeyA));
        next_frame(&mut input);
        press(&mut last, vec![KeyCode::KeyW], &[], &mut input);
        assert!(input.pressed(KeyCode::KeyW) && !input.just_pressed(KeyCode::KeyW));
        assert!(input.just_released(KeyCode::KeyA));
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[], &mut input);
        assert_eq!(input.get_pressed().count(), 0);
    }

    #[test]
    fn a_tap_presses_for_one_frame_even_a_key_already_held() {
        let (mut last, mut input) = (Vec::new(), ButtonInput::default());
        press(&mut last, vec![KeyCode::Space], &[], &mut input);
        next_frame(&mut input);
        press(
            &mut last,
            vec![KeyCode::Space],
            &[KeyCode::Space],
            &mut input,
        );
        assert!(input.just_pressed(KeyCode::Space), "pressed again");
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[KeyCode::KeyE], &mut input);
        assert!(input.just_pressed(KeyCode::KeyE) && !input.pressed(KeyCode::Space));
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[], &mut input);
        assert!(input.just_released(KeyCode::KeyE), "a tap lasts a frame");
    }

    #[test]
    fn the_fingers_never_release_a_key_the_keyboard_holds() {
        let (mut last, mut input) = (Vec::new(), ButtonInput::default());
        input.press(KeyCode::KeyD);
        press(&mut last, vec![KeyCode::KeyW], &[], &mut input);
        next_frame(&mut input);
        press(&mut last, Vec::new(), &[], &mut input);
        assert!(input.pressed(KeyCode::KeyD) && !input.pressed(KeyCode::KeyW));
    }

    #[test]
    fn the_fingers_play_the_game_only_in_it_and_are_the_mouse_in_its_dialogs() {
        let game = State::new(GameState::Game);
        let menu = State::new(GameState::Menu);
        let of = |active, state, ui| Mode::of(active, Some(state), Some(&ui));
        assert_eq!(of(ActiveInput::Touch, &game, UIMode::Closed), Mode::Play);
        assert_eq!(of(ActiveInput::Touch, &game, UIMode::Opened), Mode::Dialog);
        assert_eq!(of(ActiveInput::Touch, &game, UIMode::Typing), Mode::Dialog);
        assert_eq!(of(ActiveInput::Touch, &menu, UIMode::Closed), Mode::Menu);
        assert_eq!(
            of(ActiveInput::KeyboardMouse, &game, UIMode::Closed),
            Mode::Off
        );
    }
}
