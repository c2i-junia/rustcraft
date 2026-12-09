//! The glyphs of a staff. One glyph is ready (`Ring::active`, the fire at first), shown small
//! under the crosshair: the right button draws it in the air and charges it while held, and,
//! released, its spell goes where the crosshair points, grand once held `CHARGE_SECONDS`, and
//! released soon after (before `ON_TIME`), a little stronger. The view never stops for it. The
//! left button cancels a charge, and casts sparks while it is held otherwise.
//!
//! The spell wheel (`GameAction::SpellWheel`, R) changes the ready glyph. Tapped, it swaps back
//! to the glyph ready before. Held, the wheel of the eight glyphs shows about the crosshair
//! (`RING`, drawn on the screen by `wheel`) and the view stops: the mouse pushed toward a glyph,
//! the mouse wheel (over the glyphs known), or the keys 1 to 8 (in the order of `RING`) pick one,
//! ready when the wheel is let go; let go in the middle, or the right button pressed, nothing
//! changes.
//!
//! The cast goes with the frame's input (`PlayerFrameInput::cast`), which the prediction and
//! the server simulate alike.

use std::f32::consts::{FRAC_PI_4, FRAC_PI_8, PI, TAU};

use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use shared::messages::NetworkAction;
use shared::players::blocks::held_item;
use shared::players::spells::{
    is_staff, ritual_circle, target, Glyph, GlyphSet, Ritual, Spell, SpellCast, GRAND_REACH, REACH,
    RITUAL_COST,
};
use shared::players::Player;

use super::glyph_sound;
use crate::audio::PlayNamedSound;
use crate::camera::{CameraController, ViewSettings};
use crate::i18n::{tr, trf};
use crate::input::data::GameAction;
use crate::input::keyboard::{is_action_just_pressed, is_action_pressed};
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::state::KeyMap;
use crate::ui::hud::action_bar::ModActionBar;
use crate::ui::hud::hotbar::HOTBAR_KEYS;
use crate::ui::hud::UIMode;
use crate::ui::menus::settings::controls::key_label;
use crate::ui::widgets::scroll::scroll_steps;
use crate::world::ClientWorldMap;

/// The glyphs around the crosshair, clockwise from the top: each points the way its stroke went
/// (the updraft up, the gust across, the storm down). The keys 1 to 8 pick them in this order.
pub const RING: [Glyph; 8] = [
    Glyph::Lift,
    Glyph::Fire,
    Glyph::Gust,
    Glyph::Bloom,
    Glyph::Storm,
    Glyph::Frost,
    Glyph::Blink,
    Glyph::Wall,
];
/// The middle of the wheel, in logical px of mouse travel: the pointer lights a glyph once
/// past it, and lets it go only back within `WHEEL_EXIT`, so a glyph lit on the edge does not
/// flicker. Let go in the middle, the ready glyph does not change.
pub const WHEEL_DEADZONE: f32 = 36.0;
const WHEEL_EXIT: f32 = 28.0;
/// How far the pointer of the wheel goes from the middle, in logical px of mouse travel: the way
/// to the opposite glyph stays short.
pub const POINTER_REACH: f32 = 100.0;
/// The bounds of the mouse sensitivity the wheel's pointer follows: a very low or very high one
/// still points at a comfortable pace.
const POINTER_SENSITIVITY: (f32, f32) = (0.5, 2.0);
/// The least time between two ticks of the wheel as the glyph lit changes, in s.
const TICK_SECONDS: f32 = 0.07;
/// How long a glyph refused shakes on the wheel, and a glyph picked flashes, in s.
pub const REFUSED_SECONDS: f32 = 0.18;
pub const PICKED_SECONDS: f32 = 0.12;
/// How far past the edge of its sector, in radians, the pointer goes before the glyph lit gives
/// way to the next one: no flicker between two neighbours.
const HYSTERESIS_RAD: f32 = 0.14;
/// How long after the wheel opens the mouse is not read, in s: a quick tap while aiming never
/// lights a glyph.
const TAP_GRACE: f32 = 0.09;
/// A press of the wheel shorter than this, in s, with no glyph lit, swaps back to the glyph
/// ready before.
const TAP_SWAP_SECONDS: f32 = 0.25;
/// How long the name of the ready glyph shows under the crosshair once it changes, in s.
pub const READY_SHOWN_SECONDS: f32 = 1.4;
/// How long the right button is held for the grand spell, in s.
pub const CHARGE_SECONDS: f32 = 0.75;
/// A grand spell released before its charge reaches this is on time: a little stronger.
pub const ON_TIME: f32 = 1.3;
/// The charge stops short of the grand spell when the ether is short for it.
const SHORT_CHARGE: f32 = 0.97;
/// The precision a cast carries (`power_of`): a spell, a grand one released on time (about a
/// quarter stronger than a late one), a late one.
const PRECISION: f32 = 0.5;
const PRECISION_ON_TIME: f32 = 1.0;
const PRECISION_LATE: f32 = 0.25;
/// How long the ether flashes when a glyph asks more than is left, in s.
const ETHER_FLASH: f32 = 0.6;

/// Where a gesture of the right button is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Phase {
    /// No gesture.
    #[default]
    Idle,
    /// The ready glyph charges while the button is held.
    Charging(Glyph),
    /// The gesture was cancelled: nothing more until the button is released.
    Spent,
}

