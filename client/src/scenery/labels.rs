//! The floating labels of the mods: a text and a smaller line under it, drawn in the pixel font
//! into an image (`draw_label`), with a dark outline and a shadow on a soft dark plate, so that it
//! reads against a white cloud as against the sky or the ground, by day as by night, on a quad
//! that always faces the camera, unlit, fading out before the distance it is seen from and as the
//! camera comes within a few of its heights, so that it never fills the screen.
//!
//! The text is drawn on the grid of the pixel font (a pixel of a glyph is 100 units of its em of
//! 1000), each cell grown to `TITLE_TEXELS` texels (`SUBTITLE_TEXELS` for the line under it), so
//! that the glyphs keep their sharp pixels up close; the image has its mipmaps, so that it does
//! not shimmer far away.

use std::sync::OnceLock;

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use shared::messages::SceneryLabel;

use super::Scenery;
use crate::camera::CameraController;
use crate::i18n::{language, tr_lang, Language};
use crate::state::{GameSet, GameState};

static REGULAR: &[u8] = include_bytes!("../../../assets/fonts/RustCraftRegular-Bmg3.otf");
static ACCENTS: &[u8] = include_bytes!("../../../assets/fonts/RustCraftAccents.ttf");

/// The units of the em of the pixel font in one of its pixels.
const UNITS_PER_CELL: f32 = 100.0;
/// The rows of a line: its ascent of 10 cells and its descent of 2.
pub const ROWS: usize = 12;
/// The row of the baseline, from the top.
const BASELINE: usize = 10;
/// The texels of a cell of the title, and of the line under it, half as tall.
pub const TITLE_TEXELS: usize = 4;
pub const SUBTITLE_TEXELS: usize = 2;
/// The cells around the ink of a line: the outline, then the shadow.
const PAD: usize = 2;
/// The rows of the title between it and the line under it.
const GAP: usize = 1;
/// The fraction of `max-distance` from which a label starts fading out.
const FADE_FROM: f32 = 0.75;
/// How near the camera a label is gone, in heights of its title but never under `NEAR_MIN`
/// blocks; it fades in up to twice as far.
const NEAR_GONE: f32 = 2.0;
const NEAR_MIN: f32 = 3.0;
/// The alpha of the plate behind a label, and the cells of the rounding of its corners.
const PLATE_ALPHA: f32 = 0.38;
const PLATE_ROUND: usize = 2;

/// The pixel font and its accents (`ui/fonts.rs`), read once.
struct Fonts {
    regular: FontRef<'static>,
    accents: FontRef<'static>,
}

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| Fonts {
        regular: FontRef::try_from_slice(REGULAR).expect("the pixel font is a font"),
        accents: FontRef::try_from_slice(ACCENTS).expect("the accents font is a font"),
    })
}

/// A line of text on the grid of the pixel font: `width` cells by `ROWS`, true where there is
/// ink.
#[derive(Debug)]
pub struct Mask {
    pub width: usize,
    pub cells: Vec<bool>,
}

impl Mask {
    fn ink(&self, x: isize, y: isize) -> bool {
        x >= 0
            && y >= 0
            && (x as usize) < self.width
            && (y as usize) < ROWS
            && self.cells[y as usize * self.width + x as usize]
    }
}

