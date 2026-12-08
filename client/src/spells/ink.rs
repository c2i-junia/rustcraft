//! The ink of the glyphs: the stroke the local player traces, drawn over the world a little in
//! front of the eyes, in the colour of the glyph it reads as so far, golden and wider once it is
//! large enough for the grand spell; released, it flares into the glyph's ideal shape and fades,
//! fizzles down, or dims and shakes when refused. The glyphs of the other wizards flare in the
//! air before them, and the circles of the grand spells turn on the ground where they will strike.

use std::f32::consts::TAU;

use bevy::prelude::*;
use shared::players::spells::{Glyph, Spell};

use super::trace::{bounds, Release, Released};
use super::{glyph_colour, SeenCast, Trace};
use crate::camera::CameraController;
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState};

/// The ink, drawn over everything, and its glow, wider and fainter.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct InkGizmos;
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct GlowGizmos;
/// The runes in the world: the glyphs of the others, the circles; hidden behind the blocks.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct RuneGizmos;

/// How far in front of the camera the ink is drawn, in blocks: nearer than any block.
const INK_DEPTH: f32 = 0.3;
/// The gold of a grand glyph.
const GOLD: LinearRgba = LinearRgba::rgb(1.0, 0.82, 0.3);

/// A stroke released, fading.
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
}

/// How long a stroke released takes to fade, a glyph in the world to flare and fade, in s.
const FLARE_SECONDS: f32 = 0.7;
const FIZZLE_SECONDS: f32 = 0.45;
const WORLD_GLYPH_SECONDS: f32 = 1.1;

pub fn ink_plugin(app: &mut App) {
    app.init_gizmo_group::<InkGizmos>()
        .init_gizmo_group::<GlowGizmos>()
        .init_gizmo_group::<RuneGizmos>()
        .init_resource::<Inks>()
        .add_systems(Startup, configure_gizmos)
        .add_systems(
            Update,
            (take_casts, draw_ink, draw_world_runes)
                .chain()
                .after(GameSet::Camera)
                .run_if(in_state(GameState::Game)),
        )
        .add_systems(OnExit(GameState::Game), |mut inks: ResMut<Inks>| {
            *inks = Inks::default();
        });
}

fn configure_gizmos(mut store: ResMut<GizmoConfigStore>) {
    let (ink, _) = store.config_mut::<InkGizmos>();
    ink.line.width = 5.0;
    ink.line.joints = GizmoLineJoint::Round(4);
    ink.depth_bias = -1.0;
    let (glow, _) = store.config_mut::<GlowGizmos>();
    glow.line.width = 18.0;
    glow.line.joints = GizmoLineJoint::Round(4);
    glow.depth_bias = -1.0;
    let (runes, _) = store.config_mut::<RuneGizmos>();
    runes.line.width = 3.0;
    runes.line.joints = GizmoLineJoint::Round(4);
}

/// The world point a screen point (logical px from the middle, y down) shows, `INK_DEPTH` in
/// front of the camera.
fn on_screen(camera: (&Camera, &GlobalTransform), middle: Vec2, point: Vec2) -> Option<Vec3> {
    let ray = camera.0.viewport_to_world(camera.1, middle + point).ok()?;
    Some(ray.origin + ray.direction.as_vec3() * INK_DEPTH)
}

/// The glyph the stroke flares into: its ideal shape over the stroke's box, the longer side.
fn ideal_over(glyph: Glyph, stroke: &[Vec2]) -> Vec<Vec2> {
    let (min, max) = bounds(stroke).unwrap_or_default();
    let side = (max - min).max_element().max(40.0);
    super::trace::glyph_at(glyph, (min + max) / 2.0, side)
}

