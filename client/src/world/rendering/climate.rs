//! The climate of the columns around the player, which `chunk.wgsl` reads to colour the grass
//! and the leaves from the colour maps of the texture pack, as Minecraft does: each biome has
//! its place on the colour maps, and a column takes the mean of the places of the columns
//! around it (`BiomeBlend`), so that the colour fades across the border of two biomes.
//!
//! The climate lies in a texture of one texel per world column, wrapped around: the column
//! `(x, z)` is at `(x, z)` modulo its size. It holds more columns than the render distance
//! reaches across, so that no two chunks drawn at once share a texel. The climate of a column
//! is computed from the seed when its first chunk arrives, on the task pool. With it, what
//! falls on the column when it rains (`PrecipitationKind`), which the rain and the snow read.
//!
//! Beside it, the water map holds the tint of the water of each column (`BiomeLook::water`),
//! blended the same way (`biome_look`): a map as large only in a world whose biomes tint their
//! water, else of one texel that tints nothing.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    Extent3d, Origin3d, TexelCopyBufferLayout, TextureDimension, TextureFormat,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::tasks::{block_on, futures_lite::future};
use shared::world::{BiomeDef, Precipitation, TerrainNoises};
use shared::CHUNK_SIZE;

use crate::constants::MAX_CHUNK_RENDER_DISTANCE_RADIUS;
use crate::frame_work::{self, Work};
use crate::world::biome_look::{tint_sum, water_texel};
use crate::world::{ChunkLoadEvent, ChunkMaterial, ClientWorldMap, MaterialResource};

/// The terrain noises of the world joined, built from the seed the server sent.
#[derive(Resource, Clone)]
pub struct WorldBiomes(pub Arc<TerrainNoises>);

/// Where the worldgen mods of the server joined lowered the surface, as it sent them with its
/// answer: the light of the sky reads them where the chunks above are not loaded.
#[derive(Resource, Clone)]
pub struct WorldSkyWells(pub Arc<[shared::world::SkyWell]>);

/// The largest `BiomeBlend::radius` the player may choose: a square of 15 by 15 columns, as
/// Minecraft's largest biome blend.
pub const MAX_BIOME_BLEND: u32 = 7;

/// How far the colour of the grass and of the leaves blends across the border of two biomes, in
/// columns: each column takes the mean of the square of `2 * radius + 1` columns on a side
/// around it, as Minecraft's biome blend. 0 keeps the colour of each biome to its own columns.
/// Saved in `video.ron`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BiomeBlend {
    pub radius: u32,
}

impl Default for BiomeBlend {
    /// A square of 5 by 5 columns, as Minecraft's default
    fn default() -> Self {
        Self { radius: 2 }
    }
}

impl BiomeBlend {
    /// Sets the radius, kept within the bounds the player may choose.
    pub fn set(&mut self, radius: u32) {
        self.radius = radius.min(MAX_BIOME_BLEND);
    }

    /// Columns along a side of the square a column takes the mean of.
    pub fn side(self) -> u32 {
        2 * self.radius + 1
    }
}

/// Columns of chunks along each side of the climate map: those of the largest render distance,
/// and one more on each side for the chunks that are left behind as the player walks away.
const MAP_CHUNKS: i32 = 2 * MAX_CHUNK_RENDER_DISTANCE_RADIUS as i32 + 3;

/// Texels along each side of the climate map.
pub const CLIMATE_MAP_SIZE: u32 = (MAP_CHUNKS * CHUNK_SIZE) as u32;

/// What falls on a column from a rainy sky, after its biome. The snow line is a height: the
/// shaders make snow of whatever falls high enough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PrecipitationKind {
    Rain = 0,
    Snow = 1,
    None = 2,
}

/// What falls on a column of `biome`, as its look says: snow in the cold, nothing in the dry
/// heat, rain elsewhere.
pub fn precipitation_kind(biome: &BiomeDef) -> PrecipitationKind {
    match biome.look.precipitation {
        Precipitation::Rain => PrecipitationKind::Rain,
        Precipitation::Snow => PrecipitationKind::Snow,
        Precipitation::None => PrecipitationKind::None,
    }
}

/// What falls on the column `(x, z)` after the climate map `map`; `None` while the column is not
/// known yet.
pub fn precipitation_at(map: &Image, x: i32, z: i32) -> Option<PrecipitationKind> {
    let size = CLIMATE_MAP_SIZE as i32;
    let start = ((z.rem_euclid(size) * size + x.rem_euclid(size)) * 4) as usize;
    let texel = map.data.as_ref()?.get(start..start + 4)?;
    (texel[3] != 0).then(|| match texel[2] {
        0 => PrecipitationKind::Rain,
        1 => PrecipitationKind::Snow,
        _ => PrecipitationKind::None,
    })
}

