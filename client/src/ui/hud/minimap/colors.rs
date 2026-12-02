//! The colour of each block on the minimap: the mean colour of the texture of its top face,
//! tinted as that face is in the world.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use shared::world::{BlockId, BlockTransparency};

use crate::world::MaterialResource;

/// The colour of a block whose texture could not be read.
const MISSING: [u8; 3] = [0x9A, 0xA2, 0xAE];

/// How much darker a canopy of leaves is than its texture: the shade under it shows through its
/// holes, and the trees stand out of the grass, tinted alike.
const CANOPY_SHADE: f32 = 0.7;

/// The colour of each block on the map, in sRGB.
#[derive(Resource, Default)]
pub struct MinimapColors(HashMap<BlockId, [u8; 3]>);

impl MinimapColors {
    pub fn of(colors: impl IntoIterator<Item = (BlockId, [u8; 3])>) -> Self {
        Self(colors.into_iter().collect())
    }

    pub fn get(&self, block: BlockId) -> [u8; 3] {
        self.0.get(&block).copied().unwrap_or(MISSING)
    }
}

/// The mean of the pixels of `image` that are not seen through, tinted by `tint` as a vertex
/// colour tints a texture: in linear space. `None` for an image with no such pixel.
pub fn mean_color(image: &Image, tint: [f32; 4]) -> Option<[u8; 3]> {
    let (sum, count) = match &image.data {
        Some(data) if image.texture_descriptor.format == TextureFormat::Rgba8UnormSrgb => {
            let size = image.size();
            let pixels = (size.x * size.y) as usize * 4;
            sum_srgba8(data.get(..pixels)?)
        }
        _ => sum_any(image),
    };
    if count == 0 {
        return None;
    }
    let mean = sum / count as f32 * Vec3::new(tint[0], tint[1], tint[2]);
    let srgb = Color::linear_rgb(mean.x, mean.y, mean.z).to_srgba();
    Some([srgb.red, srgb.green, srgb.blue].map(|channel| (channel * 255.0).round() as u8))
}

/// The sum in linear space of the pixels not seen through, and how many: of any image, a pixel
/// at a time (`Image::get_color_at` reads its format at each pixel: some 14 ms for the blocks).
fn sum_any(image: &Image) -> (Vec3, u32) {
    let size = image.size();
    let mut sum = Vec3::ZERO;
    let mut count = 0;
    for y in 0..size.y {
        for x in 0..size.x {
            let Ok(color) = image.get_color_at(x, y) else {
                continue;
            };
            let linear = color.to_linear();
            if linear.alpha < 0.5 {
                continue;
            }
            sum += Vec3::new(linear.red, linear.green, linear.blue);
            count += 1;
        }
    }
    (sum, count)
}

/// `sum_any` of the bytes of an sRGB image of 8 bits a channel, the format of the textures.
fn sum_srgba8(pixels: &[u8]) -> (Vec3, u32) {
    static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|byte| Color::srgb_u8(byte as u8, 0, 0).to_linear().red)
    });
    let mut sum = Vec3::ZERO;
    let mut count = 0;
    for pixel in pixels.as_chunks::<4>().0 {
        // `to_linear` keeps the alpha as it is
        if f32::from(pixel[3]) / 255.0 < 0.5 {
            continue;
        }
        let [r, g, b] = [0, 1, 2].map(|i| LINEAR[pixel[i] as usize]);
        sum += Vec3::new(r, g, b);
        count += 1;
    }
    (sum, count)
}

/// Reads the colour of every block from the textures of the block atlas, loaded before the game.
pub fn compute_minimap_colors(
    materials: Res<MaterialResource>,
    images: Res<Assets<Image>>,
    mut commands: Commands,
) {
    let Some(blocks) = &materials.blocks else {
        return;
    };
    shared::perf_scope!("client.minimap.colors");
    let colors = BlockId::all().filter_map(|id| {
        let shape = blocks.looks.shape(id);
        // the top face of a cube, or the only face of a plant
        let top = shape.faces.first()?;
        let image = images.get(blocks.handles.get(&top.texture)?)?;
        let mut color = mean_color(image, top.color.rgba())?;
        if id.get_visibility() == BlockTransparency::Transparent {
            color = color.map(|channel| (f32::from(channel) * CANOPY_SHADE).round() as u8);
        }
        Some((id, color))
    });
    commands.insert_resource(MinimapColors::of(colors));
}

#[cfg(test)]
mod tests {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    use super::*;

    fn image(pixels: &[[u8; 4]]) -> Image {
        Image::new(
            Extent3d {
                width: pixels.len() as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels.concat(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }

    #[test]
    fn the_mean_colour_skips_what_is_seen_through_and_takes_the_tint() {
        let white = [255, 255, 255, 255];
        let black = [0, 0, 0, 255];
        let hole = [255, 0, 0, 0];
        assert_eq!(mean_color(&image(&[white, hole]), [1.0; 4]), Some([255; 3]));
        // the mean of white and black is taken in linear space, as the GPU blends
        assert_eq!(
            mean_color(&image(&[white, black]), [1.0; 4]),
            Some([188; 3])
        );
        assert_eq!(
            mean_color(&image(&[white]), [0.0, 1.0, 0.0, 1.0]),
            Some([0, 255, 0])
        );
        assert_eq!(mean_color(&image(&[hole]), [1.0; 4]), None);
    }

    #[test]
    fn the_bytes_of_an_srgb_image_sum_as_its_colours_do() {
        let pixels: Vec<[u8; 4]> = (0..=255u8)
            .map(|v| [v, v.wrapping_mul(7), 255 - v, v.wrapping_mul(3)])
            .collect();
        let image = image(&pixels);
        let (fast, fast_count) = sum_srgba8(image.data.as_ref().unwrap());
        let (slow, slow_count) = sum_any(&image);
        assert_eq!(fast_count, slow_count);
        assert!((fast - slow).abs().max_element() < 1e-3, "{fast} {slow}");
    }
}