/// Takes the casts the server told of: another wizard's glyph flares before it, a grand spell
/// opens its circle where it strikes.
fn take_casts(
    mut seen: MessageReader<SeenCast>,
    mut inks: ResMut<Inks>,
    me: Query<&shared::players::Player, With<CurrentPlayerMarker>>,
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

/// Draws the stroke traced and the strokes released, in front of the camera.
fn draw_ink(
    mut trace: ResMut<Trace>,
    mut inks: ResMut<Inks>,
    camera: Query<(&Camera, &Transform), With<CameraController>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    time: Res<Time>,
    mut ink: Gizmos<InkGizmos>,
    mut glow: Gizmos<GlowGizmos>,
) {
    let seconds = time.delta_secs();
    let released: Vec<Released> = std::mem::take(&mut trace.released);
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
    let middle = Vec2::new(window.width(), window.height()) / 2.0;
    let elapsed = time.elapsed_secs();

    if trace.active && trace.stroke.len() >= 2 {
        let base = glyph_colour(trace.reading.map(|reading| reading.glyph));
        let colour = if trace.grand {
            mix(base, GOLD, 0.45)
        } else {
            base
        };
        // the ink shimmers a little, brighter at its tip
        let shimmer = 1.0 + 0.15 * (elapsed * 9.0).sin();
        let count = trace.stroke.len();
        let points: Vec<(Vec3, Color)> = trace
            .stroke
            .iter()
            .enumerate()
            .filter_map(|(i, point)| {
                let at = on_screen(camera, middle, *point)?;
                let k = 0.55 + 0.45 * (i as f32 / (count - 1) as f32);
                Some((at, Color::from(scale(colour, k * shimmer))))
            })
            .collect();
        glow.linestrip_gradient(points.iter().map(|(at, c)| (*at, faded(*c, 0.3))));
        ink.linestrip_gradient(points);
        if let Some(tip) = on_screen(camera, middle, trace.cursor) {
            let rotation = transform.rotation;
            let r = INK_DEPTH * 0.012 * (1.0 + 0.3 * (elapsed * 12.0).sin());
            ink.circle(
                Isometry3d::new(tip, rotation),
                r,
                Color::from(scale(colour, 1.2)),
            );
            if trace.grand {
                glow.circle(
                    Isometry3d::new(tip, rotation),
                    r * 2.5,
                    Color::from(GOLD).with_alpha(0.4),
                );
            }
        }
    }

    for fading in &mut inks.fading {
        fading.age += seconds;
        let Released {
            stroke,
            release,
            grand,
        } = &fading.released;
        let age = fading.age;
        match *release {
            Release::Cast(glyph) => {
                let left = 1.0 - age / FLARE_SECONDS;
                let base = glyph_colour(Some(glyph));
                let colour = if *grand { mix(base, GOLD, 0.5) } else { base };
                // the stroke gives way to the ideal glyph, which swells and fades
                let stroke_left = (1.0 - age / 0.2).max(0.0);
                if stroke_left > 0.0 {
                    let points = stroke
                        .iter()
                        .filter_map(|p| on_screen(camera, middle, *p))
                        .collect::<Vec<_>>();
                    ink.linestrip(points, Color::from(colour).with_alpha(stroke_left));
                }
                let ideal = ideal_over(glyph, stroke);
                let (min, max) = bounds(&ideal).unwrap_or_default();
                let centre = (min + max) / 2.0;
                let swell = 1.0 + 0.25 * (age / FLARE_SECONDS);
                let points: Vec<Vec3> = ideal
                    .iter()
                    .filter_map(|p| on_screen(camera, middle, centre + (*p - centre) * swell))
                    .collect();
                let flare = 0.8 + 0.5 * left.max(0.0).powf(0.7);
                glow.linestrip(
                    points.clone(),
                    Color::from(scale(colour, flare)).with_alpha(0.35 * left.max(0.0)),
                );
                ink.linestrip(
                    points,
                    Color::from(scale(colour, flare)).with_alpha(left.max(0.0)),
                );
            }
            Release::Fizzled | Release::Refused(_) => {
                let left = (1.0 - age / FIZZLE_SECONDS).max(0.0);
                let (colour, offset) = match *release {
                    // the ink falls and greys
                    Release::Fizzled => (
                        LinearRgba::rgb(0.55, 0.4, 0.45),
                        Vec2::Y * age * age * 900.0,
                    ),
                    // it shakes, dim
                    _ => (
                        mix(
                            glyph_colour(match *release {
                                Release::Refused(glyph) => Some(glyph),
                                _ => None,
                            }),
                            LinearRgba::rgb(0.3, 0.3, 0.35),
                            0.6,
                        ),
                        Vec2::X * (age * 60.0).sin() * 10.0 * left,
                    ),
                };
                let points: Vec<Vec3> = stroke
                    .iter()
                    .filter_map(|p| on_screen(camera, middle, *p + offset))
                    .collect();
                ink.linestrip(points, Color::from(colour).with_alpha(left));
            }
        }
    }
    inks.fading.retain(|fading| {
        fading.age
            < match fading.released.release {
                Release::Cast(_) => FLARE_SECONDS,
                _ => FIZZLE_SECONDS,
            }
    });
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
        let flat = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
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

fn faded(colour: Color, alpha: f32) -> Color {
    colour.with_alpha(alpha)
}
