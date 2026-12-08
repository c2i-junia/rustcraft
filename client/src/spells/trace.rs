//! The trace of a glyph: a staff in hand, the right button held freezes the view (the camera
//! does not turn, `camera_control_system`) and the mouse moves a cursor of ink from the middle of
//! the screen; released, the stroke is read (`glyphs::read`) and its spell cast toward where
//! the glyph's middle points, grand if it was traced across most of the view. A tap of the right
//! button casts the last glyph again, where the player looks; the left button casts sparks while
//! it is held.
//!
//! The cast goes with the frame's input (`PlayerFrameInput::cast`), which the prediction and
//! the server simulate alike.

use bevy::input::mouse::MouseMotion;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use shared::messages::NetworkAction;
use shared::players::blocks::held_item;
use shared::players::spells::glyphs::{self, Reading};
use shared::players::spells::{
    is_staff, ritual_circle, target, Glyph, Ritual, Spell, SpellCast, GRAND_REACH, REACH,
    RITUAL_COST,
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

/// A glyph whose box is this share of the smaller side of the window, or more, casts the grand
/// spell.
pub const GRAND_SHARE: f32 = 0.5;
/// A press of the right button shorter than this, in s, that moved the cursor less than this, in
/// px, is a tap: it casts the last glyph again.
const TAP_SECONDS: f32 = 0.3;
const TAP_PATH: f32 = 16.0;
/// The cursor adds a point to the stroke once it moved this far, in px.
const STEP: f32 = 2.0;
/// The stroke is read again for its colour this often while it is traced, in s.
const READ_EVERY: f32 = 0.06;
/// How long the ether flashes when a glyph asks more than is left, in s.
const ETHER_FLASH: f32 = 0.6;

/// What became of a glyph released, for the ink to show.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Release {
    /// It was cast: its ink flares into its ideal shape.
    Cast(Glyph),
    /// It was read as no glyph: its ink fizzles out.
    Fizzled,
    /// It was read, but is not known, or the ether is short: its ink dims and shakes.
    Refused(Glyph),
}

/// A stroke released: its points, in logical px from the middle of the screen (y down), what
/// became of it, and whether it was grand.
#[derive(Debug, Clone)]
pub struct Released {
    pub stroke: Vec<Vec2>,
    pub release: Release,
    pub grand: bool,
}

/// The trace of the local player, as it draws.
#[derive(Resource, Default, Debug)]
pub struct Trace {
    /// Whether the right button traces: the view is frozen.
    pub active: bool,
    /// The cursor, in logical px from the middle of the screen, y down.
    pub cursor: Vec2,
    /// The stroke so far.
    pub stroke: Vec<Vec2>,
    /// How long the trace has lasted, and how far the cursor went.
    seconds: f32,
    path: f32,
    /// The stroke as last read, for the colour of its ink, and when.
    pub reading: Option<Reading>,
    read_age: f32,
    /// Whether the stroke is large enough for the grand spell.
    pub grand: bool,
    /// The cast to send with the next simulated frame.
    pending: Option<SpellCast>,
    /// The last glyph cast, grand or not, and how precisely: a tap casts it again.
    last: Option<(Glyph, bool, f32)>,
    /// Whether the left button was pressed for the world: a press over a screen is not.
    left_armed: bool,
    /// The strokes released this frame, which the ink takes.
    pub released: Vec<Released>,
    /// Left of the red flash of the ether, in s.
    pub ether_flash: f32,
    /// Whether a staff was in hand in the last frame.
    staff_held: bool,
}

impl Trace {
    fn stop(&mut self) {
        self.active = false;
        self.stroke.clear();
        self.reading = None;
        self.grand = false;
    }
}

/// Whether `stroke` was traced large enough for the grand spell in a window of `window` logical
/// px.
pub fn is_grand(stroke: &[Vec2], window: Vec2) -> bool {
    let Some((min, max)) = bounds(stroke) else {
        return false;
    };
    let side = (max - min).max_element();
    side >= GRAND_SHARE * window.min_element()
}

/// The box of `stroke`.
pub fn bounds(stroke: &[Vec2]) -> Option<(Vec2, Vec2)> {
    let first = *stroke.first()?;
    Some(
        stroke
            .iter()
            .fold((first, first), |(min, max), p| (min.min(*p), max.max(*p))),
    )
}

