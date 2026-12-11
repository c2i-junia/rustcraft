//! The pixels of the minimap: the surface around the player, in the colours of the blocks, with
//! the relief shaded from the north and the water darkened by its depth.

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use shared::world::BlockId;
use shared::CHUNK_SIZE;

use super::colors::MinimapColors;
use super::surface::{MinimapSurface, Surface, MAX_WATER_DEPTH, TILE_CELLS};

/// The width and the height of the map, in pixels, which are logical px on screen.
pub const MAP_SIZE: u32 = 128;

/// The colour of what is not loaded: `SLOT` of the theme, crossed by stripes of `HATCH`.
pub const UNLOADED: [u8; 3] = [0x0C, 0x0E, 0x12];
const HATCH: [u8; 3] = [0x16, 0x19, 0x20];

/// The colour of the pixel `(x, y)` of an image where nothing is loaded: diagonal stripes, which
/// tell it from dark ground.
pub fn unloaded(x: u32, y: u32) -> [u8; 3] {
    if ((x + y) / 2).is_multiple_of(3) {
        HATCH
    } else {
        UNLOADED
    }
}

/// A block higher than the one north of it is lighter by this factor, a lower one darker.
const LIGHTER: f32 = 1.12;
const DARKER: f32 = 0.82;
/// The share of the colour of the water over its floor in the shallowest water: about the alpha
/// of the texture of the water, with which the game draws it. It grows to all of it in the
/// deepest water.
const SHALLOW_WATER: f32 = 0.7;
/// The share of its colour the deepest water loses.
const DEEP_WATER_DARKENING: f32 = 0.5;

/// The colour of `surface`, of the colour `color`, whose northern neighbour on the map is
/// `north`. Under water, `color` is the floor's, seen through water of the colour `water`.
pub fn shade(color: [u8; 3], water: [u8; 3], surface: Surface, north: Option<Surface>) -> [u8; 3] {
    if surface.water_depth > 0 {
        let deep = f32::from(surface.water_depth) / f32::from(MAX_WATER_DEPTH);
        let share = SHALLOW_WATER + (1.0 - SHALLOW_WATER) * deep;
        let darkening = 1.0 - DEEP_WATER_DARKENING * deep;
        return std::array::from_fn(|i| {
            let mixed = f32::from(color[i]) * (1.0 - share) + f32::from(water[i]) * share;
            (mixed * darkening).round() as u8
        });
    }
    let factor = match north {
        Some(north) if surface.y > north.y => LIGHTER,
        Some(north) if surface.y < north.y => DARKER,
        _ => 1.0,
    };
    color.map(|channel| (f32::from(channel) * factor).round().min(255.0) as u8)
}

/// Writes into `pixels`, RGBA rows from the north, the map centred on the column `center`
/// (x, z), each pixel showing a column every `zoom` blocks.
///
/// Row by row, each row tile by tile: the tiles of a pixel and of its northern neighbour are
/// looked up once for the pixels of a row that fall in the same column of chunks, and a pixel
/// shaded as the one before it (`Shading`) takes its colour, rather than three lookups in hash
/// maps a pixel, 50 000 for a drawing, and the shading of each.
pub fn compose(
    surface: &MinimapSurface,
    colors: &MinimapColors,
    center: IVec2,
    zoom: i32,
    pixels: &mut [u8],
) {
    let half = MAP_SIZE as i32 / 2;
    let water = colors.get(BlockId::Water);
    let mut last: Option<(Shading, [u8; 3])> = None;
    let (rows, _) = pixels
        .as_chunks_mut::<4>()
        .0
        .as_chunks_mut::<{ MAP_SIZE as usize }>();
    for (y, row) in rows.iter_mut().enumerate() {
        let z = center.y + (y as i32 - half) * zoom;
        let (tile_z, cell_z) = (z.div_euclid(CHUNK_SIZE), z.rem_euclid(CHUNK_SIZE));
        let north_z = z - zoom;
        let (north_tile_z, north_cell_z) = (
            north_z.div_euclid(CHUNK_SIZE),
            north_z.rem_euclid(CHUNK_SIZE),
        );
        let mut tiles = None;
        for (x, pixel) in row.iter_mut().enumerate() {
            let at = center.x + (x as i32 - half) * zoom;
            let tile_x = at.div_euclid(CHUNK_SIZE);
            let (here_tile, north_tile) = match tiles {
                Some((tx, here, north)) if tx == tile_x => (here, north),
                _ => {
                    let here = surface.tile(IVec2::new(tile_x, tile_z));
                    let north = if north_tile_z == tile_z {
                        here
                    } else {
                        surface.tile(IVec2::new(tile_x, north_tile_z))
                    };
                    tiles = Some((tile_x, here, north));
                    (here, north)
                }
            };
            let column = at.rem_euclid(CHUNK_SIZE) * CHUNK_SIZE;
            let here = here_tile.and_then(|tile| tile[(column + cell_z) as usize]);
            let color = match here {
                Some(here) => {
                    let north = north_tile.and_then(|tile| tile[(column + north_cell_z) as usize]);
                    let shading = Shading::of(here, north);
                    match last {
                        Some((last, color)) if last == shading => color,
                        _ => {
                            let color = shade(colors.get(here.block), water, here, north);
                            last = Some((shading, color));
                            color
                        }
                    }
                }
                None => unloaded(x as u32, y as u32),
            };
            *pixel = [color[0], color[1], color[2], 255];
        }
    }
}

