//! The text written on the signs, drawn on their front face: the lines the server sends with the
//! furniture (`Decorations::signs`), each centred, in the game's font, dark on the wood as on
//! Minecraft's signs. A sign's text is drawn only while its block is there, in a chunk loaded:
//! it goes with the block, and comes back with the chunk.

use std::collections::HashMap;
use std::sync::LazyLock;

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use shared::messages::SIGN_LINES;
use shared::world::{BlockDirection, BlockId, SIGN};

use super::decor::ClientDecorations;
use crate::state::GameState;
use crate::world::{BlockChanged, ChunkLoadEvent, ClientWorldMap};

/// The pixels of the picture of a sign's text for a sixteenth of a block: the board is 14
/// sixteenths wide and 7 high.
const PIXELS_PER_SIXTEENTH: u32 = 28;
pub const TEXT_WIDTH: u32 = 14 * PIXELS_PER_SIXTEENTH;
pub const TEXT_HEIGHT: u32 = 7 * PIXELS_PER_SIXTEENTH;
/// The room left around the lines, in pixels.
const MARGIN_X: f32 = 10.0;
const MARGIN_Y: f32 = 8.0;
/// The size of the letters, in pixels: a line of 30 characters of the usual width fits across.
/// A line wider than the board is drawn smaller.
const FONT_PX: f32 = 36.0;
/// The colour of the letters: nearly black, as the ink of Minecraft's signs.
const INK: [u8; 3] = [24, 20, 16];
/// How far in front of the board the text is drawn, in blocks: enough not to flicker with it.
const LIFT: f32 = 0.004;

/// The game's font, the one of its menus and of the sign editor.
static FONT: LazyLock<Option<FontRef<'static>>> = LazyLock::new(|| {
    FontRef::try_from_slice(include_bytes!(
        "../../../assets/fonts/RustCraftRegular-Bmg3.otf"
    ))
    .inspect_err(|err| warn!("The font of the signs cannot be read: {err}"))
    .ok()
});

/// Whether `lines` say nothing: such a sign is drawn blank, without a picture.
pub fn is_blank(lines: &[String; SIGN_LINES]) -> bool {
    lines.iter().all(|line| line.trim().is_empty())
}

/// How wide `line` is in `font` at `scale`, in pixels.
fn line_width<F: Font>(font: &F, scale: PxScale, line: &str) -> f32 {
    let font = font.as_scaled(scale);
    let mut width = 0.0;
    let mut before = None;
    for c in line.chars() {
        let id = font.glyph_id(c);
        if let Some(before) = before {
            width += font.kern(before, id);
        }
        width += font.h_advance(id);
        before = Some(id);
    }
    width
}

/// The picture of `lines` in `font`, `TEXT_WIDTH` by `TEXT_HEIGHT` RGBA pixels from the top: each
/// line centred across, the four spread from the top of the board to its bottom, the letters
/// opaque and the rest clear, for the wood to show.
pub fn sign_pixels<F: Font>(font: &F, lines: &[String; SIGN_LINES]) -> Vec<u8> {
    let (width, height) = (TEXT_WIDTH as usize, TEXT_HEIGHT as usize);
    let mut alpha = vec![0u8; width * height];
    let pitch = (TEXT_HEIGHT as f32 - 2.0 * MARGIN_Y) / SIGN_LINES as f32;
    let room = TEXT_WIDTH as f32 - 2.0 * MARGIN_X;
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        let mut scale = PxScale::from(FONT_PX.min(pitch));
        let wide = line_width(font, scale, line);
        if wide > room {
            scale = PxScale::from(scale.x * room / wide);
        }
        let scaled = font.as_scaled(scale);
        let wide = line_width(font, scale, line);
        // The letters in the middle of their row, between the ascent and the descent
        let row_middle = MARGIN_Y + pitch * (index as f32 + 0.5);
        let baseline = row_middle + (scaled.ascent() + scaled.descent()) / 2.0;
        let mut x = (TEXT_WIDTH as f32 - wide) / 2.0;
        let mut before = None;
        for c in line.chars() {
            let id = scaled.glyph_id(c);
            if let Some(before) = before {
                x += scaled.kern(before, id);
            }
            let glyph = id.with_scale_and_position(scale, point(x, baseline));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, coverage| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    if (0..width as i32).contains(&px) && (0..height as i32).contains(&py) {
                        let cell = &mut alpha[py as usize * width + px as usize];
                        *cell = (*cell).max((coverage.clamp(0.0, 1.0) * 255.0) as u8);
                    }
                });
            }
            x += scaled.h_advance(id);
            before = Some(id);
        }
    }
    alpha
        .into_iter()
        .flat_map(|a| [INK[0], INK[1], INK[2], a])
        .collect()
}