/// The direction from `eyes` toward what the screen point `screen` (logical px from the top
/// left) shows, within the reach of a spell.
fn aim_through(
    camera: (&Camera, &Transform),
    screen: Vec2,
    world: &ClientWorldMap,
    eyes: Vec3,
    grand: bool,
) -> Option<Vec3> {
    let (camera, transform) = camera;
    let ray = camera
        .viewport_to_world(&GlobalTransform::from(*transform), screen)
        .ok()?;
    let reach = if grand { GRAND_REACH } else { REACH };
    // from the camera, which may be behind the player, as far as from the eyes
    let (point, _) = target(
        &world.blocks,
        ray.origin,
        ray.direction.as_vec3(),
        reach + ray.origin.distance(eyes),
    );
    (point - eyes).try_normalize()
}

/// Traces the glyphs of the local player and casts them, and its sparks.
#[allow(clippy::too_many_arguments)]
pub fn trace_glyphs(
    mut trace: ResMut<Trace>,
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
    trace.ether_flash = (trace.ether_flash - seconds).max(0.0);
    let delta: Vec2 = motion.read().map(|event| event.delta).sum();
    let (Ok(window), Ok(player), Ok(camera)) = (windows.single(), player.single(), camera.single())
    else {
        trace.stop();
        return;
    };
    let staff = held_item(player, &frame_inputs.0).is_some_and(is_staff);
    // a staff taken in hand tells how it is used
    if staff && !trace.staff_held {
        notice.0 = Some(shared_text("spells.hint"));
    }
    trace.staff_held = staff;
    let free = *ui_mode == UIMode::Closed && window.focused && !player.is_dead();
    if !staff || !free {
        trace.stop();
        trace.left_armed = false;
        return;
    }
    let size = Vec2::new(window.width(), window.height());
    let middle = size / 2.0;
    let eyes = frame_inputs.0.camera.translation;
    let creative = player.game_mode.is_creative();
    let book = player.spellbook;
    let affords = |spell: Spell, grand: bool, surcharge: f32| {
        creative || book.ether >= spell.cost(grand) * surcharge
    };

    // the right button: a glyph
    if mouse.just_pressed(MouseButton::Right) {
        trace.active = true;
        trace.cursor = Vec2::ZERO;
        trace.stroke = vec![Vec2::ZERO];
        trace.seconds = 0.0;
        trace.path = 0.0;
        trace.reading = None;
        trace.read_age = 0.0;
        trace.grand = false;
        sounds.write(PlayNamedSound {
            name: "spells/trace".into(),
            at: None,
            volume: 0.35,
            pitch: None,
        });
    }
    if trace.active && mouse.pressed(MouseButton::Right) {
        frame_inputs.0.inputs.insert(NetworkAction::Trace);
        trace.seconds += seconds;
        // the motion of the mouse, in about the pixels of the screen
        let moved = delta / window.scale_factor().max(0.5);
        let limit = middle - Vec2::splat(6.0);
        let cursor = (trace.cursor + moved).clamp(-limit, limit);
        trace.path += cursor.distance(trace.cursor);
        trace.cursor = cursor;
        if trace
            .stroke
            .last()
            .is_none_or(|last| last.distance(cursor) >= STEP)
        {
            trace.stroke.push(cursor);
        }
        trace.read_age += seconds;
        if trace.read_age >= READ_EVERY && trace.stroke.len() >= 6 {
            trace.read_age = 0.0;
            trace.reading = glyphs::read(&trace.stroke);
        }
        let grand = is_grand(&trace.stroke, size);
        if grand && !trace.grand {
            // the ink turns gold: a grand glyph
            sounds.write(PlayNamedSound {
                name: "spells/rune_circle".into(),
                at: None,
                volume: 0.45,
                pitch: Some(1.5),
            });
        }
        trace.grand = grand;
    }
    if trace.active && !mouse.pressed(MouseButton::Right) {
        let stroke = std::mem::take(&mut trace.stroke);
        let grand = trace.grand;
        let tapped = trace.seconds <= TAP_SECONDS && trace.path <= TAP_PATH;
        trace.stop();
        if tapped {
            // the last glyph again, where the player looks
            if let Some((glyph, grand, precision)) = trace.last {
                let spell = Spell::Glyph(glyph);
                if !affords(spell, grand, shared::players::spells::RECAST_SURCHARGE) {
                    trace.ether_flash = ETHER_FLASH;
                    notice.0 = Some(shared_text("spells.no_ether"));
                    play(&mut sounds, "spells/no_ether", 0.7);
                } else if let Some(aim) = aim_through(camera, middle, &world, eyes, grand) {
                    trace.pending = Some(SpellCast {
                        spell,
                        grand,
                        precision,
                        aim,
                        recast: true,
                    });
                    play(&mut sounds, glyph_sound(glyph), 0.8);
                    trace.released.push(Released {
                        stroke: glyph_at(glyph, Vec2::ZERO, 90.0),
                        release: Release::Cast(glyph),
                        grand,
                    });
                }
            }
            return;
        }
        let Some(reading) = glyphs::read(&stroke) else {
            play(&mut sounds, "spells/fizzle", 0.6);
            trace.released.push(Released {
                stroke,
                release: Release::Fizzled,
                grand,
            });
            return;
        };
        let glyph = reading.glyph;
        let spell = Spell::Glyph(glyph);
        // in a circle of rune stones, a ritual, dearer
        let feet = player.position - Vec3::Y * (player.height / 2.0);
        let ritual = Ritual::of(glyph).and_then(|_| ritual_circle(&world.blocks, feet));
        let affordable = match ritual {
            Some(_) => creative || book.ether >= RITUAL_COST,
            None => affords(spell, grand, 1.0),
        };
        let refused = if !book.knows(glyph, creative) {
            notice.0 = Some(trf(
                "spells.unknown",
                &[("glyph", &super::hud::glyph_name(glyph, false))],
            ));
            Some("spells/fizzle")
        } else if !affordable {
            trace.ether_flash = ETHER_FLASH;
            notice.0 = Some(shared_text("spells.no_ether"));
            Some("spells/no_ether")
        } else {
            None
        };
        if let Some(sound) = refused {
            play(&mut sounds, sound, 0.7);
            trace.released.push(Released {
                stroke,
                release: Release::Refused(glyph),
                grand,
            });
            return;
        }
        // toward where the middle of the glyph points
        let (min, max) = bounds(&stroke).unwrap_or_default();
        let centre = middle + (min + max) / 2.0;
        let Some(aim) = aim_through(camera, centre, &world, eyes, grand) else {
            return;
        };
        trace.pending = Some(SpellCast {
            spell,
            grand,
            precision: reading.precision,
            aim,
            recast: false,
        });
        trace.last = Some((glyph, grand, reading.precision));
        play(
            &mut sounds,
            glyph_sound(glyph),
            if grand { 1.0 } else { 0.8 },
        );
        trace.released.push(Released {
            stroke,
            release: Release::Cast(glyph),
            grand,
        });
    }

    // the left button: sparks, one each time the staff is rested, while held
    if mouse.just_pressed(MouseButton::Left) {
        trace.left_armed = true;
    }
    if !mouse.pressed(MouseButton::Left) {
        trace.left_armed = false;
    }
    let sparks = trace.left_armed
        && !trace.active
        && trace.pending.is_none()
        && book.spark_ms == 0
        && affords(Spell::Spark, false, 1.0);
    if sparks {
        if let Some(aim) = aim_through(camera, middle, &world, eyes, false) {
            trace.pending = Some(SpellCast {
                spell: Spell::Spark,
                grand: false,
                precision: 1.0,
                aim,
                recast: false,
            });
        }
    }
}

/// Sends the cast of the trace with the frame's input, which is simulated.
pub fn queue_cast(mut trace: ResMut<Trace>, mut frame_inputs: ResMut<CurrentFrameInputs>) {
    if let Some(cast) = trace.pending.take() {
        frame_inputs.0.cast = Some(cast);
    }
}

fn play(sounds: &mut MessageWriter<PlayNamedSound>, name: &str, volume: f32) {
    sounds.write(PlayNamedSound {
        name: name.into(),
        at: None,
        volume,
        pitch: None,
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
    fn a_glyph_across_half_the_view_is_grand() {
        let window = Vec2::new(1280.0, 720.0);
        let small = [Vec2::ZERO, Vec2::new(200.0, 100.0)];
        let large = [Vec2::ZERO, Vec2::new(380.0, 100.0)];
        assert!(!is_grand(&small, window));
        assert!(is_grand(&large, window));
        assert!(!is_grand(&[], window));
    }
}