/// What the colour `shade` gives a surface depends on: its block, the depth of its water, and
/// out of the water, whether it is higher or lower than its northern neighbour.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shading {
    block: BlockId,
    water_depth: u8,
    slope: std::cmp::Ordering,
}

impl Shading {
    fn of(surface: Surface, north: Option<Surface>) -> Self {
        let slope = match north {
            Some(north) if surface.water_depth == 0 => surface.y.cmp(&north.y),
            _ => std::cmp::Ordering::Equal,
        };
        Self {
            block: surface.block,
            water_depth: surface.water_depth,
            slope,
        }
    }
}

/// Writes into `pixels`, RGBA rows of `width` pixels from the north, the whole surface at one
/// block a pixel, the top-left pixel showing the column `corner` (x, z). The image must hold
/// every column of chunks of the surface.
pub fn compose_world(
    surface: &MinimapSurface,
    colors: &MinimapColors,
    corner: IVec2,
    width: u32,
    pixels: &mut [u8],
) {
    let pixels = pixels.as_chunks_mut::<4>().0;
    for (index, pixel) in pixels.iter_mut().enumerate() {
        let color = unloaded(index as u32 % width, index as u32 / width);
        *pixel = [color[0], color[1], color[2], 255];
    }
    // Tile by tile rather than pixel by pixel: a column's neighbours are mostly in its tile
    for (column, cells) in surface.tiles() {
        draw_tile(surface, colors, column, cells, corner, width, pixels);
    }
}

/// Draws over `pixels`, as `compose_world` does, the cells seen of the column of chunks
/// `column`, `cells`.
fn draw_tile(
    surface: &MinimapSurface,
    colors: &MinimapColors,
    column: IVec2,
    cells: &[Option<Surface>; TILE_CELLS],
    corner: IVec2,
    width: u32,
    pixels: &mut [[u8; 4]],
) {
    let water = colors.get(BlockId::Water);
    let north_tile = surface.tile(column - IVec2::Y);
    let origin = column * CHUNK_SIZE - corner;
    for (cell, here) in cells.iter().enumerate() {
        let Some(here) = *here else {
            continue;
        };
        let (x, z) = (cell as i32 / CHUNK_SIZE, cell as i32 % CHUNK_SIZE);
        let north = if z > 0 {
            cells[cell - 1]
        } else {
            north_tile.and_then(|tile| tile[cell + CHUNK_SIZE as usize - 1])
        };
        let color = shade(colors.get(here.block), water, here, north);
        let index = (origin.y + z) * width as i32 + origin.x + x;
        pixels[index as usize] = [color[0], color[1], color[2], 255];
    }
}

