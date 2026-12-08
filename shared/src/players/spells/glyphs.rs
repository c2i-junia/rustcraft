//! The glyphs a wizard traces in the air, and how a traced stroke is read as one.
//!
//! The reading is meant to be forgiving: a stroke that looks like a glyph to a person should be
//! read as that glyph. A stroke is read in two ways and the better wins:
//!
//! - a **line** (the storm's stroke down, the updraft's stroke up, the gust's stroke across) is a
//!   stroke whose ends are far apart for its length: it is read by its direction alone;
//! - a **shape** is resampled, its box stretched to a square on each axis apart (a wide Z and a
//!   tall Z are the same Z), and compared point by point with the glyphs' ideal strokes, each
//!   started from either end (and anywhere along a closed one), the stroke turned a little each
//!   way, as the `$1` recognizer does.
//!
//! A stroke is in screen coordinates: x to the right, y down, in any unit.

use bevy::math::Vec2;
use serde::{Deserialize, Serialize};

/// A glyph of the grimoire: each casts its own spell.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Glyph {
    /// ▲, a closed triangle: the firebolt, and the meteor traced large.
    Fire,
    /// ∩, an arch: the bulwark, columns of stone rising across the view.
    Wall,
    /// Z: the rime, which freezes water and creatures and raises spikes of ice.
    Frost,
    /// A stroke down: lightning on the spot.
    Storm,
    /// V: the shadow step, to the spot traced.
    Blink,
    /// ○, a circle: the bloom, which greens, heals and grows.
    Bloom,
    /// A stroke up: the updraft, a column of wind that lifts what stands in it.
    Lift,
    /// A stroke across, either way: the gust, which blows creatures away.
    Gust,
}

impl Glyph {
    pub const ALL: [Self; 8] = [
        Self::Fire,
        Self::Wall,
        Self::Frost,
        Self::Storm,
        Self::Blink,
        Self::Bloom,
        Self::Lift,
        Self::Gust,
    ];

    /// The glyph's bit in a set of glyphs (`GlyphSet`).
    pub const fn bit(self) -> u16 {
        1 << self as u16
    }

    /// The name of the glyph in commands and saves.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fire => "fire",
            Self::Wall => "wall",
            Self::Frost => "frost",
            Self::Storm => "storm",
            Self::Blink => "blink",
            Self::Bloom => "bloom",
            Self::Lift => "lift",
            Self::Gust => "gust",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|glyph| glyph.name() == name)
    }

    /// The ideal stroke of the glyph, in a unit square, y down: what the game draws when it
    /// shows the glyph (the flare of a cast, the grimoire, the glyph others see traced).
    pub fn ideal(self) -> Vec<Vec2> {
        let points: &[(f32, f32)] = match self {
            Self::Fire => &[(0.0, 1.0), (0.5, 0.0), (1.0, 1.0), (0.0, 1.0)],
            Self::Wall => return arch(),
            Self::Frost => &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)],
            Self::Storm => &[(0.5, 0.0), (0.5, 1.0)],
            Self::Blink => &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)],
            Self::Bloom => return circle(),
            Self::Lift => &[(0.5, 1.0), (0.5, 0.0)],
            Self::Gust => &[(0.0, 0.5), (1.0, 0.5)],
        };
        points.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
    }
}

/// A set of glyphs, one bit each (`Glyph::bit`): those a player knows.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct GlyphSet(pub u16);

impl GlyphSet {
    pub const ALL: Self = Self((1 << Glyph::ALL.len()) - 1);

    pub fn contains(self, glyph: Glyph) -> bool {
        self.0 & glyph.bit() != 0
    }

    pub fn insert(&mut self, glyph: Glyph) -> bool {
        let new = !self.contains(glyph);
        self.0 |= glyph.bit();
        new
    }

    pub fn iter(self) -> impl Iterator<Item = Glyph> {
        Glyph::ALL
            .into_iter()
            .filter(move |glyph| self.contains(*glyph))
    }

    pub fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// A stroke read as a glyph: the glyph, and how close the stroke came to it, from 0 (barely) to
/// 1 (perfect), which makes the spell stronger.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub glyph: Glyph,
    pub precision: f32,
}