/// What became of a glyph, for the ink to show where the staff drew it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Release {
    /// It was cast: it flares and fades, gold when grand, brighter when on time.
    Cast { grand: bool, on_time: bool },
    /// It is not known, or the ether is short: it dims and shakes.
    Refused,
    /// The left button or the wheel cancelled it: it falls and greys.
    Cancelled,
}

/// A glyph released, for the ink.
#[derive(Debug, Clone, Copy)]
pub struct Released {
    pub glyph: Glyph,
    pub release: Release,
}

/// What the wheel did to the ready glyph.
#[derive(Debug, Clone, Copy, PartialEq)]
enum WheelOutcome {
    /// This glyph is ready now.
    Armed(Glyph),
    /// This glyph is not known: the ready one stays.
    Refused(Glyph),
    /// The ready glyph stays.
    Unchanged,
}

/// The gesture of the local player, and its ready glyph.
#[derive(Resource, Debug)]
pub struct Ring {
    pub phase: Phase,
    /// The ready glyph: the right button casts it.
    active: Glyph,
    /// The glyph ready before: a tap of the wheel swaps back to it.
    previous: Option<Glyph>,
    /// Left of the name of the ready glyph under the crosshair, in s.
    pub ready_shown: f32,
    /// Whether the wheel shows: the view is frozen.
    pub wheel_open: bool,
    /// How long the wheel has been held open, in s.
    pub wheel_held: f32,
    /// Whether a key 1 to 8 picked a glyph and closed the wheel while its key is still held.
    wheel_spent: bool,
    /// Whether the player already acted in the wheel (a digit key or a scroll step), so letting go
    /// soon after does not also tap-swap.
    wheel_used: bool,
    /// Where the mouse went since the wheel opened, in logical px from the middle of the screen,
    /// y down.
    pub pointer: Vec2,
    /// The glyph lit on the wheel, ready when it is let go.
    highlighted: Option<Glyph>,
    /// The part of a step of the mouse wheel not made yet (`scroll_steps`).
    scroll_remainder: f32,
    /// The charge of the glyph: 1 is the grand spell.
    pub charge: f32,
    /// How long ago the charge began, in s: the staff draws the glyph.
    pub drawn: f32,
    /// Whether the ether is short for the grand spell: the charge stops before it.
    pub short: bool,
    /// Whether the player stands in a circle of rune stones: the glyphs of the rituals cast them.
    pub ritual: bool,
    /// The cast to send with the next simulated frame.
    pending: Option<SpellCast>,
    /// Whether the left button was pressed for the world: a press over a screen is not.
    left_armed: bool,
    /// The glyphs released this frame, which the ink takes.
    pub released: Vec<Released>,
    /// Left of the red flash of the ether, in s.
    pub ether_flash: f32,
    /// The glyphs learned since the wheel last showed: marked new on it.
    pub fresh: GlyphSet,
    /// The glyph the wheel just refused, and for how long it still shakes, in s.
    pub refused: Option<(Glyph, f32)>,
    /// The glyph the wheel just made ready, and for how long it still flashes, in s.
    pub picked: Option<(Glyph, f32)>,
    /// Left before the wheel may tick again, in s.
    tick_cooldown: f32,
    /// Whether a staff was in hand in the last frame.
    staff_held: bool,
}

impl Default for Ring {
    /// Every staff knows the fire and the gust: the fire is ready, the gust a tap away.
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            active: Glyph::Fire,
            previous: Some(Glyph::Gust),
            ready_shown: 0.0,
            wheel_open: false,
            wheel_held: 0.0,
            wheel_spent: false,
            wheel_used: false,
            pointer: Vec2::ZERO,
            highlighted: None,
            scroll_remainder: 0.0,
            charge: 0.0,
            drawn: 0.0,
            short: false,
            ritual: false,
            pending: None,
            left_armed: false,
            released: Vec::new(),
            ether_flash: 0.0,
            fresh: GlyphSet::default(),
            refused: None,
            picked: None,
            tick_cooldown: 0.0,
            staff_held: false,
        }
    }
}

impl Ring {
    /// The ready glyph: the right button casts it.
    pub fn active(&self) -> Glyph {
        self.active
    }

    /// The glyph ready before: a tap of the wheel swaps back to it.
    pub fn previous(&self) -> Option<Glyph> {
        self.previous
    }

    /// Whether the wheel shows.
    pub fn wheel_open(&self) -> bool {
        self.wheel_open
    }

    /// Whether the wheel should be drawn on screen: past the quick-tap grace or already used by
    /// scroll, so a brief tap-swap never flashes the wheel.
    pub fn wheel_visible(&self) -> bool {
        self.wheel_open && (self.wheel_held >= TAP_GRACE || self.wheel_used)
    }

    /// Whether a staff was held on the last frame (lets the hotbar yield on the exact frame the
    /// spell-wheel key is pressed).
    pub fn staff_held(&self) -> bool {
        self.staff_held
    }

    #[cfg(test)]
    pub(crate) fn set_staff_held(&mut self, held: bool) {
        self.staff_held = held;
    }

    /// The glyph lit on the wheel, ready when it is let go.
    pub fn highlighted(&self) -> Option<Glyph> {
        self.highlighted
    }

    /// Whether the view is frozen: the wheel shows, the mouse picks on it.
    pub fn frozen(&self) -> bool {
        self.wheel_open
    }