/// `text` on the grid of the pixel font, each character in the pixel font, or in its accents
/// when it lacks it. The empty columns after the last glyph are left out.
pub fn line_mask(text: &str) -> Mask {
    let fonts = fonts();
    let mut glyphs = Vec::new();
    let mut x = 0.0;
    for c in text.chars() {
        let font = if fonts.regular.glyph_id(c).0 != 0 || fonts.accents.glyph_id(c).0 == 0 {
            &fonts.regular
        } else {
            &fonts.accents
        };
        let scale = PxScale::from(font.height_unscaled() / UNITS_PER_CELL);
        let id = font.glyph_id(c);
        glyphs.push((
            font,
            id.with_scale_and_position(scale, point(x, BASELINE as f32)),
        ));
        x += font.as_scaled(scale).h_advance(id).round();
    }
    let width = (x.ceil() as usize).max(1);
    let mut cells = vec![false; width * ROWS];
    for (font, glyph) in glyphs {
        let Some(outlined) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outlined.px_bounds();
        outlined.draw(|gx, gy, coverage| {
            let (x, y) = (
                bounds.min.x.round() as i64 + gx as i64,
                bounds.min.y.round() as i64 + gy as i64,
            );
            if coverage > 0.5 && (0..width as i64).contains(&x) && (0..ROWS as i64).contains(&y) {
                cells[y as usize * width + x as usize] = true;
            }
        });
    }
    let used = (0..width)
        .rev()
        .find(|&x| (0..ROWS).any(|y| cells[y * width + x]))
        .map_or(0, |x| x + 1);
    if used < width && used > 0 {
        let cells = (0..ROWS)
            .flat_map(|y| cells[y * width..y * width + used].to_vec())
            .collect();
        return Mask { width: used, cells };
    }
    Mask { width, cells }
}

/// The image of a label, straight RGBA, and where its title is.
pub struct LabelImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl LabelImage {
    /// The texels of the height of the title's line, without its outline: what its size is.
    pub const LINE_TEXELS: f32 = (ROWS * TITLE_TEXELS) as f32;

    /// The height of the title's part of the image, outline and shadow included, in texels.
    pub const TITLE_HEIGHT: usize = (ROWS + 2 * PAD) * TITLE_TEXELS;
}

/// The colour of a cell of a line: its ink with a light top, its outline, its shadow, or none.
fn cell_colour(mask: &Mask, x: isize, y: isize, colour: [f32; 3]) -> Option<[f32; 4]> {
    let dark = |k: f32| colour.map(|c| c * k);
    if mask.ink(x, y) {
        // the top of the letters lighter, as lit from above
        let t = ((y as f32 - 3.0) / 7.0).clamp(0.0, 1.0);
        let light = colour.map(|c| c + (1.0 - c) * 0.5);
        let ink = [0, 1, 2].map(|at| light[at] + (colour[at] - light[at]) * t);
        return Some([ink[0], ink[1], ink[2], 1.0]);
    }
    let around =
        |dx: isize, dy: isize| (-1..=1).any(|i| (-1..=1).any(|j| mask.ink(x + dx + i, y + dy + j)));
    if around(0, 0) {
        let [r, g, b] = dark(0.14);
        return Some([r, g, b, 1.0]);
    }
    if around(-1, -1) {
        let [r, g, b] = dark(0.05);
        return Some([r, g, b, 0.75]);
    }
    None
}

/// Lays the soft plate behind a label into `rgba`, an image `width` by `height` texels: a dark
/// rectangle of its colour with rounded corners, `cell` texels to a cell, under its whole text.
fn plate(rgba: &mut [u8], width: usize, height: usize, cell: usize, colour: [f32; 3]) {
    let tone = colour.map(|c| (c * 0.12 + 0.02).clamp(0.0, 1.0));
    let texel = [tone[0], tone[1], tone[2], PLATE_ALPHA].map(|v| (v * 255.0).round() as u8);
    let round = (PLATE_ROUND * cell) as f32;
    for y in 0..height {
        for x in 0..width {
            // the distance into a corner's square, past which the corner is cut
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let dx = (round - fx).max(fx - (width as f32 - round)).max(0.0);
            let dy = (round - fy).max(fy - (height as f32 - round)).max(0.0);
            if dx * dx + dy * dy > round * round {
                continue;
            }
            let at = (y * width + x) * 4;
            rgba[at..at + 4].copy_from_slice(&texel);
        }
    }
}