/// The place of `biome` on the colour maps, from their bottom right corner: the temperature
/// along x, and the downfall times the temperature along y, as Minecraft reads them. The means
/// of the columns are taken of these, the places themselves.
fn colormap_place(biome: &BiomeDef) -> [f64; 2] {
    let [temperature, downfall] = biome.look.colormap.map(|value| value.clamp(0.0, 1.0));
    [temperature, temperature * downfall]
}

/// The texel of a column whose place on the colour maps is `place`, `colormap_place` or a mean
/// of them, and on which `kind` falls: the place in red and green, the kind in blue, and an
/// opaque alpha that tells a known column from one not computed yet.
fn place_texel([x, y]: [f64; 2], kind: PrecipitationKind) -> [u8; 4] {
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(x), byte(y), kind as u8, 255]
}

/// The texels of a chunk column on the climate map and on the water map, by `x * 16 + z`:
/// none on the water map in a world whose biomes do not tint their water.
#[derive(Debug, Clone, Default)]
pub(crate) struct ColumnTexels {
    climate: Vec<[u8; 4]>,
    water: Vec<[u8; 4]>,
}

/// The numbers summed over the columns around each: the place on the colour maps (2), then the
/// tint of the water (`tint_sum`, 4).
const CHANNELS: usize = 6;

/// The texels of the 16 by 16 columns of the chunk column `column` (x, z), by `x * 16 + z`:
/// the mean of the places of the columns within `blend` of each, and the kind of precipitation
/// of the column itself; and with `water`, the mean of their tints of the water.
fn column_texels(
    noises: &TerrainNoises,
    column: IVec2,
    blend: BiomeBlend,
    water: bool,
) -> ColumnTexels {
    let radius = blend.radius as i32;
    // The columns read, `radius` past the chunk column on each side, and the sums of their
    // values from the corner of the window: `sums[i][j]` holds those of the `i` by `j` first
    let window = CHUNK_SIZE + 2 * radius;
    let corner = column * CHUNK_SIZE - radius;
    let width = window as usize + 1;
    let channels = if water { CHANNELS } else { 2 };
    let mut sums = vec![[0.0; CHANNELS]; width * width];
    let mut kinds = vec![PrecipitationKind::Rain; width * width];
    // row by row along x
    let shapes = noises.column_shapes((corner.x, corner.y), window, window);
    for i in 0..window as usize {
        for j in 0..window as usize {
            let biome = noises.biomes().get(shapes[j * window as usize + i].biome);
            kinds[i * width + j] = precipitation_kind(biome);
            let mut values = [0.0; CHANNELS];
            values[..2].copy_from_slice(&colormap_place(biome));
            if water {
                let tint = tint_sum(biome.look.water).to_array();
                for (value, channel) in values[2..].iter_mut().zip(tint) {
                    *value = f64::from(channel);
                }
            }
            for axis in 0..channels {
                sums[(i + 1) * width + j + 1][axis] =
                    values[axis] + sums[i * width + j + 1][axis] + sums[(i + 1) * width + j][axis]
                        - sums[i * width + j][axis];
            }
        }
    }
    let side = blend.side() as usize;
    let count = (side * side) as f64;
    let mut texels = ColumnTexels {
        climate: Vec::with_capacity((CHUNK_SIZE * CHUNK_SIZE) as usize),
        water: Vec::new(),
    };
    for x in 0..CHUNK_SIZE as usize {
        for z in 0..CHUNK_SIZE as usize {
            let mean = |axis: usize| {
                (sums[(x + side) * width + z + side][axis]
                    - sums[x * width + z + side][axis]
                    - sums[(x + side) * width + z][axis]
                    + sums[x * width + z][axis])
                    / count
            };
            let own = kinds[(x + radius as usize) * width + z + radius as usize];
            texels.climate.push(place_texel([mean(0), mean(1)], own));
            if water {
                let tint = Vec4::new(
                    mean(2) as f32,
                    mean(3) as f32,
                    mean(4) as f32,
                    mean(5) as f32,
                );
                texels.water.push(water_texel(tint));
            }
        }
    }
    texels
}

/// A new climate map, where no column is known yet.
pub fn new_climate_map() -> Image {
    Image::new_fill(
        Extent3d {
            width: CLIMATE_MAP_SIZE,
            height: CLIMATE_MAP_SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 4],
        // Not sRGB: the texels are numbers, not colours
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    )
}