    /// Whether the keys 1 to 8 and the mouse wheel belong to the spell wheel, not to the hotbar:
    /// while it shows, and while its key is held after a key picked a glyph and closed it.
    pub fn holds_hotbar(&self) -> bool {
        self.wheel_open || self.wheel_spent
    }

    /// Whether the glyph charged is ready for the grand spell.
    pub fn grand(&self) -> bool {
        matches!(self.phase, Phase::Charging(_)) && self.charge >= 1.0
    }

    /// Stops the gesture and closes the wheel; the ready glyph and the one before stay.
    pub fn stop_gesture(&mut self) {
        self.end_charge();
        self.close_wheel();
        self.wheel_held = 0.0;
        self.wheel_spent = false;
        self.wheel_used = false;
        self.ritual = false;
    }

    fn end_charge(&mut self) {
        self.phase = Phase::Idle;
        self.charge = 0.0;
        self.drawn = 0.0;
        self.short = false;
    }

    fn open_wheel(&mut self) {
        self.wheel_open = true;
        self.wheel_held = 0.0;
        self.wheel_spent = false;
        self.wheel_used = false;
        self.pointer = Vec2::ZERO;
        self.highlighted = None;
        self.scroll_remainder = 0.0;
    }

    fn close_wheel(&mut self) {
        if self.wheel_visible() {
            self.fresh = GlyphSet::default();
        }
        self.wheel_open = false;
        self.pointer = Vec2::ZERO;
        self.highlighted = None;
        self.scroll_remainder = 0.0;
    }

    /// Makes `glyph` ready, the ready one the one before when it differs, and shows its name.
    fn arm(&mut self, glyph: Glyph) {
        if glyph != self.active {
            self.previous = Some(self.active);
            self.active = glyph;
        }
        self.ready_shown = READY_SHOWN_SECONDS;
    }

    /// A ready glyph the player does not know (a save from before, or leaving Creative) gives way
    /// to the first one of the ring it knows, and the previous glyph stays known and distinct.
    fn ensure_known(&mut self, knows: impl Fn(Glyph) -> bool) {
        if !knows(self.active) {
            self.active = RING
                .into_iter()
                .find(|glyph| knows(*glyph))
                .unwrap_or(Glyph::Fire);
        }
        if self
            .previous
            .is_none_or(|prev| prev == self.active || !knows(prev))
        {
            self.previous = RING
                .into_iter()
                .find(|glyph| *glyph != self.active && knows(*glyph));
        }
    }

    /// Accumulates mouse motion into the wheel pointer, in logical px; updates the highlighted
    /// glyph only when `select` is true (past `TAP_GRACE`), so a quick tap never picks a stray
    /// glyph while a fast flick keeps its initial motion.
    fn point_wheel(&mut self, moved: Vec2, select: bool) {
        self.pointer = (self.pointer + moved).clamp_length_max(POINTER_REACH);
        if select {
            self.highlighted = wheel_pick(self.pointer, self.highlighted);
        }
    }

    /// The mouse wheel turned the lit glyph by `steps` glyphs known, clockwise for a positive
    /// one, from the ready glyph when none is lit.
    fn scroll_wheel(&mut self, steps: i32, knows: impl Fn(Glyph) -> bool) {
        if steps == 0 {
            return;
        }
        self.wheel_used = true;
        let len = RING.len() as i32;
        let mut index = sector_of_glyph(self.highlighted.unwrap_or(self.active)) as i32;
        for _ in 0..steps.abs() {
            for _ in 0..len {
                index = (index + steps.signum()).rem_euclid(len);
                if knows(RING[index as usize]) {
                    break;
                }
            }
        }
        let index = index as usize;
        self.highlighted = Some(RING[index]);
        self.pointer = sector_direction(index) * (POINTER_REACH * 0.85);
    }

    /// The right button pressed while the wheel shows: it closes and nothing changes.
    fn cancel_wheel(&mut self) {
        self.close_wheel();
        self.wheel_spent = true;
        self.wheel_used = false;
    }

    /// The key of `glyph` pressed while the wheel shows: known, it is ready and the wheel
    /// closes; not, the wheel stays.
    fn pick_by_key(&mut self, glyph: Glyph, knows: impl Fn(Glyph) -> bool) -> WheelOutcome {
        self.wheel_used = true;
        if !knows(glyph) {
            return WheelOutcome::Refused(glyph);
        }
        self.arm(glyph);
        self.close_wheel();
        self.wheel_spent = true;
        WheelOutcome::Armed(glyph)
    }

    /// The wheel let go: the glyph lit is ready; none lit after a tap, the glyph ready before;
    /// none lit after a hold, the ready glyph stays.
    fn release_wheel(&mut self, knows: impl Fn(Glyph) -> bool) -> WheelOutcome {
        let highlighted = self.highlighted;
        let tapped = self.wheel_held < TAP_SWAP_SECONDS && !self.wheel_used;
        self.close_wheel();
        self.wheel_used = false;
        match highlighted {
            Some(glyph) if !knows(glyph) => WheelOutcome::Refused(glyph),
            Some(glyph) if glyph != self.active => {
                self.arm(glyph);
                WheelOutcome::Armed(glyph)
            }
            Some(_) => WheelOutcome::Unchanged,
            None if tapped => match self.previous {
                Some(previous) if previous != self.active && knows(previous) => {
                    self.arm(previous);
                    WheelOutcome::Armed(previous)
                }
                _ => WheelOutcome::Unchanged,
            },
            None => WheelOutcome::Unchanged,
        }
    }
}