/// Where the text of a sign turned to `direction` is drawn in its cell, and how it is turned:
/// just in front of the front of its board, the side the sign faces (`BlockDirection::offset`,
/// toward who placed it), its picture's face (+Z) turned out.
pub fn text_transform(direction: BlockDirection) -> Transform {
    let middle_y = (SIGN.min.y + SIGN.max.y) / 2.0;
    let local = Vec3::new(0.5, middle_y, SIGN.min.z - LIFT);
    let [x, z] = direction.turn([local.x - 0.5, local.z - 0.5]);
    let out = direction.offset().as_vec3();
    Transform::from_translation(Vec3::new(x + 0.5, local.y, z + 0.5))
        .with_rotation(Quat::from_rotation_y(out.x.atan2(out.z)))
}

#[derive(Component)]
struct SignText;

/// Draws the text of each sign whose block is there, again when it changed, and takes away the
/// text of a sign broken, emptied, or out of the chunks loaded. Only when something it reads
/// changed: what the server says, a block, or the chunks loaded.
#[allow(clippy::too_many_arguments)]
fn place_sign_texts(
    mut commands: Commands,
    decorations: Res<ClientDecorations>,
    world: Res<ClientWorldMap>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    texts: Query<(), With<SignText>>,
    mut drawn: Local<HashMap<IVec3, (BlockDirection, [String; SIGN_LINES], Entity)>>,
    mut board: Local<Option<Handle<Mesh>>>,
    mut changes: MessageReader<BlockChanged>,
    mut loads: MessageReader<ChunkLoadEvent>,
    mut chunks_seen: Local<usize>,
) {
    let moved = !changes.is_empty() || !loads.is_empty();
    changes.clear();
    loads.clear();
    let chunks = world.blocks.chunk_count();
    if !decorations.is_changed() && !moved && *chunks_seen == chunks {
        return;
    }
    *chunks_seen = chunks;
    let Some(font) = FONT.as_ref() else {
        return;
    };
    let direction_at = |at: IVec3| {
        world
            .blocks
            .get_block(at)
            .filter(|block| block.id == BlockId::Sign)
            .map(|block| block.direction)
    };
    let wanted: HashMap<IVec3, (BlockDirection, &[String; SIGN_LINES])> = decorations
        .decorations
        .signs
        .iter()
        .filter(|(_, lines)| !is_blank(lines))
        .filter_map(|(at, lines)| Some((*at, (direction_at(*at)?, lines))))
        .collect();
    // gone or changed
    drawn.retain(|at, (direction, lines, entity)| {
        let keep = wanted.get(at) == Some(&(*direction, &*lines));
        if !keep {
            commands.entity(*entity).despawn();
        }
        keep
    });
    // a new game left none of those drawn
    if drawn
        .values()
        .any(|(.., entity)| texts.get(*entity).is_err())
    {
        drawn.clear();
    }
    for (at, (direction, lines)) in wanted {
        if drawn.contains_key(&at) {
            continue;
        }
        let mut image = Image::new(
            Extent3d {
                width: TEXT_WIDTH,
                height: TEXT_HEIGHT,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            sign_pixels(font, lines),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        let mesh = board
            .get_or_insert_with(|| {
                meshes.add(Rectangle::new(
                    SIGN.max.x - SIGN.min.x,
                    SIGN.max.y - SIGN.min.y,
                ))
            })
            .clone();
        let mut transform = text_transform(direction);
        transform.translation += at.as_vec3();
        let entity = commands
            .spawn((
                SignText,
                Mesh3d(mesh),
                // Unlit, as the banners: dark ink looks the same in any light, as the board
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color_texture: Some(images.add(image)),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    ..default()
                })),
                transform,
                DespawnOnExit(GameState::Game),
            ))
            .id();
        drawn.insert(at, (direction, lines.clone(), entity));
    }
}