/// A new water map: as large as the climate map if `full`, of one texel else, where no column
/// is tinted. Its colours are sRGB, which the shader reads as linear.
pub fn new_water_map(full: bool) -> Image {
    let size = if full { CLIMATE_MAP_SIZE } else { 1 };
    Image::new_fill(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// Writes the texels of the chunk column `column` into `map`.
fn write_column(map: &mut Image, column: IVec2, texels: &[[u8; 4]]) {
    let size = map.width() as i32;
    let Some(data) = map.data.as_mut() else {
        return;
    };
    for (index, texel) in texels.iter().enumerate() {
        let local = IVec2::new(index as i32 / CHUNK_SIZE, index as i32 % CHUNK_SIZE);
        let at = (column * CHUNK_SIZE + local).rem_euclid(IVec2::splat(size));
        let start = ((at.y * size + at.x) * 4) as usize;
        data[start..start + 4].copy_from_slice(texel);
    }
}

/// The chunk columns written on the climate map this frame, which the render world copies
/// into the map's texture, 16 by 16 texels each. The map's asset is changed only when it is
/// made or cleared: a change of it uploads its 17 MB whole, which each frame a column was
/// computed in, as the player explores, would otherwise pay. The same for the water map.
#[derive(Resource, Clone, Default, ExtractResource)]
pub struct ClimateWrites {
    map: AssetId<Image>,
    /// The texel of the corner of each column on the map, and its texels row by row: along x,
    /// then z.
    columns: Vec<(UVec2, Vec<u8>)>,
    water_map: AssetId<Image>,
    water_columns: Vec<(UVec2, Vec<u8>)>,
}

/// The texel of the corner of the chunk column `column` on a map of `size` texels a side, and
/// the texels of the column (`column_texels`, by `x * 16 + z`) row by row as a texture holds
/// them.
fn column_rows(column: IVec2, texels: &[[u8; 4]], size: i32) -> (UVec2, Vec<u8>) {
    let corner = (column * CHUNK_SIZE)
        .rem_euclid(IVec2::splat(size))
        .as_uvec2();
    let side = CHUNK_SIZE as usize;
    let rows = (0..side)
        .flat_map(|z| (0..side).map(move |x| x * side + z))
        .flat_map(|index| texels[index])
        .collect();
    (corner, rows)
}

/// Copies the columns of `ClimateWrites` into the texture of the climate map, once they were
/// extracted.
fn write_climate_columns(
    writes: Res<ClimateWrites>,
    images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
) {
    if !writes.is_changed() {
        return;
    }
    let maps = [
        (writes.map, &writes.columns),
        (writes.water_map, &writes.water_columns),
    ];
    for (map, columns) in maps {
        // Not uploaded yet: its first upload holds the columns
        if let Some(image) = images.get(map).filter(|_| !columns.is_empty()) {
            write_columns(image, columns, &queue);
        }
    }
}

/// Copies `columns` into the texture of `image`.
fn write_columns(image: &GpuImage, columns: &[(UVec2, Vec<u8>)], queue: &RenderQueue) {
    let side = CHUNK_SIZE as u32;
    // (a map whose new size is not uploaded yet takes them with its upload)
    let fits = |corner: &UVec2| {
        corner.x + side <= image.texture.width() && corner.y + side <= image.texture.height()
    };
    for (corner, rows) in columns.iter().filter(|(corner, _)| fits(corner)) {
        let mut target = image.texture.as_image_copy();
        target.origin = Origin3d {
            x: corner.x,
            y: corner.y,
            z: 0,
        };
        queue.write_texture(
            target,
            rows,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(side * 4),
                rows_per_image: Some(side),
            },
            Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// The copy of the columns written on the climate map into its texture (`ClimateWrites`).
pub fn climate_writes_plugin(app: &mut App) {
    app.init_resource::<ClimateWrites>()
        .add_plugins(ExtractResourcePlugin::<ClimateWrites>::default());
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app.add_systems(
            Render,
            write_climate_columns.in_set(RenderSystems::PrepareResources),
        );
    }
}

/// Writes the climate of every column of `columns` into `map` at once, for the scenes of the
/// benchmarks.
#[cfg(test)]
pub(crate) fn fill_climate_map(
    map: &mut Image,
    noises: &TerrainNoises,
    columns: &[IVec2],
    blend: BiomeBlend,
) {
    for column in columns {
        write_column(
            map,
            *column,
            &column_texels(noises, *column, blend, false).climate,
        );
    }
}

/// The chunk columns written on the climate map, and those being computed.
#[derive(Resource, Default)]
pub struct ClimateMap {
    /// The chunk column whose climate each slot of the map holds, by slot.
    slots: HashMap<IVec2, IVec2>,
    tasks: Vec<(IVec2, Work<ColumnTexels>)>,
    /// Whether the biomes of the world tint their water: the water map is written then.
    water: bool,
}

impl ClimateMap {
    fn slot(column: IVec2) -> IVec2 {
        column.rem_euclid(IVec2::splat(MAP_CHUNKS))
    }

    /// Starts computing the climate of `column`, unless it is on the map or on its way.
    fn request(&mut self, column: IVec2, noises: &Arc<TerrainNoises>, blend: BiomeBlend) {
        if self.slots.get(&Self::slot(column)) == Some(&column)
            || self.tasks.iter().any(|(pending, _)| *pending == column)
        {
            return;
        }
        let noises = Arc::clone(noises);
        let water = self.water;
        let task = frame_work::spawn(async move { column_texels(&noises, column, blend, water) });
        self.tasks.push((column, task));
    }
}

/// Fills the climate map with the columns of the chunks that arrive. A new world, whose seed
/// gives other biomes, empties it first and fills it again with the chunks already held. A new
/// biome blend computes them all again, and keeps the old texels until the new ones replace
/// them; the tasks of the old blend are dropped, which cancels them. A new world makes the water
/// map as large as the climate map if its biomes tint their water, and of one texel else.
#[allow(clippy::too_many_arguments)]
pub fn update_climate_map_system(
    mut map: ResMut<ClimateMap>,
    biomes: Option<Res<WorldBiomes>>,
    blend: Res<BiomeBlend>,
    mut chunk_loads: MessageReader<ChunkLoadEvent>,
    world_map: Res<ClientWorldMap>,
    materials: Res<MaterialResource>,
    mut images: ResMut<Assets<Image>>,
    mut writes: ResMut<ClimateWrites>,
    chunk_materials: Option<ResMut<Assets<ChunkMaterial>>>,
) {
    if !writes.columns.is_empty() || !writes.water_columns.is_empty() {
        writes.columns.clear();
        writes.water_columns.clear();
    }
    let Some(biomes) = biomes else {
        chunk_loads.clear();
        return;
    };
    if biomes.is_changed() || blend.is_changed() {
        let water = tints_water(&biomes.0);
        *map = ClimateMap { water, ..default() };
        if biomes.is_changed() {
            // cleared where it is: a new map of its 17 MB took about 40 ms
            if let Some(mut image) = images.get_mut(&materials.climate_map) {
                match image.data.as_mut() {
                    Some(data) => data.fill(0),
                    None => *image = new_climate_map(),
                }
            }
            resize_water_map(&mut images, &materials, chunk_materials, water);
        }
        let columns: HashSet<IVec2> = world_map
            .blocks
            .chunk_positions()
            .map(|chunk| chunk.xz())
            .collect();
        for column in columns {
            map.request(column, &biomes.0, *blend);
        }
    }
    for load in chunk_loads.read() {
        if let ChunkLoadEvent::Loaded(chunk) = load {
            map.request(chunk.xz(), &biomes.0, *blend);
        }
    }

    let mut done = Vec::new();
    map.tasks
        .retain_mut(|(column, task)| match block_on(future::poll_once(task)) {
            Some(texels) => {
                done.push((*column, texels));
                false
            }
            None => true,
        });
    if done.is_empty() {
        return;
    }
    // Untracked: the render world copies the columns alone (`ClimateWrites`)
    if let Some(image) = images.get_mut_untracked(&materials.water_map) {
        let size = image.width() as i32;
        writes.water_map = materials.water_map.id();
        for (column, texels) in &done {
            // (none in a world whose water is not tinted, whose map has one texel)
            if !texels.water.is_empty() && size == CLIMATE_MAP_SIZE as i32 {
                write_column(image, *column, &texels.water);
                writes
                    .water_columns
                    .push(column_rows(*column, &texels.water, size));
            }
        }
    }
    let Some(image) = images.get_mut_untracked(&materials.climate_map) else {
        return;
    };
    let size = image.width() as i32;
    writes.map = materials.climate_map.id();
    for (column, texels) in done {
        write_column(image, column, &texels.climate);
        writes
            .columns
            .push(column_rows(column, &texels.climate, size));
        map.slots.insert(ClimateMap::slot(column), column);
    }
}

/// Whether any biome of the world tints its water.
fn tints_water(noises: &TerrainNoises) -> bool {
    let biomes = noises.biomes();
    biomes.defs().iter().any(|def| def.look.water.is_some())
}

/// Makes the water map as large as the climate map if `full`, of one texel else, emptied.
/// The materials of the chunks, which bind it, are prepared again when it changes size, to bind
/// the new texture.
fn resize_water_map(
    images: &mut Assets<Image>,
    materials: &MaterialResource,
    chunk_materials: Option<ResMut<Assets<ChunkMaterial>>>,
    full: bool,
) {
    let Some(mut image) = images.get_mut(&materials.water_map) else {
        return;
    };
    let size = if full { CLIMATE_MAP_SIZE } else { 1 };
    if image.width() == size {
        if let Some(data) = image.data.as_mut() {
            data.fill(0);
        }
        return;
    }
    *image = new_water_map(full);
    if let Some(mut chunk_materials) = chunk_materials {
        for handle in materials.chunk_materials.values() {
            if let Some(material) = chunk_materials.get_mut(handle) {
                material.into_inner();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::vanilla;

    fn texel_at(map: &Image, x: i32, z: i32) -> [u8; 4] {
        let size = CLIMATE_MAP_SIZE as i32;
        let (x, z) = (x.rem_euclid(size), z.rem_euclid(size));
        let start = ((z * size + x) * 4) as usize;
        map.data.as_ref().unwrap()[start..start + 4]
            .try_into()
            .unwrap()
    }

    /// Whether the texels `a` and `b` are the same, but for the rounding of their means: the
    /// sums of floats differ with their order.
    fn same_texel(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1)
    }

    /// The texel of the column `(x, z)` with `blend`, computed column by column.
    fn blended_texel(noises: &TerrainNoises, x: i32, z: i32, blend: BiomeBlend) -> [u8; 4] {
        let radius = blend.radius as i32;
        let mut sum = [0.0; 2];
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let place = colormap_place(def_at(noises, x + dx, z + dz));
                sum[0] += place[0];
                sum[1] += place[1];
            }
        }
        let count = f64::from(blend.side() * blend.side());
        let own = precipitation_kind(def_at(noises, x, z));
        place_texel([sum[0] / count, sum[1] / count], own)
    }

    /// The biome of the column `(x, z)`.
    fn def_at(noises: &TerrainNoises, x: i32, z: i32) -> &BiomeDef {
        noises.biomes().get(noises.column_shape(x, z).biome)
    }

    #[test]
    fn each_column_is_written_where_the_shader_reads_it_also_west_and_north_of_the_origin() {
        let noises = TerrainNoises::new(42);
        let mut map = new_climate_map();
        let columns = [IVec2::new(-1, -2), IVec2::new(3, 0)];
        let unblended = BiomeBlend { radius: 0 };
        fill_climate_map(&mut map, &noises, &columns, unblended);
        for (x, z) in [(-16, -32), (-1, -17), (-9, -20), (48, 0), (63, 15)] {
            let biome = def_at(&noises, x, z);
            let expected = place_texel(colormap_place(biome), precipitation_kind(biome));
            let texel = texel_at(&map, x, z);
            assert!(
                same_texel(texel, expected),
                "{x}, {z}: {texel:?}, {expected:?}"
            );
        }
        // A column of no chunk asked for is unknown
        assert_eq!(texel_at(&map, 20, 20)[3], 0);
    }

    #[test]
    fn what_falls_on_a_column_is_read_back_from_the_map() {
        let noises = TerrainNoises::new(42);
        let mut map = new_climate_map();
        fill_climate_map(
            &mut map,
            &noises,
            &[IVec2::new(-1, 0)],
            BiomeBlend { radius: 0 },
        );
        let biome = def_at(&noises, -5, 7);
        assert_eq!(
            precipitation_at(&map, -5, 7),
            Some(precipitation_kind(biome))
        );
        assert_eq!(precipitation_at(&map, 20, 20), None);
        for (kind, byte) in [
            (PrecipitationKind::Rain, 0),
            (PrecipitationKind::Snow, 1),
            (PrecipitationKind::None, 2),
        ] {
            assert_eq!(kind as u8, byte);
        }
    }

    #[test]
    fn a_column_takes_the_mean_of_the_square_around_it_across_chunk_borders() {
        let noises = TerrainNoises::new(42);
        // Across the border of a desert and the sea, then on the corners of a chunk
        let column = IVec2::new(723, 80).div_euclid(IVec2::splat(CHUNK_SIZE));
        for radius in [1, MAX_BIOME_BLEND] {
            let blend = BiomeBlend { radius };
            let mut map = new_climate_map();
            fill_climate_map(&mut map, &noises, &[column], blend);
            let origin = column * CHUNK_SIZE;
            for (dx, dz) in [(0, 0), (15, 0), (0, 15), (15, 15), (7, 9)] {
                let (x, z) = (origin.x + dx, origin.y + dz);
                let (texel, expected) = (texel_at(&map, x, z), blended_texel(&noises, x, z, blend));
                assert!(
                    same_texel(texel, expected),
                    "radius {radius}, {x}, {z}: {texel:?}, {expected:?}"
                );
            }
        }
    }

    #[test]
    fn the_blend_fades_the_colour_across_the_border_of_two_biomes() {
        let noises = TerrainNoises::new(42);
        let blend = BiomeBlend { radius: 3 };
        // Along x from a column, the first one of another biome
        // in a desert by the sea
        let (x, z) = (648, 80);
        let start = noises.column_shape(x, z).biome;
        let border = (x..x + 200)
            .find(|&x| noises.column_shape(x, z).biome != start)
            .expect("no border");
        let unblended = |x| {
            let biome = def_at(&noises, x, z);
            place_texel(colormap_place(biome), precipitation_kind(biome))
        };
        let blended = |x| blended_texel(&noises, x, z, blend);
        // Far from the border each biome keeps its colour; next to it, one between both
        assert_eq!(blended(border - 10), unblended(border - 10));
        assert_ne!(blended(border), unblended(border));
        assert_ne!(blended(border - 1), unblended(border - 1));
    }

    /// The climate map of `app`, once every column asked for is written. Fails the test after
    /// 10 s: its tasks share the async pool of the process with the other tests, which may keep
    /// them waiting for seconds.
    fn finished_map(app: &mut App) -> Image {
        let start = web_time::Instant::now();
        while start.elapsed() < web_time::Duration::from_secs(10) {
            app.update();
            if app.world().resource::<ClimateMap>().tasks.is_empty() {
                let handle = app
                    .world()
                    .resource::<MaterialResource>()
                    .climate_map
                    .clone();
                return app
                    .world()
                    .resource::<Assets<Image>>()
                    .get(&handle)
                    .unwrap()
                    .clone();
            }
            std::thread::sleep(web_time::Duration::from_millis(1));
        }
        panic!("the climate map is never done");
    }

    #[test]
    fn a_column_is_copied_row_by_row_at_its_corner_on_the_wrapped_map() {
        // the texel of the local column (x, z) tells it
        let texels: Vec<[u8; 4]> = (0..CHUNK_SIZE * CHUNK_SIZE)
            .map(|index| {
                [
                    (index / CHUNK_SIZE) as u8,
                    (index % CHUNK_SIZE) as u8,
                    7,
                    255,
                ]
            })
            .collect();
        let size = 3 * CHUNK_SIZE;
        let (corner, rows) = column_rows(IVec2::new(-1, 4), &texels, size);
        assert_eq!(corner, UVec2::new(2 * CHUNK_SIZE as u32, CHUNK_SIZE as u32));
        let at = |x: usize, z: usize| &rows[(z * CHUNK_SIZE as usize + x) * 4..][..4];
        assert_eq!(at(0, 0), [0, 0, 7, 255]);
        assert_eq!(at(3, 5), [3, 5, 7, 255]);
        assert_eq!(at(15, 1), [15, 1, 7, 255]);
        // as the map itself holds the column
        let mut map = Image::new_fill(
            Extent3d {
                width: size as u32,
                height: size as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0; 4],
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        );
        write_column(&mut map, IVec2::new(-1, 4), &texels);
        let data = map.data.unwrap();
        for z in 0..CHUNK_SIZE as usize {
            let start = ((corner.y as usize + z) * size as usize + corner.x as usize) * 4;
            let row = &rows[z * CHUNK_SIZE as usize * 4..][..CHUNK_SIZE as usize * 4];
            assert_eq!(&data[start..start + row.len()], row, "row {z}");
        }
    }

    #[test]
    fn the_columns_computed_are_sent_alone_not_the_whole_map() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .add_message::<ChunkLoadEvent>()
            .insert_resource(WorldBiomes(Arc::new(TerrainNoises::new(42))))
            .insert_resource(BiomeBlend { radius: 2 })
            .init_resource::<ClimateMap>()
            .init_resource::<ClimateWrites>()
            .init_resource::<ClientWorldMap>()
            .add_systems(Update, update_climate_map_system);
        let climate_map = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(new_climate_map());
        app.insert_resource(MaterialResource {
            climate_map: climate_map.clone(),
            ..default()
        });
        // the first frame clears the map of the new world: a change of the asset
        app.update();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<Image>>>()
            .clear();
        app.world_mut()
            .write_message(ChunkLoadEvent::Loaded(IVec3::new(2, 4, -3)));
        let mut sent = Vec::new();
        let start = web_time::Instant::now();
        while sent.is_empty() && start.elapsed() < web_time::Duration::from_secs(10) {
            app.update();
            sent = app.world().resource::<ClimateWrites>().columns.clone();
        }
        assert_eq!(sent.len(), 1, "the column, once computed");
        assert_eq!(
            app.world().resource::<ClimateWrites>().map,
            climate_map.id()
        );
        let modified = app
            .world_mut()
            .resource_mut::<Messages<AssetEvent<Image>>>()
            .drain()
            .filter(|event| event.is_modified(&climate_map))
            .count();
        assert_eq!(modified, 0, "the map's asset is left unchanged");
        // the copy on the CPU holds it, for the sounds of the rain
        let map = app
            .world()
            .resource::<Assets<Image>>()
            .get(&climate_map)
            .unwrap();
        assert!(precipitation_at(map, 2 * CHUNK_SIZE, -3 * CHUNK_SIZE).is_some());
        // sent once
        app.update();
        assert!(app.world().resource::<ClimateWrites>().columns.is_empty());
    }

    #[test]
    fn a_new_biome_blend_colours_the_columns_held_again() {
        let noises = TerrainNoises::new(42);
        // A column on the border of two biomes, and the chunk it is in
        let z = 80;
        let start = noises.column_shape(648, z).biome;
        let x = (648..848)
            .find(|&x| noises.column_shape(x, z).biome != start)
            .unwrap();
        let chunk = IVec3::new(x.div_euclid(CHUNK_SIZE), 4, z.div_euclid(CHUNK_SIZE));

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<ChunkLoadEvent>()
            .insert_resource(WorldBiomes(Arc::new(TerrainNoises::new(42))))
            .insert_resource(BiomeBlend { radius: 3 })
            .init_resource::<ClimateMap>()
            .init_resource::<ClimateWrites>()
            .init_resource::<ClientWorldMap>()
            .add_systems(Update, update_climate_map_system);
        let mut images = Assets::<Image>::default();
        let climate_map = images.add(new_climate_map());
        app.insert_resource(images)
            .insert_resource(MaterialResource {
                climate_map,
                ..default()
            });
        app.world_mut()
            .resource_mut::<ClientWorldMap>()
            .blocks
            .insert_chunk(chunk, shared::world::Chunk::new());

        let blended = blended_texel(&noises, x, z, BiomeBlend { radius: 3 });
        let texel = texel_at(&finished_map(&mut app), x, z);
        assert!(same_texel(texel, blended), "{texel:?}, {blended:?}");

        app.world_mut().resource_mut::<BiomeBlend>().radius = 0;
        let biome = def_at(&noises, x, z);
        let unblended = place_texel(colormap_place(biome), precipitation_kind(biome));
        assert!(!same_texel(unblended, blended));
        let texel = texel_at(&finished_map(&mut app), x, z);
        assert!(same_texel(texel, unblended), "{texel:?}, {unblended:?}");
    }

    #[test]
    fn the_biomes_of_a_new_world_empty_the_map_of_the_last_one_where_it_is() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<ChunkLoadEvent>()
            .insert_resource(WorldBiomes(Arc::new(TerrainNoises::new(42))))
            .insert_resource(BiomeBlend { radius: 3 })
            .init_resource::<ClimateMap>()
            .init_resource::<ClimateWrites>()
            .init_resource::<ClientWorldMap>()
            .add_systems(Update, update_climate_map_system);
        let mut map = new_climate_map();
        map.data.as_mut().unwrap().fill(7);
        let mut images = Assets::<Image>::default();
        let climate_map = images.add(map);
        app.insert_resource(images)
            .insert_resource(MaterialResource {
                climate_map: climate_map.clone(),
                ..default()
            });

        app.update();

        let images = app.world().resource::<Assets<Image>>();
        let map = images.get(&climate_map).expect("the same map, emptied");
        assert!(map.data.as_ref().unwrap().iter().all(|&byte| byte == 0));
        assert_eq!(map.size(), new_climate_map().size());
    }

    #[test]
    fn snow_falls_in_the_ice_plains_nothing_in_the_deserts_and_rain_elsewhere() {
        let biomes = shared::world::Biomes::classic();
        let kind = |id| precipitation_kind(biomes.get(id));
        for id in [vanilla::ICE_PLAIN, vanilla::ICE_SPIKES] {
            assert_eq!(kind(id), PrecipitationKind::Snow);
        }
        for id in [vanilla::DESERT, vanilla::SAVANNA] {
            assert_eq!(kind(id), PrecipitationKind::None);
        }
        for id in [
            vanilla::PLAINS,
            vanilla::FOREST,
            vanilla::FLOWER_PLAINS,
            vanilla::JUNGLE,
            vanilla::MEDIUM_MOUNTAIN,
            vanilla::HIGH_MOUNTAIN_GRASS,
            vanilla::SHALLOW_OCEAN,
            vanilla::OCEAN,
            vanilla::DEEP_OCEAN,
            vanilla::RIVER,
        ] {
            assert_eq!(kind(id), PrecipitationKind::Rain, "{id:?}");
        }
    }

    #[test]
    fn each_texel_tells_the_kind_of_its_own_column_unblended() {
        let noises = TerrainNoises::new(42);
        // Across the border of a desert, where nothing falls, and of a biome where rain does
        let z = 80;
        let border = (648i32..1048)
            .find(|&x| {
                let kind = |x| precipitation_kind(def_at(&noises, x, z));
                // both in the same chunk
                x.rem_euclid(CHUNK_SIZE) < CHUNK_SIZE - 1
                    && kind(x) == PrecipitationKind::None
                    && kind(x + 1) == PrecipitationKind::Rain
            })
            .expect("a desert next to rain");
        let column = IVec2::new(border.div_euclid(CHUNK_SIZE), z.div_euclid(CHUNK_SIZE));
        let mut map = new_climate_map();
        fill_climate_map(&mut map, &noises, &[column], BiomeBlend { radius: 7 });
        let origin = column * CHUNK_SIZE;
        for dx in 0..CHUNK_SIZE {
            let x = origin.x + dx;
            let kind = precipitation_kind(def_at(&noises, x, z));
            assert_eq!(texel_at(&map, x, z)[2], kind as u8, "{x}");
        }
    }

    /// The noises of seed 42 whose deserts tint their water.
    fn tinted_water_noises() -> TerrainNoises {
        let mut registry = vanilla::registry();
        registry.modify("rustcraft:desert", |def| {
            def.look.water = Some(shared::world::Tint::new([200, 120, 40], 0.8));
        });
        let biomes = Arc::new(registry.finish().unwrap());
        TerrainNoises::with(42, &shared::world::WorldGenSettings::default(), biomes)
    }

    #[test]
    fn the_tint_of_the_water_of_a_column_is_the_mean_of_the_square_around_it() {
        let noises = tinted_water_noises();
        // Across the border of a desert and the sea
        let column = IVec2::new(723, 80).div_euclid(IVec2::splat(CHUNK_SIZE));
        let blend = BiomeBlend { radius: 3 };
        let texels = column_texels(&noises, column, blend, true);
        let origin = column * CHUNK_SIZE;
        let mut tinted = 0;
        for (dx, dz) in [(0, 0), (15, 0), (0, 15), (15, 15), (7, 9)] {
            let (x, z) = (origin.x + dx, origin.y + dz);
            let mut sum = Vec4::ZERO;
            for ox in -3..=3 {
                for oz in -3..=3 {
                    sum += tint_sum(def_at(&noises, x + ox, z + oz).look.water);
                }
            }
            let expected = water_texel(sum / 49.);
            let texel = texels.water[(dx * CHUNK_SIZE + dz) as usize];
            assert!(
                same_texel(texel, expected),
                "{x}, {z}: {texel:?}, {expected:?}"
            );
            tinted += usize::from(texel[3] > 0);
        }
        assert!(tinted > 0, "no column by the desert is tinted");
    }

    #[test]
    fn a_world_whose_water_is_not_tinted_writes_no_water_map() {
        let settings = shared::world::WorldGenSettings::legacy();
        let noises = TerrainNoises::with(42, &settings, shared::world::Biomes::classic());
        assert!(!tints_water(&noises));
        let texels = column_texels(&noises, IVec2::new(45, 5), BiomeBlend::default(), false);
        assert!(texels.water.is_empty());
        assert!(tints_water(&tinted_water_noises()));
    }

    #[test]
    fn the_columns_drawn_at_once_never_share_a_texel() {
        let reach = MAX_CHUNK_RENDER_DISTANCE_RADIUS as i32;
        let slots: HashSet<IVec2> = (-reach..=reach)
            .flat_map(|x| (-reach..=reach).map(move |z| ClimateMap::slot(IVec2::new(x, z) + 1000)))
            .collect();
        assert_eq!(slots.len(), ((2 * reach + 1) * (2 * reach + 1)) as usize);
    }

    #[test]
    fn the_biome_blend_stays_within_its_bounds() {
        let mut blend = BiomeBlend::default();
        assert_eq!(blend.side(), 5);
        blend.set(50);
        assert_eq!(blend.radius, MAX_BIOME_BLEND);
        assert_eq!(blend.side(), 15);
        blend.set(0);
        assert_eq!(blend.side(), 1);
    }
}
