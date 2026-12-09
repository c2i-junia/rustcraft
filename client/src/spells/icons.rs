//! The pixel icons of the glyphs and of the padlock, made at start-up from the strokes of the
//! glyphs (`Glyph::ideal`), so that the wheel and the ready glyph show the very shapes the staff
//! draws. The straight strokes get an arrowhead, so that the updraft (up) and the storm (down)
//! differ. Drawn white over a dark outline and tinted by the `ImageNode`, without smoothing.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use shared::players::spells::Glyph;

/// The side of a glyph icon, in its pixels.
pub const ICON_PIXELS: u32 = 16;
/// The empty border of a glyph icon, in its pixels: room for the outline.
const PAD: f32 = 2.5;
/// How far from a stroke a pixel is drawn, and its outline, in pixels.
const STROKE: f32 = 1.0;
const OUTLINE: f32 = 2.0;
/// The alpha of the outline.
const OUTLINE_ALPHA: u8 = 200;
/// How long the arms of an arrowhead are, as a share of the icon.
const HEAD: f32 = 0.36;

/// The padlock over a glyph not known yet: `#` light, `o` its outline.
const PADLOCK: [&str; 10] = [
    "...ooo...",
    "..o###o..",
    ".o#ooo#o.",
    ".o#o.o#o.",
    "ooooooooo",
    "o#######o",
    "o###o###o",
    "o###o###o",
    "o#######o",
    "ooooooooo",
];

/// The icons, one per glyph in the order of `Glyph::ALL`, and the padlock.
#[derive(Resource, Clone)]
pub struct GlyphIcons {
    glyphs: Vec<(Glyph, Handle<Image>)>,
    pub padlock: Handle<Image>,
}

impl GlyphIcons {
    pub fn of(&self, glyph: Glyph) -> Handle<Image> {
        self.glyphs
            .iter()
            .find(|(g, _)| *g == glyph)
            .map(|(_, handle)| handle.clone())
            .unwrap_or_default()
    }
}

/// The size of the padlock, in its pixels.
pub fn padlock_size() -> UVec2 {
    UVec2::new(PADLOCK[0].len() as u32, PADLOCK.len() as u32)
}

pub fn make_glyph_icons(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let glyphs = Glyph::ALL
        .into_iter()
        .map(|glyph| {
            let pixels = glyph_pixels(glyph);
            (glyph, images.add(image(ICON_PIXELS, ICON_PIXELS, pixels)))
        })
        .collect();
    let size = padlock_size();
    let padlock = images.add(image(size.x, size.y, padlock_pixels()));
    commands.insert_resource(GlyphIcons { glyphs, padlock });
}

fn image(width: u32, height: u32, pixels: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

/// The strokes of the icon of `glyph`, in the unit square (y down): its shape, and the
/// arrowhead of a straight one at the end it is drawn toward.
pub fn icon_strokes(glyph: Glyph) -> Vec<Vec<Vec2>> {
    let shape = glyph.ideal();
    let mut strokes = vec![shape.clone()];
    if matches!(glyph, Glyph::Lift | Glyph::Storm | Glyph::Gust) {
        if let [.., from, tip] = shape[..] {
            let back = (from - tip).normalize_or_zero();
            let side = back.perp();
            let arm = |s: f32| tip + (back + side * s).normalize_or_zero() * HEAD;
            strokes.push(vec![arm(1.0), tip, arm(-1.0)]);
        }
    }
    strokes
}

/// How far `point` is from the nearest of `strokes`.
fn distance(strokes: &[Vec<Vec2>], point: Vec2) -> f32 {
    strokes
        .iter()
        .flat_map(|stroke| stroke.windows(2))
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let ab = b - a;
            let t = if ab.length_squared() > 0.0 {
                ((point - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            point.distance(a + ab * t)
        })
        .fold(f32::INFINITY, f32::min)
}

/// The RGBA pixels of the icon of `glyph`: white strokes over a dark outline.
pub fn glyph_pixels(glyph: Glyph) -> Vec<u8> {
    let span = ICON_PIXELS as f32 - 2.0 * PAD;
    let strokes: Vec<Vec<Vec2>> = icon_strokes(glyph)
        .into_iter()
        .map(|stroke| {
            stroke
                .into_iter()
                .map(|p| Vec2::splat(PAD) + p * span)
                .collect()
        })
        .collect();
    let mut pixels = Vec::with_capacity((ICON_PIXELS * ICON_PIXELS * 4) as usize);
    for y in 0..ICON_PIXELS {
        for x in 0..ICON_PIXELS {
            let d = distance(&strokes, Vec2::new(x as f32 + 0.5, y as f32 + 0.5));
            pixels.extend_from_slice(&if d <= STROKE {
                [255, 255, 255, 255]
            } else if d <= OUTLINE {
                [0, 0, 0, OUTLINE_ALPHA]
            } else {
                [0, 0, 0, 0]
            });
        }
    }
    pixels
}

fn padlock_pixels() -> Vec<u8> {
    PADLOCK
        .iter()
        .flat_map(|row| row.chars())
        .flat_map(|c| match c {
            '#' => [216, 216, 222, 255],
            'o' => [0, 0, 0, OUTLINE_ALPHA],
            _ => [0, 0, 0, 0],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the pixel at `(x, y)` of `pixels` is part of a stroke.
    fn lit(pixels: &[u8], x: u32, y: u32) -> bool {
        pixels[((y * ICON_PIXELS + x) * 4) as usize] == 255
    }

    /// The middle of the lit pixels, in pixels.
    fn centroid(pixels: &[u8]) -> Vec2 {
        let mut sum = Vec2::ZERO;
        let mut count = 0.0;
        for y in 0..ICON_PIXELS {
            for x in 0..ICON_PIXELS {
                if lit(pixels, x, y) {
                    sum += Vec2::new(x as f32, y as f32);
                    count += 1.0;
                }
            }
        }
        sum / count
    }

    #[test]
    fn every_glyph_has_a_distinct_icon_with_room_for_its_outline() {
        let icons: Vec<Vec<u8>> = Glyph::ALL.into_iter().map(glyph_pixels).collect();
        for (i, a) in icons.iter().enumerate() {
            assert!(
                a.chunks(4).any(|p| p[3] == 255),
                "{:?} is empty",
                Glyph::ALL[i]
            );
            for b in &icons[i + 1..] {
                assert_ne!(a, b, "two glyphs share an icon");
            }
            // the outermost pixels are never part of a stroke
            for k in 0..ICON_PIXELS {
                for (x, y) in [(k, 0), (0, k), (k, ICON_PIXELS - 1), (ICON_PIXELS - 1, k)] {
                    assert!(!lit(a, x, y), "{:?} touches its edge", Glyph::ALL[i]);
                }
            }
        }
    }

    #[test]
    fn the_arrowheads_tell_the_updraft_from_the_storm() {
        // the head weighs on the end the stroke goes toward
        let lift = centroid(&glyph_pixels(Glyph::Lift));
        let storm = centroid(&glyph_pixels(Glyph::Storm));
        assert!(lift.y < storm.y, "{lift} {storm}");
        let gust = centroid(&glyph_pixels(Glyph::Gust));
        assert!(gust.x > ICON_PIXELS as f32 / 2.0 - 0.5, "{gust}");
    }

    #[test]
    fn the_padlock_rows_are_even() {
        let width = PADLOCK[0].len();
        assert!(PADLOCK.iter().all(|row| row.len() == width));
        assert_eq!(
            padlock_pixels().len() as u32,
            padlock_size().x * padlock_size().y * 4
        );
    }
}