/// The sector of the ring `pointer` (y down) points to: 0 up, then clockwise.
pub fn sector_of(pointer: Vec2) -> usize {
    let angle = pointer.x.atan2(-pointer.y);
    ((angle / FRAC_PI_4).round() as i32).rem_euclid(8) as usize
}

/// The direction of the sector `index` on the screen, y down.
pub fn sector_direction(index: usize) -> Vec2 {
    let angle = index as f32 * FRAC_PI_4;
    Vec2::new(angle.sin(), -angle.cos())
}

/// The sector of `glyph` on the ring.
pub fn sector_of_glyph(glyph: Glyph) -> usize {
    RING.iter().position(|g| *g == glyph).unwrap_or(0)
}

/// The glyph lit on the wheel with the pointer at `pointer`, `current` lit before: none in the
/// middle (within `WHEEL_DEADZONE` to light one, `WHEEL_EXIT` to let it go); the one lit stays
/// until the pointer is `HYSTERESIS_RAD` past the edge of its sector.
fn wheel_pick(pointer: Vec2, current: Option<Glyph>) -> Option<Glyph> {
    let middle = if current.is_some() {
        WHEEL_EXIT
    } else {
        WHEEL_DEADZONE
    };
    if pointer.length() < middle {
        return None;
    }
    let glyph = RING[sector_of(pointer)];
    match current {
        Some(current) if current != glyph => {
            let centre = sector_of_glyph(current) as f32 * FRAC_PI_4;
            let angle = pointer.x.atan2(-pointer.y);
            let off = (angle - centre + PI).rem_euclid(TAU) - PI;
            Some(if off.abs() > FRAC_PI_8 + HYSTERESIS_RAD {
                glyph
            } else {
                current
            })
        }
        _ => Some(glyph),
    }
}

/// The precision a glyph released with `charge` carries, and whether it is on time.
pub fn precision_of(charge: f32, grand: bool) -> (f32, bool) {
    match (grand, charge <= ON_TIME) {
        (false, _) => (PRECISION, false),
        (true, true) => (PRECISION_ON_TIME, true),
        (true, false) => (PRECISION_LATE, false),
    }
}

/// The direction from `eyes` toward what the crosshair shows, within the reach of a spell.
pub fn aim_at_crosshair(
    camera: (&Camera, &Transform),
    window: &Window,
    world: &ClientWorldMap,
    eyes: Vec3,
    grand: bool,
) -> Option<Vec3> {
    let (point, _) = crosshair_target(camera, window, world, eyes, grand)?;
    (point - eyes).try_normalize()
}

/// What the crosshair shows within the reach of a spell, and the block there.
pub fn crosshair_target(
    camera: (&Camera, &Transform),
    window: &Window,
    world: &ClientWorldMap,
    eyes: Vec3,
    grand: bool,
) -> Option<(Vec3, Option<IVec3>)> {
    let (camera, transform) = camera;
    // the middle of the viewport, smaller than the window under a render scale below 100 %
    let size = Vec2::new(window.width(), window.height());
    let viewport = camera.logical_viewport_size().unwrap_or(size);
    let ray = camera
        .viewport_to_world(&GlobalTransform::from(*transform), viewport / 2.0)
        .ok()?;
    let reach = if grand { GRAND_REACH } else { REACH };
    // from the camera, which may be behind the player, as far as from the eyes
    Some(target(
        &world.blocks,
        ray.origin,
        ray.direction.as_vec3(),
        reach + ray.origin.distance(eyes),
    ))
}

