use super::*;
use rand::{rngs::StdRng, Rng, SeedableRng};

fn stroke(points: &[(f32, f32)]) -> Vec<Vec2> {
    points.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
}

/// `points` traced by a hand: densely sampled, scaled to `size` pixels with the aspect
/// `aspect` (width over height), slanted by `slant`, with corners rounded off and a tremor of
/// `tremor` pixels.
fn hand(
    points: &[Vec2],
    size: f32,
    aspect: f32,
    slant: f32,
    tremor: f32,
    rng: &mut StdRng,
) -> Vec<Vec2> {
    let dense = resample(points, 120);
    // corners rounded: each point averaged with its neighbours
    let smooth: Vec<Vec2> = (0..dense.len())
        .map(|i| {
            let a = dense[i.saturating_sub(3)];
            let b = dense[(i + 3).min(dense.len() - 1)];
            (a + dense[i] * 2.0 + b) / 4.0
        })
        .collect();
    let (w, h) = (size * aspect.sqrt(), size / aspect.sqrt());
    // a tremor that wanders slowly, as a hand's, and a little jitter of the mouse
    let knots: Vec<Vec2> = (0..9)
        .map(|_| {
            Vec2::new(
                rng.gen_range(-tremor..=tremor),
                rng.gen_range(-tremor..=tremor),
            )
        })
        .collect();
    let n = smooth.len();
    smooth
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let q = Vec2::new((p.x - 0.5) * w + (p.y - 0.5) * h * slant, (p.y - 0.5) * h);
            let t = i as f32 / (n - 1) as f32 * 8.0;
            let k = (t.floor() as usize).min(7);
            let wander = knots[k].lerp(knots[k + 1], t - k as f32);
            q + wander + Vec2::new(rng.gen_range(-1.0..=1.0), rng.gen_range(-1.0..=1.0))
        })
        .collect()
}

fn read_as(points: &[Vec2]) -> Option<Glyph> {
    read(points).map(|reading| reading.glyph)
}

#[test]
fn every_ideal_glyph_is_read_as_itself_with_a_high_precision() {
    for glyph in Glyph::ALL {
        let stroke: Vec<Vec2> = glyph.ideal().iter().map(|p| *p * 300.0).collect();
        let reading = read(&stroke).unwrap_or_else(|| panic!("{glyph:?} not read"));
        assert_eq!(reading.glyph, glyph);
        assert!(reading.precision > 0.8, "{glyph:?}: {}", reading.precision);
    }
}

#[test]
fn hand_traced_glyphs_are_read_whatever_their_aspect_slant_and_tremor() {
    let mut rng = StdRng::seed_from_u64(7);
    let mut misses = Vec::new();
    let mut total = 0;
    for glyph in Glyph::ALL {
        for _ in 0..60 {
            let mut points = glyph.ideal();
            if rng.gen_bool(0.5) && !matches!(glyph, Glyph::Storm | Glyph::Lift) {
                points.reverse();
            }
            let aspect = rng.gen_range(0.55..1.8);
            let slant = rng.gen_range(-0.25..0.25);
            let size = rng.gen_range(120.0..500.0);
            let tremor = size * rng.gen_range(0.0..0.06);
            let traced = hand(&points, size, aspect, slant, tremor, &mut rng);
            total += 1;
            let read = read_as(&traced);
            if read != Some(glyph) {
                misses.push((glyph, read, aspect, slant));
            }
        }
    }
    assert!(
        misses.len() * 50 <= total,
        "{} misses of {total}: {misses:?}",
        misses.len()
    );
}