pub fn sign_text_plugin(app: &mut App) {
    app.add_systems(Update, place_sign_texts.run_if(in_state(GameState::Game)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: [&str; SIGN_LINES]) -> [String; SIGN_LINES] {
        text.map(str::to_string)
    }

    /// The columns and rows with ink in `pixels`.
    fn inked(pixels: &[u8]) -> (Vec<u32>, Vec<u32>) {
        let (mut columns, mut rows) = (Vec::new(), Vec::new());
        for (i, pixel) in pixels.chunks(4).enumerate() {
            if pixel[3] > 64 {
                columns.push(i as u32 % TEXT_WIDTH);
                rows.push(i as u32 / TEXT_WIDTH);
            }
        }
        (columns, rows)
    }

    #[test]
    fn the_font_of_the_signs_is_read() {
        assert!(FONT.is_some());
    }

    #[test]
    fn a_blank_sign_has_no_ink() {
        let font = FONT.as_ref().unwrap();
        assert!(is_blank(&lines(["", " ", "", ""])));
        assert!(!is_blank(&lines(["", "", "", "x"])));
        let pixels = sign_pixels(font, &lines(["", "", "", ""]));
        assert_eq!(pixels.len(), (TEXT_WIDTH * TEXT_HEIGHT * 4) as usize);
        assert!(pixels.chunks(4).all(|pixel| pixel[3] == 0));
    }

    #[test]
    fn a_line_is_centred_across_the_board() {
        let font = FONT.as_ref().unwrap();
        let (columns, _) = inked(&sign_pixels(font, &lines(["Home", "", "", ""])));
        let (left, right) = (columns.iter().min().unwrap(), columns.iter().max().unwrap());
        let (before, after) = (*left as i32, (TEXT_WIDTH - 1 - right) as i32);
        assert!((before - after).abs() <= 6, "{before} {after}");
    }

    #[test]
    fn the_lines_go_down_the_board_in_their_rows() {
        let font = FONT.as_ref().unwrap();
        let quarter = TEXT_HEIGHT / SIGN_LINES as u32;
        for row in 0..SIGN_LINES {
            let mut text = lines(["", "", "", ""]);
            text[row] = "Ab".to_string();
            let (_, rows) = inked(&sign_pixels(font, &text));
            let middle = rows.iter().sum::<u32>() / rows.len() as u32;
            assert_eq!(middle / quarter, row as u32, "{row}: {middle}");
        }
    }

    #[test]
    fn a_full_line_of_wide_letters_stays_on_the_board() {
        let font = FONT.as_ref().unwrap();
        let wide = "W".repeat(shared::messages::SIGN_LINE_LENGTH);
        let (columns, _) = inked(&sign_pixels(font, &lines([&wide, "", "", ""])));
        assert!(*columns.iter().min().unwrap() >= (MARGIN_X as u32).saturating_sub(2));
        assert!(*columns.iter().max().unwrap() <= TEXT_WIDTH - MARGIN_X as u32 + 2);
    }

    #[test]
    fn the_text_lies_on_the_front_of_the_board_and_faces_out() {
        for direction in [
            BlockDirection::Front,
            BlockDirection::Right,
            BlockDirection::Back,
            BlockDirection::Left,
        ] {
            let transform = text_transform(direction);
            let out = direction.offset().as_vec3();
            assert!(
                (transform.rotation * Vec3::Z).distance(out) < 1e-5,
                "{direction:?}"
            );
            // In front of the middle of the board, toward the side it faces
            let from_middle = transform.translation - Vec3::new(0.5, 0.0, 0.5);
            let ahead = from_middle.dot(out);
            assert!(
                ahead > 1.0 / 16.0 && ahead < 1.0 / 16.0 + 0.01,
                "{direction:?}"
            );
            // its right, as one reads it, toward the right of who faces the sign
            let right = transform.rotation * Vec3::X;
            let readers_right = (-out).cross(Vec3::Y);
            assert!((right - readers_right).length() < 1e-5, "{direction:?}");
        }
    }
}