/// Draws `line`'s cells into `rgba`, an image `width` texels wide, each cell `texels` square,
/// its padded box from `(left, top)`.
fn blit(
    rgba: &mut [u8],
    width: usize,
    (left, top): (usize, usize),
    mask: &Mask,
    texels: usize,
    colour: [f32; 3],
) {
    for cy in 0..ROWS + 2 * PAD {
        for cx in 0..mask.width + 2 * PAD {
            let (x, y) = (cx as isize - PAD as isize, cy as isize - PAD as isize);
            let Some(c) = cell_colour(mask, x, y, colour) else {
                continue;
            };
            let texel = [c[0], c[1], c[2], c[3]].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            for ty in 0..texels {
                let row = top + cy * texels + ty;
                let start = (row * width + left + cx * texels) * 4;
                for tx in 0..texels {
                    rgba[start + tx * 4..start + tx * 4 + 4].copy_from_slice(&texel);
                }
            }
        }
    }
}

/// The colour `0xRRGGBB` as three fractions, in sRGB.
fn rgb(colour: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((colour >> shift) & 0xFF) as f32 / 255.0)
}

/// The image of the label `title`, and `subtitle` under it, centred, in `colour` (`0xRRGGBB`).
pub fn draw_label(title: &str, subtitle: Option<&str>, colour: u32) -> LabelImage {
    let title = line_mask(title);
    let subtitle = subtitle.filter(|s| !s.is_empty()).map(line_mask);
    let title_width = (title.width + 2 * PAD) * TITLE_TEXELS;
    let sub_size = subtitle
        .as_ref()
        .map(|sub| {
            (
                (sub.width + 2 * PAD) * SUBTITLE_TEXELS,
                (ROWS + 2 * PAD) * SUBTITLE_TEXELS,
            )
        })
        .unwrap_or((0, 0));
    let width = title_width.max(sub_size.0);
    let gap = if subtitle.is_some() {
        GAP * TITLE_TEXELS
    } else {
        0
    };
    // a height of a multiple of 4 keeps two levels of mipmaps whole
    let height = (LabelImage::TITLE_HEIGHT + gap + sub_size.1).next_multiple_of(4);
    let width = width.next_multiple_of(4);
    let mut rgba = vec![0; width * height * 4];
    let colour = rgb(colour);
    plate(&mut rgba, width, height, SUBTITLE_TEXELS, colour);
    blit(
        &mut rgba,
        width,
        ((width - title_width) / 2, 0),
        &title,
        TITLE_TEXELS,
        colour,
    );
    if let Some(sub) = &subtitle {
        // the line under it whiter, so that the title stands out
        let soft = colour.map(|c| c + (1.0 - c) * 0.65);
        let left = (width - sub_size.0) / 2;
        let top = LabelImage::TITLE_HEIGHT + gap;
        blit(&mut rgba, width, (left, top), sub, SUBTITLE_TEXELS, soft);
    }
    LabelImage {
        width,
        height,
        rgba,
    }
}

/// The mipmaps of the straight RGBA image `rgba`, `width` by `height`, each level half the last
/// one, averaged with the weights of their alpha, down to a side of 1: all the levels, the image
/// first, and how many there are.
pub fn mip_chain(width: usize, height: usize, rgba: &[u8]) -> (Vec<u8>, u32) {
    let mut levels = rgba.to_vec();
    let (mut w, mut h) = (width, height);
    // where the last level starts in `levels`
    let mut last = 0;
    let mut count = 1;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        let source = &levels[last..];
        for y in 0..nh {
            for x in 0..nw {
                // the colours weighed by their alpha, in integers: the sums of four texels fit
                let mut sum = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                    let at = (sy * w + sx) * 4;
                    let alpha = u32::from(source[at + 3]);
                    for c in 0..3 {
                        sum[c] += u32::from(source[at + c]) * alpha;
                    }
                    sum[3] += alpha;
                }
                let at = (y * nw + x) * 4;
                if let Some(weight) = std::num::NonZeroU32::new(sum[3]) {
                    for c in 0..3 {
                        next[at + c] = ((sum[c] + sum[3] / 2) / weight) as u8;
                    }
                }
                next[at + 3] = ((sum[3] + 2) / 4) as u8;
            }
        }
        last = levels.len();
        levels.extend_from_slice(&next);
        (w, h) = (nw, nh);
        count += 1;
    }
    (levels, count)
}