/// Draws again into `pixels`, which `compose_world` drew with the same `corner` and `width` when
/// the surface was at the revision `since` and held the columns of chunks `drawn`, the columns
/// that changed since: those gone, those come, those whose cells changed, and the columns south
/// of them, whose shading reads them. `drawn` becomes the columns held now. Drawing the whole
/// world at a render distance of 64 took 55 ms, every `REDRAW_EVERY` while blocks changed.
pub fn compose_changes(
    surface: &MinimapSurface,
    colors: &MinimapColors,
    corner: IVec2,
    width: u32,
    since: u64,
    drawn: &mut HashSet<IVec2>,
    pixels: &mut [u8],
) {
    let pixels = pixels.as_chunks_mut::<4>().0;
    let height = (pixels.len() / width as usize) as i32;
    let mut again: HashSet<IVec2> = drawn
        .iter()
        .copied()
        .filter(|column| !surface.holds(*column))
        .collect();
    drawn.retain(|column| surface.holds(*column));
    for (column, changed) in surface.changes() {
        if drawn.insert(column) || changed > since {
            again.insert(column);
        }
    }
    let south: Vec<IVec2> = again.iter().map(|column| *column + IVec2::Y).collect();
    again.extend(south);
    for column in again {
        let origin = column * CHUNK_SIZE - corner;
        if origin.x < 0
            || origin.y < 0
            || origin.x + CHUNK_SIZE > width as i32
            || origin.y + CHUNK_SIZE > height
        {
            continue;
        }
        for z in 0..CHUNK_SIZE {
            for x in 0..CHUNK_SIZE {
                let (x, y) = ((origin.x + x) as u32, (origin.y + z) as u32);
                let color = unloaded(x, y);
                pixels[(y * width + x) as usize] = [color[0], color[1], color[2], 255];
            }
        }
        if let Some(cells) = surface.tile(column) {
            draw_tile(surface, colors, column, cells, corner, width, pixels);
        }
    }
}

#[cfg(test)]
mod tests {
    use shared::world::{BlockData, BlockDirection, Chunk, ChunkMap};

    use super::*;

    fn at(y: i32) -> Surface {
        Surface {
            block: BlockId::Grass,
            y,
            water_depth: 0,
        }
    }

    #[test]
    fn the_relief_is_shaded_from_the_north_and_water_by_its_depth() {
        let color = [100, 200, 250];
        let blue = [0, 0, 200];
        assert_eq!(shade(color, blue, at(10), Some(at(10))), color);
        assert_eq!(shade(color, blue, at(10), None), color);
        assert_eq!(shade(color, blue, at(11), Some(at(10))), [112, 224, 255]);
        assert_eq!(shade(color, blue, at(9), Some(at(10))), [82, 164, 205]);
        let water = |water_depth| Surface {
            block: BlockId::Sand,
            y: 62,
            water_depth,
        };
        // water is flat: its floor shows through it, less and darker as it deepens
        assert_eq!(shade(color, blue, water(1), Some(at(0))), [27, 54, 207]);
        assert_eq!(shade(color, blue, water(8), None), [11, 22, 156]);
        assert_eq!(
            shade(color, blue, water(MAX_WATER_DEPTH), None),
            [0, 0, 100]
        );
    }

    #[test]
    fn the_map_is_centred_on_the_player_with_the_north_up_and_zooms_out() {
        let mut map = ChunkMap::default();
        map.insert_chunk(IVec3::ZERO, Chunk::new());
        // north (-z) and east (+x) of the centre, in the chunk next to the origin
        let block = |id| BlockData::new(id, BlockDirection::Front);
        map.set_block(IVec3::new(4, 0, 2), block(BlockId::Stone));
        map.set_block(IVec3::new(5, 0, 1), block(BlockId::Sand));
        let mut surface = MinimapSurface::of(&map);
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, usize::MAX);
        let colors = MinimapColors::of([(BlockId::Stone, [1, 2, 3]), (BlockId::Sand, [9, 8, 7])]);