/// Casts the ready glyph of the local player and its sparks, and changes it on the wheel.
#[allow(clippy::too_many_arguments)]
pub fn cast_with_ring(
    mut ring: ResMut<Ring>,
    mut motion: MessageReader<MouseMotion>,
    mut scroll: MessageReader<MouseWheel>,
    mouse: Res<ButtonInput<MouseButton>>,
    keyboard: Res<ButtonInput<KeyCode>>,
    key_map: Res<KeyMap>,
    view_settings: Option<Res<ViewSettings>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_mode: Res<UIMode>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    camera: Query<(&Camera, &Transform), With<CameraController>>,
    world: Res<ClientWorldMap>,
    mut frame_inputs: ResMut<CurrentFrameInputs>,
    time: Res<Time>,
    mut sounds: MessageWriter<PlayNamedSound>,
    mut notice: ResMut<ModActionBar>,
) {
    let seconds = time.delta_secs();
    ring.ether_flash = (ring.ether_flash - seconds).max(0.0);
    ring.ready_shown = (ring.ready_shown - seconds).max(0.0);
    ring.tick_cooldown = (ring.tick_cooldown - seconds).max(0.0);
    let timers = &mut *ring;
    for timer in [&mut timers.refused, &mut timers.picked] {
        if let Some((_, left)) = timer {
            *left -= seconds;
            if *left <= 0.0 {
                *timer = None;
            }
        }
    }
    // read every frame: nothing of a closed wheel leaks into the first frame it shows
    let delta: Vec2 = motion.read().map(|event| event.delta).sum();
    let scrolled: Vec<_> = scroll.read().map(|event| (event.unit, event.y)).collect();
    let (Ok(window), Ok(player), Ok(camera)) = (windows.single(), player.single(), camera.single())
    else {
        ring.stop_gesture();
        return;
    };
    let staff = held_item(player, &frame_inputs.0).is_some_and(is_staff);
    // a staff taken in hand tells how it is used, and which glyph is ready
    if staff && !ring.staff_held {
        notice.0 = Some(trf("spells.hint", &[("key", &wheel_key(&key_map))]));
        ring.ready_shown = READY_SHOWN_SECONDS;
    }
    ring.staff_held = staff;
    let free = *ui_mode == UIMode::Closed && window.focused && !player.is_dead();
    if !staff || !free {
        ring.stop_gesture();
        ring.left_armed = false;
        return;
    }
    let eyes = frame_inputs.0.camera.translation;
    let creative = player.game_mode.is_creative();
    let book = player.spellbook;
    let knows = |glyph: Glyph| book.knows(glyph, creative);
    let affords = |spell: Spell, grand: bool| creative || book.ether >= spell.cost(grand);
    let feet = player.position - Vec3::Y * (player.height / 2.0);
    let was_ritual = ring.ritual;
    ring.ritual = ritual_circle(&world.blocks, feet).is_some();
    if ring.ritual && !was_ritual {
        ring.ready_shown = READY_SHOWN_SECONDS;
    }
    ring.ensure_known(knows);

    // the wheel: a tap swaps back, a hold shows it
    let wheel_down = is_action_pressed(GameAction::SpellWheel, &keyboard, &key_map);
    if is_action_just_pressed(GameAction::SpellWheel, &keyboard, &key_map) && !ring.wheel_open {
        if let Phase::Charging(glyph) = ring.phase {
            ring.released.push(Released {
                glyph,
                release: Release::Cancelled,
            });
            play(&mut sounds, "spells/fizzle", 0.3, Some(1.3));
            ring.end_charge();
            if mouse.pressed(MouseButton::Right) {
                ring.phase = Phase::Spent;
            }
        }
        ring.open_wheel();
        play(&mut sounds, "spells/rune_circle", 0.22, Some(1.9));
    }
    if ring.wheel_open && wheel_down {
        ring.wheel_held += seconds;
        let key = HOTBAR_KEYS[..RING.len()]
            .iter()
            .position(|key| keyboard.just_pressed(*key));
        let lit_before = ring.highlighted;
        if mouse.just_pressed(MouseButton::Right) {
            // the right button closes the wheel, nothing changed, and casts nothing until released
            ring.cancel_wheel();
            ring.phase = Phase::Spent;
            play(&mut sounds, "spells/rune_circle", 0.18, Some(1.4));
        } else if let Some(index) = key {
            let outcome = ring.pick_by_key(RING[index], knows);
            tell_wheel(&mut ring, &mut notice, &mut sounds, outcome);
        } else {
            let mut steps = 0;
            for (unit, y) in scrolled {
                // down the wheel goes clockwise, as down the hotbar
                steps -= scroll_steps(&mut ring.scroll_remainder, unit, y);
            }
            ring.scroll_wheel(steps, knows);
            let sensitivity = view_settings
                .as_deref()
                .map_or(1.0, |s| s.mouse_sensitivity)
                .clamp(POINTER_SENSITIVITY.0, POINTER_SENSITIVITY.1);
            // scale by the player's sensitivity so high-DPI mice do not trip the deadzone on a tremor
            let moved = delta * sensitivity / window.scale_factor().max(0.5);
            let past_grace = ring.wheel_held >= TAP_GRACE;
            ring.point_wheel(moved, past_grace);
            // a tick as the glyph lit changes, higher round the wheel; low on one not known
            if let Some(glyph) = ring.highlighted.filter(|g| Some(*g) != lit_before) {
                if ring.tick_cooldown <= 0.0 {
                    ring.tick_cooldown = TICK_SECONDS;
                    let pitch = if knows(glyph) {
                        2.1 + 0.05 * sector_of_glyph(glyph) as f32
                    } else {
                        0.9
                    };
                    play(&mut sounds, "spells/trace", 0.12, Some(pitch));
                }
            }
        }
    } else if ring.wheel_open {
        let outcome = ring.release_wheel(knows);
        tell_wheel(&mut ring, &mut notice, &mut sounds, outcome);
    }
    if !wheel_down {
        ring.wheel_spent = false;
    }

    // the right button: the ready glyph, charged while held
    if !ring.wheel_open {
        if mouse.just_pressed(MouseButton::Right) && ring.phase == Phase::Idle {
            ring.end_charge();
            ring.phase = Phase::Charging(ring.active);
            play(&mut sounds, "spells/trace", 0.3, Some(1.3));
        }
        if ring.phase != Phase::Idle && mouse.pressed(MouseButton::Right) {
            // the staff is raised: the others see the motes, the storm may be learned
            frame_inputs.0.inputs.insert(NetworkAction::Trace);
            if let Phase::Charging(glyph) = ring.phase {
                ring.drawn += seconds;
                // a ritual is never grand, nor a glyph the ether is short for
                let room = !ring.ritual && affords(Spell::Glyph(glyph), true);
                let was = ring.charge;
                ring.charge += seconds / CHARGE_SECONDS;
                ring.short = !room;
                if !room {
                    ring.charge = ring.charge.min(SHORT_CHARGE);
                } else if was < 1.0 && ring.charge >= 1.0 {
                    // gold: the grand spell is ready
                    play(&mut sounds, "spells/rune_circle", 0.45, Some(1.5));
                }
            }
        }
    }
    // the left button cancels a charge
    if mouse.just_pressed(MouseButton::Left) {
        match ring.phase {
            Phase::Charging(glyph) => {
                ring.released.push(Released {
                    glyph,
                    release: Release::Cancelled,
                });
                play(&mut sounds, "spells/fizzle", 0.4, Some(1.2));
                ring.end_charge();
                ring.phase = Phase::Spent;
            }
            Phase::Idle if !ring.wheel_open => ring.left_armed = true,
            Phase::Idle | Phase::Spent => {}
        }
    }
    if ring.phase != Phase::Idle && !mouse.pressed(MouseButton::Right) && !ring.wheel_open {
        let phase = ring.phase;
        let charge = ring.charge;
        let in_circle = ring.ritual;
        ring.end_charge();
        // after a cancel: nothing
        if let Phase::Charging(glyph) = phase {
            let spell = Spell::Glyph(glyph);
            let ritual = Ritual::of(glyph).filter(|_| in_circle);
            let grand = charge >= 1.0 && ritual.is_none();
            let (precision, on_time) = precision_of(charge, grand);
            let affordable = match ritual {
                Some(_) => creative || book.ether >= RITUAL_COST,
                None => affords(spell, grand),
            };
            if !affordable {
                short_of_ether(&mut ring, &mut notice, &mut sounds, glyph);
            } else if let Some(aim) = aim_at_crosshair(camera, window, &world, eyes, grand) {
                ring.pending = Some(SpellCast {
                    spell,
                    grand,
                    precision,
                    aim,
                    recast: false,
                });
                play(
                    &mut sounds,
                    glyph_sound(glyph),
                    if grand { 1.0 } else { 0.8 },
                    None,
                );
                ring.released.push(Released {
                    glyph,
                    release: Release::Cast { grand, on_time },
                });
            }
        }
    }

    // the left button: sparks, one each time the staff is rested, while held
    if !mouse.pressed(MouseButton::Left) {
        ring.left_armed = false;
    }
    let sparks = ring.left_armed
        && ring.phase == Phase::Idle
        && !ring.wheel_open
        && ring.pending.is_none()
        && book.spark_ms == 0
        && affords(Spell::Spark, false);
    if sparks {
        if let Some(aim) = aim_at_crosshair(camera, window, &world, eyes, false) {
            ring.pending = Some(SpellCast {
                spell: Spell::Spark,
                grand: false,
                precision: 1.0,
                aim,
                recast: false,
            });
        }
    }
}

