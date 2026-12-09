//! The ink of the glyphs, drawn over the world a little in front of the eyes: the ready glyph,
//! small under the crosshair; the wheel around the crosshair while the ready glyph is chosen; the
//! glyph the staff draws in the air while it charges, the charge around the crosshair, golden
//! once grand, and the circle on the ground where the spell will land, which widens with the
//! charge. Released, the glyph flares and fades, or dims and shakes when refused, or falls when
//! cancelled. The glyphs of the other wizards flare in the air before them, and the circles of
//! the grand spells turn on the ground where they will strike.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::prelude::*;
use shared::players::blocks::held_item;
use shared::players::spells::{
    is_staff, Glyph, Ritual, Spell, BLINK_REACH, GRAND_BLINK_REACH, SELF_LIFT_REACH,
};
use shared::players::Player;

use super::ring::{
    crosshair_target, glyph_at, sector_direction, sector_of_glyph, Phase, Release, Released, Ring,
    ON_TIME, RING, RING_RADIUS, WHEEL_DEADZONE,
};
use super::{glyph_colour, SeenCast};
use crate::camera::CameraController;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState};
use crate::ui::hud::UIMode;
use crate::world::rendering::render_scale::from_window;
use crate::world::ClientWorldMap;

/// The ink, drawn over everything, and its glow, wider and fainter.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct InkGizmos;
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct GlowGizmos;
/// The thin lines of the ring, drawn over everything.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct RingGizmos;
/// The runes in the world: the glyphs of the others, the circles; hidden behind the blocks.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct RuneGizmos;

/// How far in front of the camera the ink is drawn, in blocks: nearer than any block.
const INK_DEPTH: f32 = 0.3;
/// The gold of a grand glyph.
pub const GOLD: LinearRgba = LinearRgba::rgb(1.0, 0.82, 0.3);
/// Where the staff draws its glyph, as shares of the window from its middle (y down), and how
/// large, in logical px, normal and grand.
const STAFF_GLYPH_AT: Vec2 = Vec2::new(0.2, 0.08);
const STAFF_GLYPH_SIZE: (f32, f32) = (58.0, 84.0);
/// How long the staff takes to draw the glyph, in s.
const DRAW_SECONDS: f32 = 0.18;
/// The radius of the charge around the crosshair, in logical px.
const CHARGE_RADIUS: f32 = 22.0;
/// Where the ready glyph shows under the crosshair, in logical px from its middle (y down), and
/// how large.
const READY_AT: Vec2 = Vec2::new(0.0, 34.0);
const READY_SIZE: f32 = 18.0;

/// A glyph released, fading where the staff drew it.
struct Fading {
    released: Released,
    age: f32,
}

/// A glyph in the world: one another wizard cast, flaring before it.
struct WorldGlyph {
    glyph: Glyph,
    centre: Vec3,
    facing: Vec3,
    size: f32,
    age: f32,
}

/// A circle of runes on the ground where a grand spell gathers, until it strikes.
struct RuneCircle {
    glyph: Glyph,
    centre: Vec3,
    radius: f32,
    age: f32,
    lasts: f32,
}

#[derive(Resource, Default)]
struct Inks {
    fading: Vec<Fading>,
    glyphs: Vec<WorldGlyph>,
    circles: Vec<RuneCircle>,
    /// How open the wheel is shown, 0 to 1, for it to unfold.
    ring_open: f32,
}

/// How long a glyph released takes to fade, a glyph in the world to flare and fade, in s.
const FLARE_SECONDS: f32 = 0.7;
const FIZZLE_SECONDS: f32 = 0.45;
const WORLD_GLYPH_SECONDS: f32 = 1.1;