        let mut pixels = vec![0; (MAP_SIZE * MAP_SIZE * 4) as usize];
        let pixel = |pixels: &[u8], x: i32, y: i32| {
            let index = ((y + 64) * MAP_SIZE as i32 + x + 64) as usize * 4;
            <[u8; 4]>::try_from(&pixels[index..index + 4]).unwrap()
        };
        compose(&surface, &colors, IVec2::new(4, 2), 1, &mut pixels);
        assert_eq!(pixel(&pixels, 0, 0), [1, 2, 3, 255]);
        assert_eq!(pixel(&pixels, 1, -1), [9, 8, 7, 255]);
        // the rest of the loaded chunk is air, and beyond it nothing is loaded
        let [r, g, b] = unloaded(63, 64);
        assert_eq!(pixel(&pixels, -1, 0), [r, g, b, 255]);

        // two blocks a pixel: the sand, one block east and one north, is not drawn
        compose(&surface, &colors, IVec2::new(4, 2), 2, &mut pixels);
        assert_eq!(pixel(&pixels, 0, 0), [1, 2, 3, 255]);
        assert_eq!(pixel(&pixels, 1, -1)[..3], unloaded(65, 63));
    }

    /// `compose` as it was, a pixel at a time, each looked up in the surface.
    fn compose_pixel_by_pixel(
        surface: &MinimapSurface,
        colors: &MinimapColors,
        center: IVec2,
        zoom: i32,
        pixels: &mut [u8],
    ) {
        let half = MAP_SIZE as i32 / 2;
        let water = colors.get(BlockId::Water);
        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let column = IVec2::new(
                index as i32 % MAP_SIZE as i32 - half,
                index as i32 / MAP_SIZE as i32 - half,
            );
            let at = center + column * zoom;
            let color = match surface.get(at.x, at.y) {
                Some(here) => shade(
                    colors.get(here.block),
                    water,
                    here,
                    surface.get(at.x, at.y - zoom),
                ),
                None => unloaded(index as u32 % MAP_SIZE, index as u32 / MAP_SIZE),
            };
            *pixel = [color[0], color[1], color[2], 255];
        }
    }

    #[test]
    fn the_map_is_drawn_tile_by_tile_as_it_was_pixel_by_pixel() {
        let mut map = ChunkMap::default();
        let block = |id| BlockData::new(id, BlockDirection::Front);
        // Hills of stone, grass and sand in some chunks around the origin, water in the
        // hollows, holes where no chunk is
        for cx in -5..5_i32 {
            for cz in -5..5_i32 {
                if (cx * 7 + cz * 3).rem_euclid(5) == 0 {
                    continue;
                }
                map.insert_chunk(IVec3::new(cx, 0, cz), Chunk::new());
                for x in cx * 16..cx * 16 + 16 {
                    for z in cz * 16..cz * 16 + 16 {
                        let height = (x * 3 + z * 5).rem_euclid(11) + (x * z).rem_euclid(3);
                        let id = [BlockId::Stone, BlockId::Grass, BlockId::Sand]
                            [(x + z).rem_euclid(3) as usize];
                        map.set_block(IVec3::new(x, height, z), block(id));
                        for y in height + 1..8 {
                            map.set_block(IVec3::new(x, y, z), block(BlockId::Water));
                        }
                    }
                }
            }
        }
        let mut surface = MinimapSurface::of(&map);
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, usize::MAX);
        let colors = MinimapColors::of([
            (BlockId::Stone, [100, 100, 100]),
            (BlockId::Grass, [40, 160, 30]),
            (BlockId::Sand, [220, 200, 120]),
            (BlockId::Water, [20, 40, 200]),
        ]);
        let size = (MAP_SIZE * MAP_SIZE * 4) as usize;
        let (mut tiled, mut by_pixel) = (vec![0; size], vec![0; size]);
        for zoom in super::super::ZOOMS {
            for center in [
                IVec2::ZERO,
                IVec2::new(-17, 33),
                IVec2::new(5, -61),
                IVec2::new(-80, -3),
            ] {
                compose(&surface, &colors, center, zoom, &mut tiled);
                compose_pixel_by_pixel(&surface, &colors, center, zoom, &mut by_pixel);
                assert!(tiled == by_pixel, "zoom {zoom}, centre {center}");
            }
        }
    }

    #[test]
    fn the_world_drawn_again_where_it_changed_is_the_world_drawn_whole() {
        let mut map = ChunkMap::default();
        let block = |id| BlockData::new(id, BlockDirection::Front);
        for x in 0..3 {
            for z in 0..3 {
                if (x, z) != (1, 1) {
                    map.insert_chunk(IVec3::new(x, 0, z), Chunk::new());
                }
            }
        }
        for x in 0..48 {
            for z in 0..48 {
                let id = if (x + z) % 2 == 0 {
                    BlockId::Stone
                } else {
                    BlockId::Sand
                };
                map.set_block(IVec3::new(x, (x + 2 * z) % 7, z), block(id));
            }
        }
        let mut surface = MinimapSurface::of(&map);
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, usize::MAX);
        let colors =
            MinimapColors::of([(BlockId::Stone, [1, 2, 3]), (BlockId::Sand, [90, 80, 70])]);
        let mut pixels = vec![0; 48 * 48 * 4];
        compose_world(&surface, &colors, IVec2::ZERO, 48, &mut pixels);
        let mut drawn: HashSet<IVec2> = surface.changes().map(|(column, _)| column).collect();
        let since = surface.revision;

        // a block raised on the north edge of a column, which shades the column south of it
        let raised = IVec3::new(3, 6, 15);
        map.set_block(raised, block(BlockId::Stone));
        surface.block_changed(&map, raised, IVec2::ZERO, i32::MAX);
        // a column gone, and one come in the middle
        map.remove_chunk(IVec3::new(2, 0, 1));
        surface.chunk_unloaded(IVec3::new(2, 0, 1), IVec2::ZERO, i32::MAX);
        map.insert_chunk(IVec3::ONE.with_y(0), Chunk::new());
        map.set_block(IVec3::new(20, 3, 20), block(BlockId::Sand));
        surface.chunk_loaded(IVec3::ONE.with_y(0));
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, usize::MAX);
        assert_eq!(surface.bounds(), Some((IVec2::ZERO, IVec2::splat(2))));

        compose_changes(
            &surface,
            &colors,
            IVec2::ZERO,
            48,
            since,
            &mut drawn,
            &mut pixels,
        );
        let mut whole = vec![0; 48 * 48 * 4];
        compose_world(&surface, &colors, IVec2::ZERO, 48, &mut whole);
        assert!(pixels == whole);
        let held: HashSet<IVec2> = surface.changes().map(|(column, _)| column).collect();
        assert_eq!(drawn, held);
    }

    #[test]
    fn the_whole_world_is_drawn_as_the_minimap_draws_it() {
        let mut map = ChunkMap::default();
        for chunk in [IVec3::ZERO, IVec3::new(0, 0, -1), IVec3::new(1, 0, 1)] {
            map.insert_chunk(chunk, Chunk::new());
        }
        let block = |id| BlockData::new(id, BlockDirection::Front);
        for x in 0..32 {
            for z in -16..32_i32 {
                if map.chunk(IVec3::new(x / 16, 0, z.div_euclid(16))).is_some() {
                    let id = if (x + z) % 3 == 0 {
                        BlockId::Stone
                    } else {
                        BlockId::Sand
                    };
                    map.set_block(IVec3::new(x, (x * z).rem_euclid(5), z), block(id));
                }
            }
        }
        let mut surface = MinimapSurface::of(&map);
        surface.scan_dirty(&map, IVec2::ZERO, i32::MAX, usize::MAX);
        let colors =
            MinimapColors::of([(BlockId::Stone, [1, 2, 3]), (BlockId::Sand, [90, 80, 70])]);
        assert_eq!(
            surface.bounds(),
            Some((IVec2::new(0, -1), IVec2::new(1, 1)))
        );

        // 32 × 48 blocks from (0, -16); the same pixels as the minimap's at one block a pixel
        let mut world = vec![0; 32 * 48 * 4];
        compose_world(&surface, &colors, IVec2::new(0, -16), 32, &mut world);
        let mut minimap = vec![0; (MAP_SIZE * MAP_SIZE * 4) as usize];
        compose(&surface, &colors, IVec2::new(64, 48), 1, &mut minimap);
        for y in 0..48 {
            let row = |pixels: &[u8], from: usize| pixels[from * 4..(from + 32) * 4].to_vec();
            assert_eq!(row(&world, y * 32), row(&minimap, y * 128), "row {y}");
        }
    }
}