/// Tells what the wheel did: the chime of the glyph made ready, or the glyph refused.
fn tell_wheel(
    ring: &mut Ring,
    notice: &mut ModActionBar,
    sounds: &mut MessageWriter<PlayNamedSound>,
    outcome: WheelOutcome,
) {
    match outcome {
        WheelOutcome::Armed(glyph) => {
            ring.picked = Some((glyph, PICKED_SECONDS));
            play(sounds, glyph_sound(glyph), 0.35, Some(1.4));
        }
        WheelOutcome::Refused(glyph) => {
            ring.refused = Some((glyph, REFUSED_SECONDS));
            notice.0 = Some(trf(
                "spells.unknown",
                &[("glyph", &super::hud::glyph_name(glyph, false))],
            ));
            play(sounds, "spells/fizzle", 0.6, None);
        }
        WheelOutcome::Unchanged => {}
    }
}

/// The name of the key of the spell wheel, as the player's keyboard shows it.
pub fn wheel_key(key_map: &KeyMap) -> String {
    key_map
        .map
        .get(&GameAction::SpellWheel)
        .and_then(|keys| keys.first().copied())
        .map_or_else(|| tr("action.spell_wheel").to_string(), key_label)
}

/// Refuses `glyph` for want of ether: the diamonds flash, the action bar says it.
fn short_of_ether(
    ring: &mut Ring,
    notice: &mut ModActionBar,
    sounds: &mut MessageWriter<PlayNamedSound>,
    glyph: Glyph,
) {
    ring.ether_flash = ETHER_FLASH;
    notice.0 = Some(shared_text("spells.no_ether"));
    play(sounds, "spells/no_ether", 0.7, None);
    ring.released.push(Released {
        glyph,
        release: Release::Refused,
    });
}

/// Sends the cast of the ring with the frame's input, which is simulated.
pub fn queue_cast(mut ring: ResMut<Ring>, mut frame_inputs: ResMut<CurrentFrameInputs>) {
    if let Some(cast) = ring.pending.take() {
        frame_inputs.0.cast = Some(cast);
    }
}

/// Marks the glyphs just learned new on the wheel, until it next shows.
pub fn show_learned(mut learned: MessageReader<super::LearnedGlyph>, mut ring: ResMut<Ring>) {
    for super::LearnedGlyph(glyph) in learned.read() {
        ring.fresh.insert(*glyph);
    }
}

fn play(sounds: &mut MessageWriter<PlayNamedSound>, name: &str, volume: f32, pitch: Option<f32>) {
    sounds.write(PlayNamedSound {
        name: name.into(),
        at: None,
        volume,
        pitch,
    });
}

fn shared_text(key: &str) -> String {
    crate::i18n::tr(key).to_string()
}