#[test]
fn sloppy_zs_are_read_as_frost() {
    // a Z whose diagonal falls short and whose bottom bar starts back to the left
    let short = stroke(&[
        (0.0, 0.0),
        (1.0, 0.05),
        (0.15, 0.9),
        (0.1, 1.0),
        (1.0, 0.95),
    ]);
    // a Z traced as a 2, its top round
    let two = stroke(&[
        (0.0, 0.2),
        (0.2, 0.0),
        (0.7, 0.0),
        (0.95, 0.2),
        (0.6, 0.55),
        (0.0, 1.0),
        (1.0, 1.0),
    ]);
    // a flat, wide Z
    let flat = stroke(&[(0.0, 0.0), (1.0, 0.0), (0.0, 0.35), (1.0, 0.35)]);
    // a tall, narrow Z, leaning
    let tall = stroke(&[(0.1, 0.0), (0.45, 0.0), (0.0, 1.0), (0.4, 1.0)]);
    // a Z whose bars climb
    let climbing = stroke(&[(0.0, 0.15), (1.0, 0.0), (0.0, 1.0), (1.0, 0.8)]);
    for (name, z) in [
        ("short", short),
        ("two", two),
        ("flat", flat),
        ("tall", tall),
        ("climbing", climbing),
    ] {
        let z: Vec<Vec2> = z.iter().map(|p| *p * 200.0).collect();
        assert_eq!(read_as(&z), Some(Glyph::Frost), "{name}");
    }
}

#[test]
fn lines_are_read_by_their_direction_even_wobbly_and_slanted() {
    let down = stroke(&[(0.5, 0.0), (0.6, 0.3), (0.45, 0.6), (0.65, 1.0)]);
    let up = stroke(&[(0.4, 1.0), (0.5, 0.5), (0.7, 0.0)]);
    let right = stroke(&[(0.0, 0.5), (0.5, 0.42), (1.0, 0.6)]);
    let left = stroke(&[(1.0, 0.5), (0.0, 0.55)]);
    assert_eq!(read_as(&down), Some(Glyph::Storm));
    assert_eq!(read_as(&up), Some(Glyph::Lift));
    assert_eq!(read_as(&right), Some(Glyph::Gust));
    assert_eq!(read_as(&left), Some(Glyph::Gust));
}

#[test]
fn shapes_traced_loosely_are_still_read() {
    // a triangle not quite closed, its apex off centre
    let fire = stroke(&[(0.1, 1.0), (0.65, 0.0), (1.0, 0.9), (0.2, 0.95)]);
    // a circle started at its side, overshooting
    let bloom: Vec<Vec2> = (0..=40)
        .map(|i| {
            let a = 0.3 + std::f32::consts::TAU * 1.08 * i as f32 / 40.0;
            Vec2::new(a.cos(), 0.8 * a.sin())
        })
        .collect();
    // an arch, its legs short
    let wall = stroke(&[
        (0.0, 0.7),
        (0.05, 0.3),
        (0.3, 0.0),
        (0.7, 0.0),
        (0.95, 0.3),
        (1.0, 0.75),
    ]);
    // a V with uneven arms
    let blink = stroke(&[(0.0, 0.2), (0.35, 1.0), (1.0, 0.0)]);
    for (glyph, points) in [
        (Glyph::Fire, fire),
        (Glyph::Bloom, bloom),
        (Glyph::Wall, wall),
        (Glyph::Blink, blink),
    ] {
        let points: Vec<Vec2> = points.iter().map(|p| *p * 250.0).collect();
        assert_eq!(read_as(&points), Some(glyph));
    }
}

#[test]
fn a_dot_and_a_scribble_are_read_as_nothing() {
    assert_eq!(read(&[Vec2::ZERO]), None);
    assert_eq!(read(&[Vec2::ONE, Vec2::ONE, Vec2::ONE]), None);
    let mut rng = StdRng::seed_from_u64(3);
    let mut read_any = 0;
    for _ in 0..40 {
        let scribble: Vec<Vec2> = (0..30)
            .map(|_| Vec2::new(rng.gen_range(0.0..300.0), rng.gen_range(0.0..300.0)))
            .collect();
        read_any += read(&scribble).is_some() as usize;
    }
    assert!(read_any <= 4, "{read_any} scribbles read");
}

#[test]
fn a_glyph_set_holds_the_glyphs_inserted() {
    let mut set = GlyphSet::default();
    assert!(set.insert(Glyph::Fire));
    assert!(!set.insert(Glyph::Fire));
    assert!(set.insert(Glyph::Gust));
    assert_eq!(set.iter().collect::<Vec<_>>(), [Glyph::Fire, Glyph::Gust]);
    assert_eq!(GlyphSet::ALL.len(), Glyph::ALL.len());
    for glyph in Glyph::ALL {
        assert_eq!(Glyph::from_name(glyph.name()), Some(glyph));
    }
}