/// The image of `label` for the GPU: sharp up close, smooth far away.
fn label_image(label: LabelImage) -> Image {
    let (data, levels) = mip_chain(label.width, label.height, &label.rgba);
    let mut image = Image::new(
        Extent3d {
            width: label.width as u32,
            height: label.height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        label.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    // the levels after the image, which `Image::new` would refuse
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// A label drawn: its id, and what its image was drawn from.
#[derive(Component, Debug)]
pub struct LabelSprite {
    pub id: String,
    pub texts: (String, Option<String>),
    pub colour: u32,
    pub size: f32,
    pub max_distance: f32,
    /// The alpha it was last given.
    pub alpha: f32,
}

pub fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (sync_labels, face_labels)
            .chain()
            .after(GameSet::Camera)
            .run_if(in_state(GameState::Game)),
    );
}

/// How many labels are drawn anew in a frame at most: a world full of them, or a change of
/// language, draws them over a few frames, not in one long one. A label drawn before, with the
/// same texts and colour, costs nothing (`LabelImages`).
pub(super) const LABELS_DRAWN_PER_FRAME: usize = 4;
/// How many images of labels no label shows are kept, for when they are shown again.
const LABEL_IMAGES_KEPT: usize = 64;

/// What the image of a label is drawn from: its texts and its colour.
type LabelKey = ((String, Option<String>), u32);

/// The images of the labels drawn, with their sizes in texels, kept from a session to the next.
/// The handle keeps the texture on the GPU, as the image leaves `Assets<Image>` once sent there.
#[derive(Default)]
pub struct LabelImages(std::collections::HashMap<LabelKey, (Handle<Image>, UVec2)>);

/// Draws the labels of the scenery: a new one, one changed or one whose texts changed in the
/// language of the game, and takes away those gone. A label changed stays as it was until it is
/// drawn again.
#[allow(clippy::too_many_arguments)]
pub fn sync_labels(
    mut commands: Commands,
    scenery: Res<Scenery>,
    mut sprites: Query<(Entity, &mut LabelSprite, &mut Transform)>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    (mut told, mut pending, mut drawn_images): (
        Local<Option<Language>>,
        Local<bool>,
        Local<LabelImages>,
    ),
) {
    let language_changed = *told != Some(language());
    if !scenery.is_changed() && !language_changed && !*pending {
        return;
    }
    *told = Some(language());
    *pending = false;
    // the labels shown as they are, and those to draw again, with the sprite they replace
    let mut seen = std::collections::HashSet::new();
    let mut stale = std::collections::HashMap::new();
    for (entity, mut sprite, mut transform) in &mut sprites {
        let Some(label) = scenery.labels.get(&sprite.id) else {
            commands.entity(entity).despawn();
            continue;
        };
        if transform.translation != label.pos {
            transform.translation = label.pos;
        }
        if sprite.max_distance != label.max_distance {
            sprite.max_distance = label.max_distance;
        }
        let texts = texts_of(label);
        if texts != sprite.texts || label.color != sprite.colour || label.size != sprite.size {
            stale.insert(sprite.id.clone(), entity);
        } else {
            seen.insert(sprite.id.clone());
        }
    }
    let mut budget = LABELS_DRAWN_PER_FRAME;
    for (id, label) in &scenery.labels {
        if seen.contains(id) {
            continue;
        }
        let texts = texts_of(label);
        let key = (texts, label.color);
        let (image, size) = match drawn_images.0.get(&key) {
            Some(drawn) => drawn.clone(),
            None if budget > 0 => {
                budget -= 1;
                let drawn = draw_label(&key.0 .0, key.0 .1.as_deref(), label.color);
                let size = UVec2::new(drawn.width as u32, drawn.height as u32);
                let image = images.add(label_image(drawn));
                drawn_images.0.insert(key.clone(), (image.clone(), size));
                (image, size)
            }
            None => {
                *pending = true;
                continue;
            }
        };
        if let Some(entity) = stale.remove(id) {
            commands.entity(entity).despawn();
        }
        let texel = label.size / LabelImage::LINE_TEXELS;
        let (w, h) = (size.x as f32 * texel, size.y as f32 * texel);
        // the title's line is centred on the label's position
        let title_centre = (LabelImage::TITLE_HEIGHT as f32 / 2.0) * texel;
        let mesh = Mesh::from(Rectangle::new(w, h))
            .translated_by(Vec3::Y * (title_centre - h / 2.0) * -1.0);
        let material = StandardMaterial {
            base_color_texture: Some(image),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            fog_enabled: false,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        commands.spawn((
            LabelSprite {
                id: id.clone(),
                texts: key.0,
                colour: label.color,
                size: label.size,
                max_distance: label.max_distance,
                alpha: 1.0,
            },
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(material)),
            Transform::from_translation(label.pos),
            NotShadowCaster,
            DespawnOnExit(GameState::Game),
        ));
    }
    if drawn_images.0.len() > scenery.labels.len() + LABEL_IMAGES_KEPT {
        let shown: std::collections::HashSet<LabelKey> = scenery
            .labels
            .values()
            .map(|label| (texts_of(label), label.color))
            .collect();
        drawn_images.0.retain(|key, _| shown.contains(key));
    }
}

/// The texts of `label` in the language of the game.
fn texts_of(label: &SceneryLabel) -> (String, Option<String>) {
    (tr_lang(&label.text), label.subtitle.as_ref().map(tr_lang))
}

/// The alpha of a label `distance` blocks from the camera, seen from `max_distance`.
pub fn fade(distance: f32, max_distance: f32) -> f32 {
    let from = max_distance * FADE_FROM;
    let t = ((distance - from) / (max_distance - from)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// The alpha of a label of title `size` blocks tall, `distance` blocks from the camera: none
/// within `NEAR_GONE` of its heights (or `NEAR_MIN` blocks), full from twice as far, so that
/// walking up to a label never fills the screen with it.
pub fn near_fade(distance: f32, size: f32) -> f32 {
    let gone = (size * NEAR_GONE).max(NEAR_MIN);
    let from = gone * 2.0;
    let t = ((distance - gone) / (from - gone)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far apart, in each component of their quaternions, the turn of a label and the camera's
/// are taken for the same.
const ROTATION_EPSILON: f32 = 1e-5;

/// Turns each label to the camera, and fades it out with its distance, far or near.
pub(crate) fn face_labels(
    camera: Query<&GlobalTransform, With<CameraController>>,
    mut sprites: Query<(
        &mut LabelSprite,
        &mut Transform,
        &mut Visibility,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(camera) = camera.single() else {
        return;
    };
    let (eye, turn) = (camera.translation(), camera.rotation());
    for (mut sprite, mut transform, mut visibility, material) in &mut sprites {
        // Written only when it changed, so that a still camera leaves every label unchanged
        if !transform.rotation.abs_diff_eq(turn, ROTATION_EPSILON) {
            transform.rotation = turn;
        }
        let distance = eye.distance(transform.translation);
        let alpha = fade(distance, sprite.max_distance) * near_fade(distance, sprite.size);
        visibility.set_if_neq(if alpha > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let settled = alpha == 0.0 || alpha == 1.0;
        if (alpha - sprite.alpha).abs() > 0.01 || (settled && alpha != sprite.alpha) {
            sprite.alpha = alpha;
            if let Some(mut material) = materials.get_mut(material) {
                material.base_color = Color::WHITE.with_alpha(alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_of_the_pixel_font_is_five_cells_by_seven() {
        let mask = line_mask("H");
        assert_eq!(mask.width, 5);
        let rows: Vec<usize> = (0..ROWS)
            .filter(|&y| (0..mask.width).any(|x| mask.cells[y * mask.width + x]))
            .collect();
        assert_eq!(
            rows,
            (3..10).collect::<Vec<_>>(),
            "on the baseline, 7 rows tall"
        );
    }

    #[test]
    fn an_accent_comes_from_the_accents_font() {
        let plain = line_mask("e");
        let accented = line_mask("é");
        let ink = |mask: &Mask| mask.cells.iter().filter(|&&c| c).count();
        assert!(ink(&accented) > ink(&plain), "the accent adds ink");
    }

    #[test]
    fn a_label_has_its_ink_its_outline_and_its_line_under_it() {
        let label = draw_label("Replica", Some("2-8"), 0xFFC14D);
        assert_eq!(label.rgba.len(), label.width * label.height * 4);
        let alphas: Vec<u8> = label.rgba.chunks(4).map(|texel| texel[3]).collect();
        assert!(alphas.contains(&255), "ink");
        assert!(alphas.iter().any(|&a| a > 150 && a < 255), "shadow");
        assert!(label.height > LabelImage::TITLE_HEIGHT, "the line under it");
        let bare = draw_label("Replica", None, 0xFFC14D);
        assert_eq!(bare.height, LabelImage::TITLE_HEIGHT.next_multiple_of(4));
    }

    #[test]
    fn a_label_stands_on_a_soft_dark_plate_with_rounded_corners() {
        // white letters, as over a white cloud: the plate behind them is dark
        let label = draw_label("Il", Some("x"), 0xFFFFFF);
        let texel = |x: usize, y: usize| {
            let at = (y * label.width + x) * 4;
            [0, 1, 2, 3].map(|c| label.rgba[at + c])
        };
        let plate = PLATE_ALPHA * 255.0;
        let middle = texel(label.width / 2, label.height - 2);
        assert!(
            (middle[3] as f32 - plate).abs() <= 1.0,
            "under the subtitle: {middle:?}"
        );
        assert!(middle[..3].iter().all(|&c| c < 60), "dark: {middle:?}");
        // each texel is covered, but the very corners
        let covered = label.rgba.chunks(4).filter(|t| t[3] > 0).count();
        assert_eq!(texel(0, 0)[3], 0, "a rounded corner");
        assert_eq!(texel(label.width - 1, label.height - 1)[3], 0);
        assert!(covered > label.width * label.height * 9 / 10);
    }

    #[test]
    fn a_label_never_fills_the_screen_up_close() {
        // a pad's label, half a block tall: gone when walking onto it, whole from six blocks
        assert_eq!(near_fade(0.4, 0.5), 0.0);
        assert_eq!(near_fade(2.5, 0.5), 0.0);
        assert!(near_fade(4.5, 0.5) > 0.0 && near_fade(4.5, 0.5) < 1.0);
        assert_eq!(near_fade(6.0, 0.5), 1.0);
        // the title of an islet is read from afar, and fades only well inside its own size
        assert_eq!(near_fade(80.0, 5.0), 1.0);
        assert_eq!(near_fade(20.0, 5.0), 1.0);
        assert_eq!(near_fade(9.0, 5.0), 0.0);
    }

    #[test]
    fn the_mipmaps_go_down_to_one_texel() {
        let (data, levels) = mip_chain(8, 4, &[255; 8 * 4 * 4]);
        assert_eq!(levels, 4);
        assert_eq!(data.len(), (32 + 8 + 2 + 1) * 4);
        assert!(data.iter().all(|&v| v == 255));
    }

    #[test]
    fn a_label_fades_out_before_its_distance() {
        assert_eq!(fade(10.0, 100.0), 1.0);
        assert!(fade(90.0, 100.0) < 0.5 && fade(90.0, 100.0) > 0.0);
        assert_eq!(fade(120.0, 100.0), 0.0);
    }
}