/// The ideal stroke of `glyph`, `size` px across, about `centre`.
pub fn glyph_at(glyph: Glyph, centre: Vec2, size: f32) -> Vec<Vec2> {
    glyph
        .ideal()
        .into_iter()
        .map(|p| centre + (p - Vec2::splat(0.5)) * size)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_direction_picks_its_glyph() {
        let at = |x: f32, y: f32| RING[sector_of(Vec2::new(x, y))];
        assert_eq!(at(0.0, -40.0), Glyph::Lift);
        assert_eq!(at(30.0, -30.0), Glyph::Fire);
        assert_eq!(at(40.0, 0.0), Glyph::Gust);
        assert_eq!(at(30.0, 30.0), Glyph::Bloom);
        assert_eq!(at(0.0, 40.0), Glyph::Storm);
        assert_eq!(at(-30.0, 30.0), Glyph::Frost);
        assert_eq!(at(-40.0, 0.0), Glyph::Blink);
        assert_eq!(at(-30.0, -30.0), Glyph::Wall);
        // a flick a little off still picks the nearest
        assert_eq!(at(10.0, -40.0), Glyph::Lift);
        assert_eq!(at(-40.0, -12.0), Glyph::Blink);
    }

    #[test]
    fn the_ring_holds_every_glyph_once() {
        for glyph in Glyph::ALL {
            assert_eq!(RING[sector_of_glyph(glyph)], glyph);
        }
        for index in 0..8 {
            assert_eq!(sector_of(sector_direction(index) * 50.0), index);
        }
    }

    /// The fire and the gust, as every staff knows, and the storm.
    fn knows(glyph: Glyph) -> bool {
        matches!(glyph, Glyph::Fire | Glyph::Gust | Glyph::Storm)
    }

    #[test]
    fn the_fire_is_ready_and_a_tap_swaps_to_the_gust_and_back() {
        let mut ring = Ring::default();
        assert_eq!(ring.active(), Glyph::Fire);
        ring.open_wheel();
        assert!(ring.frozen() && ring.holds_hotbar());
        ring.wheel_held = 0.1;
        assert_eq!(ring.release_wheel(knows), WheelOutcome::Armed(Glyph::Gust));
        assert_eq!(
            (ring.active(), ring.previous),
            (Glyph::Gust, Some(Glyph::Fire))
        );
        assert_eq!(ring.ready_shown, READY_SHOWN_SECONDS);
        assert!(!ring.frozen());
        ring.open_wheel();
        assert_eq!(ring.release_wheel(knows), WheelOutcome::Armed(Glyph::Fire));
        assert_eq!(ring.active(), Glyph::Fire);
    }

    #[test]
    fn a_hold_let_go_in_the_middle_changes_nothing() {
        let mut ring = Ring::default();
        ring.open_wheel();
        ring.wheel_held = 0.4;
        ring.point_wheel(Vec2::new(20.0, -20.0), true);
        assert_eq!(ring.highlighted(), None);
        assert_eq!(ring.release_wheel(knows), WheelOutcome::Unchanged);
        assert_eq!(ring.active(), Glyph::Fire);
    }

    #[test]
    fn the_glyph_pointed_to_is_ready_when_the_wheel_is_let_go() {
        let mut ring = Ring::default();
        ring.open_wheel();
        ring.wheel_held = 0.4;
        // down: the storm
        ring.point_wheel(Vec2::new(0.0, 80.0), true);
        assert_eq!(ring.highlighted(), Some(Glyph::Storm));
        assert_eq!(ring.release_wheel(knows), WheelOutcome::Armed(Glyph::Storm));
        assert_eq!(
            (ring.active(), ring.previous),
            (Glyph::Storm, Some(Glyph::Fire))
        );
        // motion during the grace is kept when the hold passes the grace
        ring.open_wheel();
        ring.wheel_held = 0.05;
        ring.point_wheel(Vec2::new(80.0, 0.0), false);
        assert_eq!(ring.highlighted(), None);
        assert!(!ring.wheel_visible());
        ring.wheel_held = 0.12;
        ring.point_wheel(Vec2::ZERO, true);
        assert!(ring.wheel_visible());
        assert_eq!(ring.highlighted(), Some(Glyph::Gust));
        assert_eq!(ring.release_wheel(knows), WheelOutcome::Armed(Glyph::Gust));
        // an unknown glyph is refused, the ready one stays
        ring.open_wheel();
        ring.point_wheel(Vec2::new(-80.0, 0.0), true);
        assert_eq!(ring.highlighted(), Some(Glyph::Blink));
        assert_eq!(
            ring.release_wheel(knows),
            WheelOutcome::Refused(Glyph::Blink)
        );
        assert_eq!(ring.active(), Glyph::Gust);
    }

    #[test]
    fn the_glyph_lit_holds_a_little_past_the_edge_of_its_sector() {
        let at = |degrees: f32| {
            let angle = degrees.to_radians();
            Vec2::new(angle.sin(), -angle.cos()) * 80.0
        };
        // the fire is at 45 degrees, its sector ends at 67.5
        assert_eq!(wheel_pick(at(70.0), None), Some(Glyph::Gust));
        assert_eq!(wheel_pick(at(70.0), Some(Glyph::Fire)), Some(Glyph::Fire));
        assert_eq!(wheel_pick(at(78.0), Some(Glyph::Fire)), Some(Glyph::Gust));
        // across the top, where the angle wraps
        assert_eq!(wheel_pick(at(-25.0), Some(Glyph::Lift)), Some(Glyph::Lift));
        assert_eq!(wheel_pick(at(-32.0), Some(Glyph::Lift)), Some(Glyph::Wall));
        assert_eq!(wheel_pick(at(-25.0) * 0.3, Some(Glyph::Lift)), None);
    }

    #[test]
    fn a_glyph_lit_on_the_edge_of_the_middle_does_not_flicker() {
        let up = |length: f32| Vec2::new(0.0, -length);
        let between = (WHEEL_EXIT + WHEEL_DEADZONE) / 2.0;
        // between the two, the pointer neither lights a glyph nor lets the lit one go
        assert_eq!(wheel_pick(up(between), None), None);
        assert_eq!(
            wheel_pick(up(between), Some(Glyph::Lift)),
            Some(Glyph::Lift)
        );
        assert_eq!(wheel_pick(up(WHEEL_EXIT - 1.0), Some(Glyph::Lift)), None);
        assert_eq!(
            wheel_pick(up(WHEEL_DEADZONE + 1.0), None),
            Some(Glyph::Lift)
        );
    }

    #[test]
    fn the_mouse_wheel_steps_over_the_glyphs_not_known() {
        let mut ring = Ring::default();
        ring.open_wheel();
        // from the fire (2), clockwise: the gust (3) is known
        ring.scroll_wheel(1, knows);
        assert_eq!(ring.highlighted(), Some(Glyph::Gust));
        // past the bloom (4), not known, to the storm (5)
        ring.scroll_wheel(1, knows);
        assert_eq!(ring.highlighted(), Some(Glyph::Storm));
        // and back round, over the frost, the blink, the wall and the lift, to the fire
        ring.scroll_wheel(1, knows);
        assert_eq!(ring.highlighted(), Some(Glyph::Fire));
        ring.scroll_wheel(-1, knows);
        assert_eq!(ring.highlighted(), Some(Glyph::Storm));
    }

    #[test]
    fn the_right_button_closes_the_wheel_and_changes_nothing() {
        let mut ring = Ring::default();
        ring.open_wheel();
        ring.wheel_held = 0.4;
        ring.point_wheel(Vec2::new(80.0, 0.0), true);
        assert_eq!(ring.highlighted(), Some(Glyph::Gust));
        ring.cancel_wheel();
        assert!(!ring.wheel_open() && ring.holds_hotbar());
        assert_eq!(ring.active(), Glyph::Fire);
    }

    #[test]
    fn a_key_picks_its_glyph_and_closes_the_wheel() {
        let mut ring = Ring::default();
        ring.open_wheel();
        // 6 is the frost, not known: the wheel stays
        assert_eq!(
            ring.pick_by_key(RING[5], knows),
            WheelOutcome::Refused(Glyph::Frost)
        );
        assert!(ring.wheel_open());
        // a refused digit followed by a quick release does not also tap-swap
        assert_eq!(ring.release_wheel(knows), WheelOutcome::Unchanged);
        assert_eq!(ring.active(), Glyph::Fire);
        ring.open_wheel();
        // 5 is the storm
        assert_eq!(
            ring.pick_by_key(RING[4], knows),
            WheelOutcome::Armed(Glyph::Storm)
        );
        assert_eq!(ring.active(), Glyph::Storm);
        assert!(!ring.frozen() && ring.holds_hotbar());
    }

    #[test]
    fn the_mouse_wheel_turns_from_the_ready_glyph() {
        let mut ring = Ring::default();
        ring.open_wheel();
        let all = |_: Glyph| true;
        ring.scroll_wheel(1, all);
        assert_eq!(ring.highlighted(), Some(Glyph::Gust));
        ring.scroll_wheel(-3, all);
        assert_eq!(ring.highlighted(), Some(Glyph::Wall));
        assert_eq!(sector_of(ring.pointer), sector_of_glyph(Glyph::Wall));
        assert!(ring.pointer.length() > WHEEL_DEADZONE);
    }

    #[test]
    fn stopping_keeps_the_ready_glyph() {
        let mut ring = Ring::default();
        ring.arm(Glyph::Storm);
        ring.phase = Phase::Charging(Glyph::Storm);
        ring.open_wheel();
        ring.stop_gesture();
        assert_eq!(ring.phase, Phase::Idle);
        assert!(!ring.wheel_open());
        assert_eq!(
            (ring.active(), ring.previous),
            (Glyph::Storm, Some(Glyph::Fire))
        );
        // a glyph not known gives way to the first known one of the ring, and previous stays valid
        ring.ensure_known(|glyph| glyph == Glyph::Gust || glyph == Glyph::Fire);
        assert_eq!(ring.active(), Glyph::Fire);
        assert_eq!(ring.previous, Some(Glyph::Gust));
        ring.ensure_known(|glyph| glyph == Glyph::Gust);
        assert_eq!(ring.active(), Glyph::Gust);
        assert_eq!(ring.previous, None);
    }

    #[test]
    fn a_grand_spell_released_on_time_is_about_a_quarter_stronger() {
        use shared::players::spells::power_of;
        let (precision, on_time) = precision_of(1.1, true);
        assert!(on_time);
        let (late, late_on_time) = precision_of(1.6, true);
        assert!(!late_on_time);
        let gain = power_of(precision) / power_of(late);
        assert!((1.2..1.3).contains(&gain), "{gain}");
        assert!(!precision_of(0.5, false).1);
    }
}