pub fn ink_plugin(app: &mut App) {
    app.init_gizmo_group::<InkGizmos>()
        .init_gizmo_group::<GlowGizmos>()
        .init_gizmo_group::<RingGizmos>()
        .init_gizmo_group::<RuneGizmos>()
        .init_resource::<Inks>()
        .add_systems(Startup, configure_gizmos)
        .add_systems(
            Update,
            (take_casts, draw_ink, draw_landing, draw_world_runes)
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game))
                .run_if(crate::features::feature_enabled(
                    shared::features::ids::MAGIC,
                )),
        )
        .add_systems(OnExit(GameState::Game), |mut inks: ResMut<Inks>| {
            *inks = Inks::default();
        });
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (ink, _) = store.config_mut::<InkGizmos>();
    ink.line.width = 4.0;
    ink.line.joints = GizmoLineJoint::Round(4);
    ink.depth_bias = -1.0;
    let (glow, _) = store.config_mut::<GlowGizmos>();
    glow.line.width = 14.0;
    glow.line.joints = GizmoLineJoint::Round(4);
    glow.depth_bias = -1.0;
    let (ring, _) = store.config_mut::<RingGizmos>();
    ring.line.width = 2.0;
    ring.line.joints = GizmoLineJoint::Round(4);
    ring.depth_bias = -1.0;
    let (runes, _) = store.config_mut::<RuneGizmos>();
    runes.line.width = 3.0;
    runes.line.joints = GizmoLineJoint::Round(4);
}

/// The world point a screen point (logical px of the window from its middle, y down) shows,
/// `INK_DEPTH` in front of the camera, whose viewport is smaller than the window under a render
/// scale below 100 %.
fn on_screen(camera: (&Camera, &GlobalTransform), middle: Vec2, point: Vec2) -> Option<Vec3> {
    let window = middle * 2.0;
    let viewport = camera.0.logical_viewport_size().unwrap_or(window);
    let at = from_window(middle + point, window, viewport);
    let ray = camera.0.viewport_to_world(camera.1, at).ok()?;
    Some(ray.origin + ray.direction.as_vec3() * INK_DEPTH)
}

/// The points of an arc on the screen about `centre`, from `from` to `to` (radians, 0 up,
/// clockwise).
fn arc(centre: Vec2, radius: f32, from: f32, to: f32) -> impl Iterator<Item = Vec2> {
    let steps = (((to - from).abs() / TAU) * 64.0).ceil().max(2.0) as usize;
    (0..=steps).map(move |i| {
        let angle = from + (to - from) * i as f32 / steps as f32;
        centre + Vec2::new(angle.sin(), -angle.cos()) * radius
    })
}

/// The first `share` of `points`, along their length.
fn drawn_part(points: &[Vec2], share: f32) -> Vec<Vec2> {
    let length: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = length * share.clamp(0.0, 1.0);
    let mut out = Vec::with_capacity(points.len());
    let Some(first) = points.first() else {
        return out;
    };
    out.push(*first);
    for w in points.windows(2) {
        let step = w[0].distance(w[1]);
        if left >= step {
            out.push(w[1]);
            left -= step;
        } else {
            if step > 0.0 {
                out.push(w[0].lerp(w[1], left / step));
            }
            break;
        }
    }
    out
}

/// Takes the casts the server told of: another wizard's glyph flares before it, a grand spell
/// opens its circle where it strikes.
fn take_casts(
    mut seen: MessageReader<SeenCast>,
    mut inks: ResMut<Inks>,
    me: Query<&Player, With<CurrentPlayerMarker>>,
) {
    let me = me.single().map(|player| player.id).ok();
    for SeenCast(cast) in seen.read() {
        let Spell::Glyph(glyph) = cast.spell else {
            continue;
        };
        let facing = (cast.to - cast.from).normalize_or(Vec3::X);
        if Some(cast.caster) != me {
            inks.glyphs.push(WorldGlyph {
                glyph,
                centre: cast.from + facing * 1.4,
                facing,
                size: if cast.grand { 2.4 } else { 1.1 },
                age: 0.0,
            });
        }
        if let Some((_, centre)) = cast.ritual {
            // the circle of the stones flares
            inks.circles.push(RuneCircle {
                glyph,
                centre: centre.as_vec3() + Vec3::new(0.5, 0.05, 0.5),
                radius: 5.6,
                age: 0.0,
                lasts: 2.2,
            });
        } else if cast.grand {
            let lasts =
                shared::players::spells::travel_ms(cast.spell, true, cast.from.distance(cast.to))
                    as f32
                    / 1000.0;
            let (centre, radius) = match glyph {
                Glyph::Fire => (cast.to, 9.0),
                Glyph::Storm => (cast.to, 9.0),
                Glyph::Frost | Glyph::Bloom => (cast.to, 7.0),
                Glyph::Wall => (cast.to, 6.0),
                // at the caster's feet
                Glyph::Blink | Glyph::Lift | Glyph::Gust => (cast.from - Vec3::Y * 1.5, 2.5),
            };
            inks.circles.push(RuneCircle {
                glyph,
                centre: centre + Vec3::Y * 0.05,
                radius,
                age: 0.0,
                lasts: lasts.max(1.2),
            });
        }
    }
}