/// How many points a stroke is resampled to before it is compared.
const POINTS: usize = 64;
/// A stroke whose ends are this far apart for its length, at least, may be a line.
const LINE_STRAIGHTNESS: f32 = 0.72;
/// A line no wider across than this, for its length, is read by its direction.
const LINE_THINNESS: f32 = 0.42;
/// The mean distance to a shape's ideal stroke, in the unit square, past which a stroke is
/// read as nothing: generous, so that a stroke a person would read is read.
const SHAPE_REJECT: f32 = 0.34;
/// The mean distances that give a precision of 1, and of 0.
const SHAPE_PERFECT: f32 = 0.06;
const SHAPE_SLOPPY: f32 = 0.3;
/// How far the stroke is turned each way to find its best match, in radians.
const TURNS: [f32; 7] = [-0.42, -0.28, -0.14, 0.0, 0.14, 0.28, 0.42];

/// Reads `stroke` as a glyph, if it looks like one. A stroke too short, a dot or a scribble
/// that looks like nothing is read as nothing.
pub fn read(stroke: &[Vec2]) -> Option<Reading> {
    let stroke: Vec<Vec2> = stroke.iter().copied().filter(|p| p.is_finite()).collect();
    let length = path_length(&stroke);
    if stroke.len() < 2 || length <= f32::EPSILON {
        return None;
    }
    let points = resample(&stroke, POINTS);
    let (low, high) = bounds(&points);
    let size = high - low;
    let (major, minor) = (size.max_element(), size.min_element());
    if major <= f32::EPSILON {
        return None;
    }
    let chord = points[POINTS - 1] - points[0];
    // measured along a coarse copy of the stroke, so that the tremor of a hand does not make a
    // line look long
    let coarse = resample(&stroke, 10);
    let straightness = chord.length() / path_length(&coarse).max(f32::EPSILON);
    if straightness >= LINE_STRAIGHTNESS && minor / major <= LINE_THINNESS {
        return Some(read_line(chord, straightness, minor / major));
    }
    read_shape(&points)
}

/// A stroke that is a line, by its direction: down is the storm, up the updraft, across the
/// gust. Its precision is how straight and thin it is.
fn read_line(chord: Vec2, straightness: f32, thinness: f32) -> Reading {
    let glyph = if chord.x.abs() > chord.y.abs() {
        Glyph::Gust
    } else if chord.y > 0.0 {
        Glyph::Storm
    } else {
        Glyph::Lift
    };
    let straight =
        ((straightness - LINE_STRAIGHTNESS) / (0.98 - LINE_STRAIGHTNESS)).clamp(0.0, 1.0);
    let thin = (1.0 - thinness / LINE_THINNESS).clamp(0.0, 1.0);
    Reading {
        glyph,
        precision: (0.6 * straight + 0.4 * thin).clamp(0.0, 1.0),
    }
}

