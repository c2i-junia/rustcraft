//! The ring of the glyphs: a staff in hand, the right button pressed freezes the view (the camera
//! does not turn, `camera_control_system`), and a flick of the mouse toward one of the eight
//! directions around the crosshair picks the glyph of that direction (`RING`). The view is given
//! back at once and the staff draws the glyph in the air; released, its spell goes where the
//! crosshair points. Held `CHARGE_SECONDS` after the pick, the spell is grand, and released
//! soon after (before `ON_TIME`), a little stronger. A player who waits without flicking sees
//! the ring, with the names and the costs, and pushes toward a glyph. A tap of the right button
//! casts the last glyph again; the left button cancels a gesture, and casts sparks while it is
//! held otherwise.
//!
//! The cast goes with the frame's input (`PlayerFrameInput::cast`), which the prediction and
//! the server simulate alike.

use std::f32::consts::FRAC_PI_4;

use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use shared::messages::NetworkAction;
use shared::players::blocks::held_item;
use shared::players::spells::{
    is_staff, ritual_circle, target, Glyph, Ritual, Spell, SpellCast, GRAND_REACH, REACH,
    RECAST_SURCHARGE, RITUAL_COST,
};
use shared::players::Player;

use super::glyph_sound;
use crate::audio::PlayNamedSound;
use crate::camera::CameraController;
use crate::i18n::trf;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::ui::hud::action_bar::ModActionBar;
use crate::ui::hud::UIMode;
use crate::world::ClientWorldMap;

/// The glyphs around the crosshair, clockwise from the top: each points the way its stroke went
/// (the updraft up, the gust across, the storm down).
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
/// How far the mouse goes, in logical px, to pick a glyph with a flick.
pub const FLICK: f32 = 30.0;
/// How long the right button is held without a flick before the ring shows, in s.
pub const RING_DELAY: f32 = 0.22;
/// The radius of the ring shown, in logical px; once shown, a glyph is picked this share of it
/// away from the middle.
pub const RING_RADIUS: f32 = 96.0;
const RING_PICK: f32 = 0.62;
/// How long the right button is held after the pick for the grand spell, in s.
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
/// A press of the right button shorter than this, in s, that moved the mouse less than this,
/// in px, is a tap: it casts the last glyph again.
const TAP_SECONDS: f32 = 0.25;
const TAP_PATH: f32 = 10.0;
/// How long the ether flashes when a glyph asks more than is left, in s.
const ETHER_FLASH: f32 = 0.6;
/// How long the ring shows the direction of a glyph just learned, in s.
pub const LEARNED_SECONDS: f32 = 2.6;

/// Where a gesture of the right button is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Phase {
    /// No gesture.
    #[default]
    Idle,
    /// The button is down and no glyph is picked yet: the view is frozen.
    Choosing,
    /// A glyph is picked and charges while the button is held.
    Charging(Glyph),
    /// The gesture was cancelled or refused: nothing more until the button is released.
    Spent,
}

/// What became of a glyph, for the ink to show where the staff drew it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Release {
    /// It was cast: it flares and fades, gold when grand, brighter when on time.
    Cast { grand: bool, on_time: bool },
    /// It is not known, or the ether is short: it dims and shakes.
    Refused,
    /// The left button cancelled it: it falls and greys.
    Cancelled,
}

/// A glyph released, for the ink.
#[derive(Debug, Clone, Copy)]
pub struct Released {
    pub glyph: Glyph,
    pub release: Release,
}

/// The gesture of the local player.
#[derive(Resource, Default, Debug)]
pub struct Ring {
    pub phase: Phase,
    /// Where the mouse went since the press, in logical px from the middle of the screen, y
    /// down, while choosing.
    pub pointer: Vec2,
    /// How long the button has been held, in s.
    pub held: f32,
    /// Whether the ring shows, with the names and the costs.
    pub open: bool,
    /// The charge of the glyph picked: 1 is the grand spell.
    pub charge: f32,
    /// How long ago the glyph was picked, in s: the staff draws it.
    pub drawn: f32,
    /// Whether the ether is short for the grand spell: the charge stops before it.
    pub short: bool,
    /// Whether the player stands in a circle of rune stones: the glyphs of the rituals cast them.
    pub ritual: bool,
    /// The cast to send with the next simulated frame.
    pending: Option<SpellCast>,
    /// The last glyph cast: a tap casts it again.
    last: Option<Glyph>,
    /// Whether the left button was pressed for the world: a press over a screen is not.
    left_armed: bool,
    /// The glyphs released this frame, which the ink takes.
    pub released: Vec<Released>,
    /// Left of the red flash of the ether, in s.
    pub ether_flash: f32,
    /// The glyph just learned, its direction lit on the ring, and for how long still, in s.
    pub learned: Option<(Glyph, f32)>,
    /// Whether a staff was in hand in the last frame.
    staff_held: bool,
}