/// Draws the ready glyph, the wheel, the glyph of the staff, the charge and the glyphs released,
/// in front of the camera.
#[allow(clippy::too_many_arguments)]
fn draw_ink(
    mut ring: ResMut<Ring>,
    mut inks: ResMut<Inks>,
    camera: Query<(&Camera, &Transform), With<CameraController>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    ui_mode: Res<UIMode>,
    frame_inputs: Res<CurrentFrameInputs>,
    time: Res<Time>,
    mut ink: Gizmos<InkGizmos>,
    mut glow: Gizmos<GlowGizmos>,
    mut lines: Gizmos<RingGizmos>,
) {
    let seconds = time.delta_secs();
    let released: Vec<Released> = std::mem::take(&mut ring.released);
    inks.fading.extend(
        released
            .into_iter()
            .map(|released| Fading { released, age: 0.0 }),
    );
    let (Ok((camera, transform)), Ok(window)) = (camera.single(), windows.single()) else {
        return;
    };
    let global = GlobalTransform::from(*transform);
    let camera = (camera, &global);
    let size = Vec2::new(window.width(), window.height());
    let middle = size / 2.0;
    let elapsed = time.elapsed_secs();
    let rotation = transform.rotation;
    let staff_at = size * STAFF_GLYPH_AT;
    let player = player.single().ok();
    let book = player.map(|player| (player.spellbook, player.game_mode.is_creative()));
    let strip = |points: &[Vec2]| -> Vec<Vec3> {
        points
            .iter()
            .filter_map(|p| on_screen(camera, middle, *p))
            .collect()
    };

    // the ready glyph, small under the crosshair, while it is not charged nor chosen
    let staff = player.is_some_and(|player| {
        !player.is_dead() && held_item(player, &frame_inputs.0).is_some_and(is_staff)
    });
    if staff
        && window.focused
        && *ui_mode == UIMode::Closed
        && !ring.wheel_visible()
        && !matches!(ring.phase, Phase::Charging(_))
    {
        let active = ring.active();
        let base = glyph_colour(Some(active));
        let colour = if ring.ritual && Ritual::of(active).is_some() {
            mix(base, GOLD, 0.6)
        } else {
            base
        };
        // brighter while its name shows
        let alpha = 0.7 + 0.3 * (ring.ready_shown / 0.4).min(1.0);
        let points = strip(&glyph_at(active, READY_AT, READY_SIZE));
        glow.linestrip(points.clone(), Color::from(colour).with_alpha(0.18 * alpha));
        ink.linestrip(points, Color::from(colour).with_alpha(alpha));
    }

    // the wheel, unfolding (only once past the quick-tap grace so a tap never flashes it)
    let learned = ring.learned;
    let shown = ring.wheel_visible() || learned.is_some();
    inks.ring_open = if shown {
        (inks.ring_open + seconds / 0.12).min(1.0)
    } else {
        0.0
    };
    if shown {
        let open = inks.ring_open;
        let radius = RING_RADIUS * (0.8 + 0.2 * open);
        let edge = if ring.ritual {
            GOLD
        } else {
            LinearRgba::rgb(1.0, 0.87, 0.63)
        };
        let faint = |k: f32| Color::from(edge).with_alpha(k * open);
        lines.linestrip(
            strip(&arc(Vec2::ZERO, radius, 0.0, TAU).collect::<Vec<_>>()),
            faint(0.6),
        );
        // the middle, where letting go changes nothing
        lines.linestrip(
            strip(&arc(Vec2::ZERO, WHEEL_DEADZONE, 0.0, TAU).collect::<Vec<_>>()),
            faint(0.25),
        );
        let highlighted = ring.highlighted();
        let active = ring.wheel_open().then(|| ring.active());
        for (index, glyph) in RING.into_iter().enumerate() {
            let at = sector_direction(index) * radius;
            let known = book.is_none_or(|(book, creative)| book.knows(glyph, creative));
            let lit = learned.is_some_and(|(g, left)| g == glyph && left > 0.0);
            let on = highlighted == Some(glyph) || lit;
            let colour = if known {
                glyph_colour(Some(glyph))
            } else {
                LinearRgba::rgb(0.42, 0.42, 0.46)
            };
            let pulse = if lit {
                1.0 + 0.35 * (elapsed * 8.0).sin()
            } else {
                1.0
            };
            let side = if on { 34.0 } else { 26.0 } * pulse;
            let points = strip(&glyph_at(glyph, at, side));
            let alpha = open
                * if on {
                    1.0
                } else if known {
                    0.8
                } else {
                    0.55
                };
            if on {
                glow.linestrip(
                    points.clone(),
                    Color::from(scale(colour, 1.2)).with_alpha(0.35 * alpha),
                );
                // the sector, between two ticks
                let angle = index as f32 * std::f32::consts::FRAC_PI_4;
                let half = std::f32::consts::FRAC_PI_8;
                for side in [-half, half] {
                    let dir = Vec2::new((angle + side).sin(), -(angle + side).cos());
                    lines.line(
                        on_screen(camera, middle, dir * WHEEL_DEADZONE).unwrap_or_default(),
                        on_screen(camera, middle, dir * (radius + 30.0)).unwrap_or_default(),
                        Color::from(colour).with_alpha(0.5 * open),
                    );
                }
                lines.linestrip(
                    strip(
                        &arc(Vec2::ZERO, radius + 30.0, angle - half, angle + half)
                            .collect::<Vec<_>>(),
                    ),
                    Color::from(colour).with_alpha(0.5 * open),
                );
            } else if active == Some(glyph) {
                // the glyph ready now: a faint halo
                lines.linestrip(
                    strip(&arc(at, 22.0, 0.0, TAU).collect::<Vec<_>>()),
                    Color::from(colour).with_alpha(0.45 * open),
                );
            }
            ink.linestrip(points, Color::from(scale(colour, pulse)).with_alpha(alpha));
            if !known {
                // a small padlock over the glyph
                let lock = at + Vec2::new(12.0, -12.0);
                let body = [
                    lock + Vec2::new(-5.0, -1.0),
                    lock + Vec2::new(5.0, -1.0),
                    lock + Vec2::new(5.0, 7.0),
                    lock + Vec2::new(-5.0, 7.0),
                    lock + Vec2::new(-5.0, -1.0),
                ];
                let shackle: Vec<Vec2> =
                    arc(lock + Vec2::new(0.0, -1.0), 3.5, -FRAC_PI_2, FRAC_PI_2).collect();
                let grey = Color::from(LinearRgba::rgb(0.8, 0.8, 0.82)).with_alpha(open);
                lines.linestrip(strip(&body), grey);
                lines.linestrip(strip(&shackle), grey);
            }
        }
        if ring.wheel_open() {
            if let Some(at) = on_screen(camera, middle, ring.pointer) {
                ink.circle(
                    Isometry3d::new(at, rotation),
                    INK_DEPTH * 0.006,
                    Color::from(LinearRgba::rgb(1.0, 0.96, 0.85)),
                );
            }
        }
    }

    // the glyph charged: the staff draws it, and its charge fills around the crosshair
    if let Phase::Charging(glyph) = ring.phase {
        let charge = ring.charge;
        let grand = charge >= 1.0;
        let on_time = grand && charge <= ON_TIME;
        let base = glyph_colour(Some(glyph));
        let colour = mix(
            base,
            GOLD,
            (charge.min(1.0) * 0.5).max(if grand { 0.55 } else { 0.0 }),
        );
        let side = STAFF_GLYPH_SIZE.0 + (STAFF_GLYPH_SIZE.1 - STAFF_GLYPH_SIZE.0) * charge.min(1.0);
        let shimmer = 1.0 + 0.15 * (elapsed * 9.0).sin();
        let shape = glyph_at(glyph, staff_at, side);
        let part = drawn_part(&shape, ring.drawn / DRAW_SECONDS);
        let points = strip(&part);
        glow.linestrip(
            points.clone(),
            Color::from(scale(colour, shimmer)).with_alpha(if on_time { 0.6 } else { 0.3 }),
        );
        ink.linestrip(points, Color::from(scale(colour, shimmer * 1.1)));

        // the charge: a ring filling from the top, gold when full, bright in the window of
        // the release on time, red when the ether is short
        let track = strip(&arc(Vec2::ZERO, CHARGE_RADIUS, 0.0, TAU).collect::<Vec<_>>());
        lines.linestrip(track, Color::from(LinearRgba::WHITE).with_alpha(0.18));
        let filled = charge.min(1.0);
        let fill_colour = if ring.short && charge >= 0.9 {
            LinearRgba::rgb(1.0, 0.43, 0.35)
        } else if grand {
            GOLD
        } else {
            base
        };
        let flash = if on_time {
            1.3 + 0.3 * (elapsed * 20.0).sin()
        } else {
            1.0
        };
        let fill = strip(&arc(Vec2::ZERO, CHARGE_RADIUS, 0.0, filled * TAU).collect::<Vec<_>>());
        if on_time {
            glow.linestrip(fill.clone(), Color::from(GOLD).with_alpha(0.45));
        }
        ink.linestrip(fill, Color::from(scale(fill_colour, flash)));
    }

    for fading in &mut inks.fading {
        fading.age += seconds;
        let Released { glyph, release } = fading.released;
        let age = fading.age;
        let shape = |side: f32, offset: Vec2| glyph_at(glyph, staff_at + offset, side);
        match release {
            Release::Cast { grand, on_time } => {
                let left = (1.0 - age / FLARE_SECONDS).max(0.0);
                let base = glyph_colour(Some(glyph));
                let colour = if grand { mix(base, GOLD, 0.5) } else { base };
                let swell = 1.0 + 0.35 * (age / FLARE_SECONDS);
                let side = if grand {
                    STAFF_GLYPH_SIZE.1
                } else {
                    STAFF_GLYPH_SIZE.0
                } * swell;
                let points = strip(&shape(side, Vec2::ZERO));
                let flare = (0.8 + 0.5 * left.powf(0.7)) * if on_time { 1.3 } else { 1.0 };
                glow.linestrip(
                    points.clone(),
                    Color::from(scale(colour, flare)).with_alpha(0.35 * left),
                );
                ink.linestrip(points, Color::from(scale(colour, flare)).with_alpha(left));
            }
            Release::Refused | Release::Cancelled => {
                let left = (1.0 - age / FIZZLE_SECONDS).max(0.0);
                let (colour, offset) = match release {
                    // it shakes, dim
                    Release::Refused => (
                        mix(
                            glyph_colour(Some(glyph)),
                            LinearRgba::rgb(0.3, 0.3, 0.35),
                            0.6,
                        ),
                        Vec2::X * (age * 60.0).sin() * 10.0 * left,
                    ),
                    // it falls and greys
                    _ => (
                        LinearRgba::rgb(0.55, 0.4, 0.45),
                        Vec2::Y * age * age * 900.0,
                    ),
                };
                let points = strip(&shape(STAFF_GLYPH_SIZE.0, offset));
                ink.linestrip(points, Color::from(colour).with_alpha(left));
            }
        }
    }
    inks.fading.retain(|fading| {
        fading.age
            < match fading.released.release {
                Release::Cast { .. } => FLARE_SECONDS,
                _ => FIZZLE_SECONDS,
            }
    });
}