/// The ideal strokes a shape is compared with, made once: every glyph that is not a line, from
/// either end, from anywhere along a closed one, and a few ways people trace each.
fn templates() -> &'static [(Glyph, Vec<Vec2>)] {
    static TEMPLATES: std::sync::OnceLock<Vec<(Glyph, Vec<Vec2>)>> = std::sync::OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let p = |points: &[(f32, f32)]| -> Vec<Vec2> {
            points.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
        };
        // (glyph, stroke, closed)
        let shapes: Vec<(Glyph, Vec<Vec2>, bool)> = vec![
            (Glyph::Fire, Glyph::Fire.ideal(), true),
            // a triangle left open at the last corner
            (
                Glyph::Fire,
                p(&[(0.0, 1.0), (0.5, 0.0), (1.0, 1.0), (0.1, 1.0)]),
                false,
            ),
            (Glyph::Wall, arch(), false),
            // a square arch, and a bare one without its legs
            (
                Glyph::Wall,
                p(&[(0.0, 1.0), (0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]),
                false,
            ),
            (Glyph::Wall, half_circle(), false),
            (Glyph::Frost, Glyph::Frost.ideal(), false),
            // a Z traced backwards, as some do
            (
                Glyph::Frost,
                p(&[(1.0, 0.0), (0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
                false,
            ),
            // a Z with a stroke through its waist, traced in one
            (
                Glyph::Frost,
                p(&[(0.0, 0.0), (1.0, 0.0), (0.5, 0.5), (0.0, 1.0), (1.0, 1.0)]),
                false,
            ),
            (Glyph::Blink, Glyph::Blink.ideal(), false),
            // a V whose first arm is shorter, as a tick
            (
                Glyph::Blink,
                p(&[(0.0, 0.4), (0.4, 1.0), (1.0, 0.0)]),
                false,
            ),
            (Glyph::Bloom, circle(), true),
        ];
        let mut templates = Vec::new();
        for (glyph, stroke, closed) in shapes {
            let points = resample(&stroke, POINTS);
            let mut starts = vec![points.clone()];
            if closed {
                // a closed stroke may start anywhere along it
                let ring = resample(&stroke, 32);
                for k in 1..31 {
                    let rotated: Vec<Vec2> =
                        ring[k..].iter().chain(&ring[1..=k]).copied().collect();
                    starts.push(resample(&rotated, POINTS));
                }
            }
            for start in starts {
                let mut backwards = start.clone();
                backwards.reverse();
                templates.push((glyph, square(&start)));
                templates.push((glyph, square(&backwards)));
            }
        }
        templates
    })
}

/// Reads a resampled stroke that is no line by the ideal stroke it comes nearest to.
fn read_shape(points: &[Vec2]) -> Option<Reading> {
    let centre = centroid(points);
    let mut best: Option<(Glyph, f32)> = None;
    for turn in TURNS {
        let (sin, cos) = turn.sin_cos();
        let turned: Vec<Vec2> = points
            .iter()
            .map(|&p| {
                let d = p - centre;
                Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
            })
            .collect();
        let candidate = square(&turned);
        // a turn away from upright is a little worse than none
        let penalty = turn.abs() * 0.05;
        for (glyph, template) in templates() {
            let distance = mean_distance(&candidate, template) + penalty;
            if best.is_none_or(|(_, d)| distance < d) {
                best = Some((*glyph, distance));
            }
        }
    }
    let (glyph, distance) = best?;
    if distance > SHAPE_REJECT {
        return None;
    }
    let precision = 1.0 - (distance - SHAPE_PERFECT) / (SHAPE_SLOPPY - SHAPE_PERFECT);
    Some(Reading {
        glyph,
        precision: precision.clamp(0.0, 1.0),
    })
}

fn path_length(points: &[Vec2]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// `points` resampled to `n` points evenly spaced along the stroke.
fn resample(points: &[Vec2], n: usize) -> Vec<Vec2> {
    let step = path_length(points) / (n - 1) as f32;
    let mut out = vec![points[0]];
    if step <= f32::EPSILON {
        out.resize(n, points[0]);
        return out;
    }
    let mut walked = 0.0;
    let mut previous = points[0];
    let mut i = 1;
    while i < points.len() && out.len() < n {
        let next = points[i];
        let d = previous.distance(next);
        if walked + d >= step && d > 0.0 {
            let t = (step - walked) / d;
            let q = previous + (next - previous) * t;
            out.push(q);
            previous = q;
            walked = 0.0;
        } else {
            walked += d;
            previous = next;
            i += 1;
        }
    }
    let last = *points.last().unwrap();
    out.resize(n, last);
    out
}

fn bounds(points: &[Vec2]) -> (Vec2, Vec2) {
    points.iter().fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(low, high), &p| (low.min(p), high.max(p)),
    )
}

fn centroid(points: &[Vec2]) -> Vec2 {
    points.iter().copied().sum::<Vec2>() / points.len() as f32
}

/// `points` moved to their centroid and stretched on each axis apart to a unit box. An axis
/// on which the stroke is thin is stretched no more than the other is, so that a thin stroke
/// stays thin.
fn square(points: &[Vec2]) -> Vec<Vec2> {
    let (low, high) = bounds(points);
    let size = high - low;
    let major = size.max_element().max(f32::EPSILON);
    let scale = Vec2::new(size.x.max(major * 0.3), size.y.max(major * 0.3));
    let centre = centroid(points);
    points.iter().map(|&p| (p - centre) / scale).collect()
}

fn mean_distance(a: &[Vec2], b: &[Vec2]) -> f32 {
    a.iter().zip(b).map(|(p, q)| p.distance(*q)).sum::<f32>() / a.len() as f32
}

/// An arch, ∩: two legs and a half circle over them.
fn arch() -> Vec<Vec2> {
    let mut points = vec![Vec2::new(0.0, 1.0)];
    for i in 0..=16 {
        let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
        points.push(Vec2::new(0.5 + 0.5 * a.cos(), 0.45 + 0.45 * a.sin()));
    }
    points.push(Vec2::new(1.0, 1.0));
    points
}

/// The top half of a circle, an arch without its legs.
fn half_circle() -> Vec<Vec2> {
    (0..=16)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
            Vec2::new(0.5 + 0.5 * a.cos(), 1.0 + a.sin())
        })
        .collect()
}

/// A circle, from its top round clockwise on screen.
fn circle() -> Vec<Vec2> {
    (0..=32)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / 32.0;
            Vec2::new(0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin())
        })
        .collect()
}

#[cfg(test)]
mod tests;