impl Ring {
    /// Whether the view is frozen: a glyph is being chosen.
    pub fn frozen(&self) -> bool {
        self.phase == Phase::Choosing
    }

    /// Whether the glyph picked is charged for the grand spell.
    pub fn grand(&self) -> bool {
        matches!(self.phase, Phase::Charging(_)) && self.charge >= 1.0
    }

    /// The glyph under the pointer while choosing, once it left the middle.
    pub fn aimed(&self) -> Option<Glyph> {
        (self.phase == Phase::Choosing && self.pointer.length() >= 12.0)
            .then(|| RING[sector_of(self.pointer)])
    }

    fn stop(&mut self) {
        self.phase = Phase::Idle;
        self.pointer = Vec2::ZERO;
        self.held = 0.0;
        self.open = false;
        self.charge = 0.0;
        self.drawn = 0.0;
        self.short = false;
        self.ritual = false;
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

/// Casts the glyphs of the local player by the ring, and its sparks.
#[allow(clippy::too_many_arguments)]
pub fn cast_with_ring(
    mut ring: ResMut<Ring>,
    mut motion: MessageReader<MouseMotion>,
    mouse: Res<ButtonInput<MouseButton>>,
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
    if let Some((_, left)) = &mut ring.learned {
        *left -= seconds;
        if *left <= 0.0 {
            ring.learned = None;
        }
    }
    let delta: Vec2 = motion.read().map(|event| event.delta).sum();
    let (Ok(window), Ok(player), Ok(camera)) = (windows.single(), player.single(), camera.single())
    else {
        ring.stop();
        return;
    };
    let staff = held_item(player, &frame_inputs.0).is_some_and(is_staff);
    // a staff taken in hand tells how it is used
    if staff && !ring.staff_held {
        notice.0 = Some(shared_text("spells.hint"));
    }
    ring.staff_held = staff;
    let free = *ui_mode == UIMode::Closed && window.focused && !player.is_dead();
    if !staff || !free {
        ring.stop();
        ring.left_armed = false;
        return;
    }
    let eyes = frame_inputs.0.camera.translation;
    let creative = player.game_mode.is_creative();
    let book = player.spellbook;
    let affords = |spell: Spell, grand: bool, surcharge: f32| {
        creative || book.ether >= spell.cost(grand) * surcharge
    };
    let feet = player.position - Vec3::Y * (player.height / 2.0);

    // the right button: a gesture
    if mouse.just_pressed(MouseButton::Right) && ring.phase == Phase::Idle {
        ring.stop();
        ring.phase = Phase::Choosing;
        play(&mut sounds, "spells/trace", 0.3, Some(1.3));
    }
    if ring.phase != Phase::Idle && mouse.pressed(MouseButton::Right) {
        // the staff is raised: the others see the motes, the storm may be learned
        frame_inputs.0.inputs.insert(NetworkAction::Trace);
        ring.held += seconds;
        ring.ritual = ritual_circle(&world.blocks, feet).is_some();
        match ring.phase {
            Phase::Choosing => {
                // the motion of the mouse, in about the pixels of the screen
                let moved = delta / window.scale_factor().max(0.5);
                let limit = RING_RADIUS * 1.15;
                ring.pointer = (ring.pointer + moved).clamp_length_max(limit);
                let distance = ring.pointer.length();
                if !ring.open && ring.held >= RING_DELAY && distance < FLICK {
                    ring.open = true;
                    play(&mut sounds, "spells/rune_circle", 0.25, Some(1.9));
                }
                let pick = if ring.open {
                    RING_RADIUS * RING_PICK
                } else {
                    FLICK
                };
                if distance >= pick {
                    let glyph = RING[sector_of(ring.pointer)];
                    if book.knows(glyph, creative) {
                        ring.phase = Phase::Charging(glyph);
                        ring.charge = 0.0;
                        ring.drawn = 0.0;
                        play(&mut sounds, glyph_sound(glyph), 0.35, Some(1.4));
                    } else {
                        notice.0 = Some(trf(
                            "spells.unknown",
                            &[("glyph", &super::hud::glyph_name(glyph, false))],
                        ));
                        play(&mut sounds, "spells/fizzle", 0.6, None);
                        ring.released.push(Released {
                            glyph,
                            release: Release::Refused,
                        });
                        ring.phase = Phase::Spent;
                    }
                }
            }
            Phase::Charging(glyph) => {
                ring.drawn += seconds;
                // a ritual is never grand, nor a glyph the ether is short for
                let room = !ring.ritual && affords(Spell::Glyph(glyph), true, 1.0);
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
            Phase::Idle | Phase::Spent => {}
        }
    }
    // the left button cancels a gesture
    if mouse.just_pressed(MouseButton::Left) {
        match ring.phase {
            Phase::Choosing | Phase::Charging(_) => {
                if let Phase::Charging(glyph) = ring.phase {
                    ring.released.push(Released {
                        glyph,
                        release: Release::Cancelled,
                    });
                }
                play(&mut sounds, "spells/fizzle", 0.4, Some(1.2));
                ring.phase = Phase::Spent;
                ring.open = false;
            }
            Phase::Idle => ring.left_armed = true,
            Phase::Spent => {}
        }
    }
    if ring.phase != Phase::Idle && !mouse.pressed(MouseButton::Right) {
        let phase = ring.phase;
        let tapped = !ring.open && ring.held <= TAP_SECONDS && ring.pointer.length() <= TAP_PATH;
        let charge = ring.charge;
        let in_circle = ring.ritual;
        ring.stop();
        match phase {
            Phase::Choosing if tapped => {
                // the last glyph again, where the player looks
                if let Some(glyph) = ring.last {
                    let spell = Spell::Glyph(glyph);
                    if !affords(spell, false, RECAST_SURCHARGE) {
                        short_of_ether(&mut ring, &mut notice, &mut sounds, glyph);
                    } else if let Some(aim) = aim_at_crosshair(camera, window, &world, eyes, false)
                    {
                        ring.pending = Some(SpellCast {
                            spell,
                            grand: false,
                            precision: PRECISION,
                            aim,
                            recast: true,
                        });
                        play(&mut sounds, glyph_sound(glyph), 0.8, None);
                        ring.released.push(Released {
                            glyph,
                            release: Release::Cast {
                                grand: false,
                                on_time: false,
                            },
                        });
                    }
                }
            }
            Phase::Charging(glyph) => {
                let spell = Spell::Glyph(glyph);
                let ritual = Ritual::of(glyph).filter(|_| in_circle);
                let grand = charge >= 1.0 && ritual.is_none();
                let (precision, on_time) = precision_of(charge, grand);
                let affordable = match ritual {
                    Some(_) => creative || book.ether >= RITUAL_COST,
                    None => affords(spell, grand, 1.0),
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
                    ring.last = Some(glyph);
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
            // released in the middle, or after a cancel: nothing
            Phase::Choosing | Phase::Idle | Phase::Spent => {}
        }
    }

    // the left button: sparks, one each time the staff is rested, while held
    if !mouse.pressed(MouseButton::Left) {
        ring.left_armed = false;
    }
    let sparks = ring.left_armed
        && ring.phase == Phase::Idle
        && ring.pending.is_none()
        && book.spark_ms == 0
        && affords(Spell::Spark, false, 1.0);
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

/// Lights the direction of a glyph just learned on the ring.
pub fn show_learned(mut learned: MessageReader<super::LearnedGlyph>, mut ring: ResMut<Ring>) {
    if let Some(super::LearnedGlyph(glyph)) = learned.read().last() {
        ring.learned = Some((*glyph, LEARNED_SECONDS));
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