/// How wide the circle on the ground is where `glyph` lands, normal and grand, in blocks.
fn landing_radius(glyph: Glyph) -> (f32, f32) {
    match glyph {
        Glyph::Fire => (2.2, 9.0),
        Glyph::Wall => (3.0, 6.0),
        Glyph::Frost => (4.5, 7.0),
        Glyph::Storm => (2.5, 9.0),
        Glyph::Blink => (1.1, 1.6),
        Glyph::Bloom => (6.0, 7.0),
        Glyph::Lift => (1.6, 2.6),
        Glyph::Gust => (2.0, 3.5),
    }
}

/// Draws on the ground where the glyph charged will land, wider as it charges.
fn draw_landing(
    ring: Res<Ring>,
    camera: Query<(&Camera, &Transform), With<CameraController>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    world: Res<ClientWorldMap>,
    frame_inputs: Res<CurrentFrameInputs>,
    time: Res<Time>,
    mut runes: Gizmos<RuneGizmos>,
) {
    let Phase::Charging(glyph) = ring.phase else {
        return;
    };
    let (Ok(camera), Ok(window), Ok(player)) = (camera.single(), windows.single(), player.single())
    else {
        return;
    };
    let eyes = frame_inputs.0.camera.translation;
    let grand = ring.grand();
    let Some((mut point, _)) = crosshair_target(camera, window, &world, eyes, grand) else {
        return;
    };
    let feet = player.position - Vec3::Y * (player.height / 2.0);
    match glyph {
        // under the feet when aimed near them
        Glyph::Lift if point.distance(feet) <= SELF_LIFT_REACH => point = feet,
        // no farther than the step goes
        Glyph::Blink => {
            let reach = if grand {
                GRAND_BLINK_REACH
            } else {
                BLINK_REACH
            };
            point = eyes + (point - eyes).clamp_length_max(reach);
        }
        // a cone before the caster
        Glyph::Gust => point = eyes + (point - eyes).clamp_length_max(8.0),
        _ => {}
    }
    let (normal, large) = landing_radius(glyph);
    let k = ring.charge.min(1.0);
    let radius = normal + (large - normal) * k * k;
    let colour = if grand {
        mix(glyph_colour(Some(glyph)), GOLD, 0.5)
    } else {
        glyph_colour(Some(glyph))
    };
    let elapsed = time.elapsed_secs();
    let flat = Quat::from_rotation_x(-FRAC_PI_2);
    let centre = point + Vec3::Y * 0.06;
    let c = |a: f32| Color::from(colour).with_alpha(a);
    runes.circle(Isometry3d::new(centre, flat), radius, c(0.9));
    runes.circle(Isometry3d::new(centre, flat), 0.25, c(0.9));
    // dashes turning inside, and a cross at the middle
    let dashes = 16;
    let spin = elapsed * 0.8;
    for i in 0..dashes {
        let from = i as f32 / dashes as f32 * TAU + spin;
        let to = from + TAU / dashes as f32 * 0.5;
        let at = |angle: f32| centre + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius * 0.78;
        runes.line(at(from), at(to), c(0.55));
    }
    let arm = 0.6_f32.min(radius * 0.3);
    runes.line(centre - Vec3::X * arm, centre + Vec3::X * arm, c(0.6));
    runes.line(centre - Vec3::Z * arm, centre + Vec3::Z * arm, c(0.6));
}

/// Draws the glyphs of the other wizards before them, and the circles of the grand spells.
fn draw_world_runes(mut inks: ResMut<Inks>, time: Res<Time>, mut runes: Gizmos<RuneGizmos>) {
    let seconds = time.delta_secs();
    let elapsed = time.elapsed_secs();
    for glyph in &mut inks.glyphs {
        glyph.age += seconds;
        let t = glyph.age / WORLD_GLYPH_SECONDS;
        let left = (1.0 - t).max(0.0);
        let right = glyph.facing.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(glyph.facing).normalize_or(Vec3::Y);
        let size = glyph.size * (1.0 + 0.2 * t);
        let colour = glyph_colour(Some(glyph.glyph));
        let points: Vec<Vec3> = glyph
            .glyph
            .ideal()
            .into_iter()
            .map(|p| glyph.centre + right * (p.x - 0.5) * size - up * (p.y - 0.5) * size)
            .collect();
        runes.linestrip(points, Color::from(scale(colour, 1.2)).with_alpha(left));
    }
    inks.glyphs.retain(|glyph| glyph.age < WORLD_GLYPH_SECONDS);

    for circle in &mut inks.circles {
        circle.age += seconds;
        let t = (circle.age / circle.lasts).min(1.0);
        // it opens, brightens toward the strike, and flashes out after
        let open = (circle.age / 0.4).min(1.0);
        let fade = if circle.age > circle.lasts {
            (1.0 - (circle.age - circle.lasts) / 0.5).max(0.0)
        } else {
            1.0
        };
        let bright = 0.7 + 0.5 * t * t;
        let colour = mix(glyph_colour(Some(circle.glyph)), GOLD, 0.25);
        let c = |k: f32| Color::from(scale(colour, bright * k)).with_alpha(fade);
        let flat = Quat::from_rotation_x(-FRAC_PI_2);
        let r = circle.radius * open;
        runes.circle(Isometry3d::new(circle.centre, flat), r, c(1.0));
        runes.circle(Isometry3d::new(circle.centre, flat), r * 0.82, c(0.7));
        runes.circle(Isometry3d::new(circle.centre, flat), r * 0.3, c(0.9));
        // the glyph, large in the middle, and small runes around turning between the rings
        let spin = elapsed * 0.6;
        let turn = Quat::from_rotation_y(spin);
        let glyph_points: Vec<Vec3> = circle
            .glyph
            .ideal()
            .into_iter()
            .map(|p| {
                circle.centre + turn * Vec3::new((p.x - 0.5) * r * 0.5, 0.0, (p.y - 0.5) * r * 0.5)
            })
            .collect();
        runes.linestrip(glyph_points, c(1.2));
        let runes_around = 12;
        for i in 0..runes_around {
            let angle = i as f32 / runes_around as f32 * TAU - spin * 1.5;
            let at = circle.centre + Vec3::new(angle.cos(), 0.0, angle.sin()) * r * 0.91;
            let along = Vec3::new(-angle.sin(), 0.0, angle.cos());
            let out = Vec3::new(angle.cos(), 0.0, angle.sin());
            let s = r * 0.05;
            // a small rune: a stroke across the ring and a tick
            runes.line(at - out * s, at + out * s, c(1.0));
            let tick = if i % 2 == 0 { along } else { -along };
            runes.line(at + out * s, at + out * s * 0.2 + tick * s, c(1.0));
        }
        // the spokes, which close in as it gathers
        for i in 0..6 {
            let angle = i as f32 / 6.0 * TAU + spin * 0.5;
            let dir = Vec3::new(angle.cos(), 0.0, angle.sin());
            runes.line(
                circle.centre + dir * r * 0.3,
                circle.centre + dir * r * (0.82 - 0.4 * t),
                c(0.6),
            );
        }
        // the light rises from it as it nears its strike
        if t > 0.5 {
            let rise = (t - 0.5) * 2.0;
            for i in 0..8 {
                let angle = i as f32 / 8.0 * TAU + spin;
                let foot = circle.centre + Vec3::new(angle.cos(), 0.0, angle.sin()) * r;
                runes.line(foot, foot + Vec3::Y * rise * 4.0, c(0.5 * rise));
            }
        }
    }
    inks.circles
        .retain(|circle| circle.age < circle.lasts + 0.5);
}

/// The middle of the sector of `glyph` on the wheel shown, in logical px from the middle of the
/// screen, y down: where the labels go (`hud`).
pub fn ring_spot(glyph: Glyph) -> Vec2 {
    sector_direction(sector_of_glyph(glyph)) * RING_RADIUS
}

fn scale(colour: LinearRgba, k: f32) -> LinearRgba {
    LinearRgba::rgb(colour.red * k, colour.green * k, colour.blue * k)
}

fn mix(a: LinearRgba, b: LinearRgba, t: f32) -> LinearRgba {
    LinearRgba::rgb(
        a.red + (b.red - a.red) * t,
        a.green + (b.green - a.green) * t,
        a.blue + (b.blue - a.blue) * t,
    )
}
