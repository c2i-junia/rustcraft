//! The light levels of the cells, from 0 to `MAX_LIGHT` as Minecraft's: the light of the sky,
//! which comes straight down from it, and the light of the blocks that give some, such as the
//! torch. Each spreads to the cells around through the blocks that let light through, a level
//! less a cell, so that a cave is dark but for its mouth.
//!
//! The chunks are cubes, loaded around the player in 3D, and whether a cell sees the sky
//! depends on the chunks above it, which may not be loaded. The light is worked out for the
//! chunks of a group as they are meshed, over a box one chunk larger on every side
//! (`LightVolume`): the light of a cell farther out never reaches them. The light of the sky
//! comes into the box through the loaded chunks above it, and where no chunk is loaded, the
//! terrain as generated says whether a cell is ground or air (`TerrainPrior`).
//!
//! A body of the sky, a sky islet (`shared::world::bodies`), casts no shadow: under its lowest
//! cell in a column, the sky shines again as if it were not there, so that its underside and the
//! ground under it are lit by the open sky around, as they would be by the light it scatters.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use bevy::math::{IVec2, IVec3, Vec3Swizzles};
use shared::world::{
    well_surface, BlockData, ChunkMap, SkyWell, TerrainNoises, HIGHEST_SURFACE, LOWEST_SURFACE,
};
use shared::CHUNK_SIZE;

/// The highest light level: that of the open sky.
pub const MAX_LIGHT: u8 = 15;

/// The opacity of a cell no light goes through.
const OPAQUE: u8 = u8::MAX;

/// The opacity of a cell holding `block`: see `BlockId::light_opacity`.
fn opacity(block: Option<&BlockData>) -> u8 {
    block.map_or(0, |block| block.id.light_opacity().unwrap_or(OPAQUE))
}

/// Whether no light of the sky goes through `chunk`: it is filled with one block that lets none
/// through.
pub(crate) fn stops_the_sky(chunk: &shared::world::Chunk) -> bool {
    chunk.uniform().is_some_and(|cell| opacity(cell) == OPAQUE)
}

fn emission(block: Option<&BlockData>) -> u8 {
    block.map_or(0, |block| block.id.light_emission().min(MAX_LIGHT))
}

/// The terrain surfaces the meshing guesses the chunks that are not loaded from, kept for the
/// world: what else lights its cells as the chunks are lit reads them (the dropped items).
#[derive(bevy::prelude::Resource, Default, Clone)]
pub(crate) struct WorldSurfaces(pub Option<Arc<TerrainSurfaces>>);

/// The surface of the terrain as the seed generates it, by chunk column, worked out once for
/// all the meshing tasks of a world: the noises cost about as much as the rest of the light.
/// Where the worldgen mods of the server lowered it, its sky wells give it.
pub(crate) struct TerrainSurfaces {
    pub noises: Arc<TerrainNoises>,
    pub wells: Arc<[SkyWell]>,
    /// The height of the surface of each column of a chunk column, by `x * CHUNK_SIZE + z`.
    columns: Mutex<HashMap<IVec2, Arc<ChunkSurface>>>,
}

type ChunkSurface = [i32; (CHUNK_SIZE * CHUNK_SIZE) as usize];

/// How many chunk columns `TerrainSurfaces` keeps before it starts again, about 8 MB.
const MAX_SURFACES: usize = 8192;

impl TerrainSurfaces {
    pub fn new(noises: Arc<TerrainNoises>, wells: Arc<[SkyWell]>) -> Arc<Self> {
        Arc::new(Self {
            noises,
            wells,
            columns: Mutex::default(),
        })
    }

    /// The surface the wells give the column `column`, if one changed it.
    fn in_well(&self, column: IVec2) -> Option<i32> {
        well_surface(&self.wells, column.x, column.y)
    }

    /// The column at `(x, z)` alone, as the globe of the vault paints it (`vault_look::globe`):
    /// its surface, as `of` gives it, its biome, and whether a sky well lowered it.
    pub fn column(&self, x: i32, z: i32) -> (i32, shared::world::BiomeId, bool) {
        let shape = self.noises.column_shape(x, z);
        match well_surface(&self.wells, x, z) {
            Some(height) => (height, shape.biome, true),
            None => (shape.height, shape.biome, false),
        }
    }

    /// The surface of the chunk column `chunk_column`.
    fn of(&self, chunk_column: IVec2) -> Arc<ChunkSurface> {
        if let Some(surface) = self.columns.lock().unwrap().get(&chunk_column) {
            return surface.clone();
        }
        // Worked out without the lock: another task may do the same meanwhile
        let first = chunk_column * CHUNK_SIZE;
        let surface: Arc<ChunkSurface> = Arc::new(std::array::from_fn(|at| {
            let (x, z) = (
                first.x + at as i32 / CHUNK_SIZE,
                first.y + at as i32 % CHUNK_SIZE,
            );
            well_surface(&self.wells, x, z).unwrap_or_else(|| self.noises.column_shape(x, z).height)
        }));
        let mut columns = self.columns.lock().unwrap();
        if columns.len() >= MAX_SURFACES {
            columns.clear();
        }
        columns.insert(chunk_column, surface.clone());
        surface
    }
}

/// Whether the cells of the chunks that are not loaded are ground or air: the terrain as the
/// seed generates it, without what the players changed. Without the surfaces, every such cell
/// is air.
pub(crate) struct TerrainPrior {
    surfaces: Option<Arc<TerrainSurfaces>>,
    /// The surfaces of the chunk columns asked for, kept to be read without the lock.
    read: HashMap<IVec2, Arc<ChunkSurface>>,
}

impl TerrainPrior {
    pub fn new(surfaces: Option<Arc<TerrainSurfaces>>) -> Self {
        Self {
            surfaces,
            read: HashMap::new(),
        }
    }

    /// Whether the cell at `pos` is under the surface of the generated terrain.
    fn is_ground(&mut self, pos: IVec3) -> bool {
        self.ground_cells(pos.xz(), pos.y, 1) == 1
    }

    /// How many of the `count` cells of the column `column` from the height `bottom` up are
    /// under the surface of the generated terrain: they are the lowest ones. The noises are
    /// only read when the cells reach between the lowest and the highest surface; a column in a
    /// sky well has the surface the well gives, which may be lower than the lowest.
    fn ground_cells(&mut self, column: IVec2, bottom: i32, count: i32) -> usize {
        let Some(surfaces) = &self.surfaces else {
            return 0;
        };
        let top = if bottom > HIGHEST_SURFACE {
            return 0;
        } else if let Some(top) = surfaces.in_well(column) {
            top.min(HIGHEST_SURFACE)
        } else if bottom + count - 1 <= LOWEST_SURFACE {
            LOWEST_SURFACE
        } else {
            let chunk_column = column.div_euclid(IVec2::splat(CHUNK_SIZE));
            let local = column.rem_euclid(IVec2::splat(CHUNK_SIZE));
            let surface = self
                .read
                .entry(chunk_column)
                .or_insert_with(|| surfaces.of(chunk_column));
            surface[(local.x * CHUNK_SIZE + local.y) as usize]
                .clamp(LOWEST_SURFACE, HIGHEST_SURFACE)
        };
        (top - bottom + 1).clamp(0, count) as usize
    }
}

/// The light of a box of cells, and what lets light through: the chunks of a group and one
/// chunk around them (`of_chunks`).
pub(crate) struct LightVolume {
    /// The cell at the lowest corner of the box.
    min: IVec3,
    size: IVec3,
    /// The box and a border one cell wide around it, by cell `(x * (size.z + 2) + z) * (size.y
    /// + 2) + y` from `min - 1`: the cells of a column follow one another, from the bottom up.
    /// No light goes through the border (`BORDER`): the cells next to a cell of the box are a
    /// stride away along each axis (`neighbours`), with no edge to look for.
    cells: Vec<Cell>,
}

/// A cell of a `LightVolume`: how much light it stops, and its light of the sky and of the
/// blocks, side by side, as the light spreads reading them together.
#[derive(Clone, Copy, Default)]
struct Cell {
    opacity: u8,
    sky: u8,
    block: u8,
}

/// A cell of the border around a `LightVolume`: no light goes through it.
const BORDER: Cell = Cell {
    opacity: OPAQUE,
    sky: 0,
    block: 0,
};

/// The light of a cell, as `LightVolume::light` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Light {
    pub sky: u8,
    pub block: u8,
}

/// The chunks around `chunks` whose blocks their light depends on: the box one chunk larger
/// than them on every side, and the loaded chunks above it, through which the sky shines.
pub(crate) fn chunks_lighting<'a>(
    blocks: &'a ChunkMap,
    chunks: &[IVec3],
) -> impl Iterator<Item = IVec3> + 'a {
    let bounds = chunk_bounds(chunks);
    bounds.into_iter().flat_map(move |(lowest, highest)| {
        (lowest.x..=highest.x).flat_map(move |x| {
            (lowest.z..=highest.z).flat_map(move |z| {
                let above = (highest.y + 1..)
                    .map(move |y| IVec3::new(x, y, z))
                    .take_while(|pos| blocks.is_chunk_loaded(*pos));
                (lowest.y..=highest.y)
                    .map(move |y| IVec3::new(x, y, z))
                    .chain(above)
            })
        })
    })
}

/// The lowest and the highest corners of the box of chunks around `chunks`, one chunk larger
/// on every side. `None` for no chunk.
fn chunk_bounds(chunks: &[IVec3]) -> Option<(IVec3, IVec3)> {
    let lowest = chunks.iter().copied().reduce(IVec3::min)?;
    let highest = chunks.iter().copied().reduce(IVec3::max)?;
    Some((lowest - IVec3::ONE, highest + IVec3::ONE))
}

/// The layers of chunks of the box from `lowest` to `highest` whose light the faces of the
/// chunks inside it read: from one under the lowest chunk that lets light through, to one
/// above the highest chunk inside that holds a block. The air above is lit by the sky as it
/// comes into the box, and the faces never read the light of the ground under it. `None` when
/// the chunks inside hold no block.
fn read_layers(blocks: &ChunkMap, (lowest, highest): (IVec3, IVec3)) -> Option<(i32, i32)> {
    let mut lowest_lit = highest.y;
    let mut highest_filled = None;
    for x in lowest.x..=highest.x {
        for z in lowest.z..=highest.z {
            for y in lowest.y..=highest.y {
                let pos = IVec3::new(x, y, z);
                let Some(chunk) = blocks.chunk(pos) else {
                    continue;
                };
                if y < lowest_lit && chunk.may_hold(|cell| opacity(cell) != OPAQUE) {
                    lowest_lit = y;
                }
                let inside = pos.cmpgt(lowest).all() && pos.cmplt(highest).all();
                if inside && highest_filled < Some(y) && chunk.may_hold(|cell| cell.is_some()) {
                    highest_filled = Some(y);
                }
            }
        }
    }
    let highest_filled = highest_filled?;
    Some((
        (lowest_lit - 1).max(lowest.y),
        (highest_filled + 1).min(highest.y),
    ))
}

impl LightVolume {
    /// The light of the cells of `chunks` and of the chunks around them, from the blocks of
    /// `blocks`, which holds them and the chunks above them (`chunks_lighting`). Only the
    /// layers of chunks whose light the faces read are lit (`read_layers`).
    pub fn of_chunks(blocks: &ChunkMap, chunks: &[IVec3], prior: &mut TerrainPrior) -> Self {
        let Some((lowest, highest)) = chunk_bounds(chunks) else {
            return Self::open_sky();
        };
        let Some((bottom, top)) = read_layers(blocks, (lowest, highest)) else {
            return Self::open_sky();
        };
        let (lowest, highest) = (lowest.with_y(bottom), highest.with_y(top.max(bottom)));
        let min = lowest * CHUNK_SIZE;
        let size = (highest - lowest + IVec3::ONE) * CHUNK_SIZE;
        let mut volume = Self::dark(min, size);
        let emitters = volume.fill(blocks, prior, (lowest, highest));
        volume.light_sky(blocks, prior, highest.y + 1);
        volume.light_blocks(emitters);
        volume
    }

    /// A box of no cell: every cell is outside, under the open sky, and lets light through.
    pub fn open_sky() -> Self {
        Self {
            min: IVec3::ZERO,
            size: IVec3::ZERO,
            cells: Vec::new(),
        }
    }

    /// A box of `size` cells from `min`, dark and letting light through, in its border.
    fn dark(min: IVec3, size: IVec3) -> Self {
        let padded = (size + IVec3::splat(2)).as_uvec3();
        let (width, depth, height) = (padded.x as usize, padded.z as usize, padded.y as usize);
        let mut cells = vec![Cell::default(); width * depth * height];
        for (at, column) in cells.chunks_exact_mut(height).enumerate() {
            let (x, z) = (at / depth, at % depth);
            if x == 0 || z == 0 || x + 1 == width || z + 1 == depth {
                column.fill(BORDER);
            } else {
                column[0] = BORDER;
                column[height - 1] = BORDER;
            }
        }
        Self { min, size, cells }
    }

    /// The steps from a cell to the next one along z and along x; along y, 1.
    fn strides(&self) -> (usize, usize) {
        let height = self.size.y as usize + 2;
        (height, height * (self.size.z as usize + 2))
    }

    /// The light of the coarse cells of the box from `min`, `size` wide, a cell `k` blocks wide
    /// (`lod`): that of the brightest of its blocks in `fine` that let light through. A cell lets
    /// light through as the block `block` gives for it.
    pub fn coarse(
        fine: &LightVolume,
        (min, size): (IVec3, IVec3),
        k: i32,
        block: impl Fn(IVec3) -> Option<BlockData>,
    ) -> Self {
        let mut volume = Self::dark(min, size);
        for x in 0..size.x {
            for z in 0..size.z {
                for y in 0..size.y {
                    let local = IVec3::new(x, y, z);
                    let index = volume.index(local);
                    let cell = min + local;
                    let cell_opacity = opacity(block(cell).as_ref());
                    let (mut sky, mut lit) = (0, 0);
                    for dx in 0..k {
                        for dy in 0..k {
                            for dz in 0..k {
                                let (light, opaque) = fine.cell(cell * k + IVec3::new(dx, dy, dz));
                                if !opaque {
                                    sky = sky.max(light.sky);
                                    lit = lit.max(light.block);
                                }
                            }
                        }
                    }
                    volume.cells[index] = Cell {
                        opacity: cell_opacity,
                        sky,
                        block: lit,
                    };
                }
            }
        }
        volume
    }

    /// The index of the cell at `local` from `min`, in the box or in its border.
    fn index(&self, local: IVec3) -> usize {
        let padded = local + IVec3::ONE;
        ((padded.x * (self.size.z + 2) + padded.z) * (self.size.y + 2) + padded.y) as usize
    }

    /// The index of the cell at `pos`, in the world, `None` outside the box.
    fn index_of(&self, pos: IVec3) -> Option<usize> {
        let local = pos - self.min;
        (local.cmpge(IVec3::ZERO).all() && local.cmplt(self.size).all()).then(|| self.index(local))
    }

    /// The light of the cell at `pos`, in the world: that of the open sky outside the box, but
    /// none under it, in the ground.
    pub fn light(&self, pos: IVec3) -> Light {
        match self.index_of(pos) {
            Some(index) => Light {
                sky: self.cells[index].sky,
                block: self.cells[index].block,
            },
            None if self.size.y > 0 && pos.y < self.min.y => Light { sky: 0, block: 0 },
            None => Light {
                sky: MAX_LIGHT,
                block: 0,
            },
        }
    }

    /// The light of the cell at `pos` as `light` gives it, and whether it is opaque as
    /// `is_opaque` says: both read at once.
    pub fn cell(&self, pos: IVec3) -> (Light, bool) {
        match self.index_of(pos) {
            Some(index) => {
                let cell = self.cells[index];
                (
                    Light {
                        sky: cell.sky,
                        block: cell.block,
                    },
                    cell.opacity == OPAQUE,
                )
            }
            None => (self.light(pos), false),
        }
    }

    /// Whether no light goes through the cell at `pos`, in the world: none outside the box.
    pub fn is_opaque(&self, pos: IVec3) -> bool {
        self.index_of(pos)
            .is_some_and(|index| self.cells[index].opacity == OPAQUE)
    }

    /// Writes the opacity of each cell of the chunks from `lowest` to `highest`, from their
    /// blocks or, for those that are not loaded, from `prior`. Returns the cells that give
    /// light, with their light.
    fn fill(
        &mut self,
        blocks: &ChunkMap,
        prior: &mut TerrainPrior,
        (lowest, highest): (IVec3, IVec3),
    ) -> Vec<(usize, u8)> {
        let side = CHUNK_SIZE as usize;
        let mut emitters = Vec::new();
        for x in lowest.x..=highest.x {
            for y in lowest.y..=highest.y {
                for z in lowest.z..=highest.z {
                    let chunk_pos = IVec3::new(x, y, z);
                    let corner = chunk_pos * CHUNK_SIZE - self.min;
                    let Some(chunk) = blocks.chunk(chunk_pos) else {
                        // The cells of a column of the chunk follow one another, from the
                        // bottom up, and the ground is at the bottom
                        let first = chunk_pos * CHUNK_SIZE;
                        for x in 0..CHUNK_SIZE {
                            for z in 0..CHUNK_SIZE {
                                let column = first.xz() + IVec2::new(x, z);
                                let ground = prior.ground_cells(column, first.y, CHUNK_SIZE);
                                let start = self.index(corner + IVec3::new(x, 0, z));
                                for cell in &mut self.cells[start..start + ground] {
                                    cell.opacity = OPAQUE;
                                }
                            }
                        }
                        continue;
                    };
                    if let Some(cell) = chunk.uniform() {
                        let (cell_opacity, level) = (opacity(cell), emission(cell));
                        if cell_opacity != 0 || level != 0 {
                            for x in 0..CHUNK_SIZE {
                                for z in 0..CHUNK_SIZE {
                                    let start = self.index(corner + IVec3::new(x, 0, z));
                                    for cell in &mut self.cells[start..start + side] {
                                        cell.opacity = cell_opacity;
                                    }
                                    if level > 0 {
                                        emitters.extend((start..start + side).map(|i| (i, level)));
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    // By `(x * side + y) * side + z` in the chunk, by column in the box
                    let opacities = chunk.map_cells(opacity);
                    let emissions = chunk
                        .may_hold(|cell| emission(cell) > 0)
                        .then(|| chunk.map_cells(emission));
                    for x in 0..side {
                        for z in 0..side {
                            let local = IVec3::new(x as i32, 0, z as i32);
                            let start = self.index(corner + local);
                            for y in 0..side {
                                let at = (x * side + y) * side + z;
                                self.cells[start + y].opacity = opacities[at];
                                if let Some(level) = emissions.as_ref().map(|e| e[at]) {
                                    if level > 0 {
                                        emitters.push((start + y, level));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        emitters
    }

    /// Lights the cells from the sky: straight down from the light that comes into the box
    /// from above, then spread to the sides.
    fn light_sky(&mut self, blocks: &ChunkMap, prior: &mut TerrainPrior, above: i32) {
        let height = self.size.y as usize;
        let columns = IVec2::new(self.size.x, self.size.z);
        let shadows = BodyShadows::of(blocks, self.min.xz(), self.min.xz() + columns - 1);
        // For each column, the lowest cell from which every cell up is fully lit
        let mut full_from = vec![height; (columns.x * columns.y) as usize];
        let chunk_columns = columns / CHUNK_SIZE;
        for chunk_x in 0..chunk_columns.x {
            for chunk_z in 0..chunk_columns.y {
                let first = self.min.xz() / CHUNK_SIZE + IVec2::new(chunk_x, chunk_z);
                let entering = sky_from_above(blocks, prior, first, above);
                for (at, level) in entering.into_iter().enumerate() {
                    let local = IVec2::new(
                        chunk_x * CHUNK_SIZE + at as i32 / CHUNK_SIZE,
                        chunk_z * CHUNK_SIZE + at as i32 % CHUNK_SIZE,
                    );
                    let column = (local.x * columns.y + local.y) as usize;
                    let start = self.index(IVec3::new(local.x, 0, local.y));
                    let mut level = level;
                    let mut full = level == MAX_LIGHT;
                    let lowest = shadows.lowest(self.min.xz() + local);
                    for y in (0..height).rev() {
                        if lowest == Some(self.min.y + y as i32 + 1) {
                            level = MAX_LIGHT;
                        }
                        let cell = &mut self.cells[start + y];
                        level = match cell.opacity {
                            OPAQUE => 0,
                            cell_opacity => level.saturating_sub(cell_opacity),
                        };
                        cell.sky = level;
                        full &= level == MAX_LIGHT;
                        if full {
                            full_from[column] = y;
                        }
                    }
                }
            }
        }

        // Above the Void, the sky is on every side: the light only rises, and what is fully
        // lit from above still has nothing to give
        if let Some(vault) = blocks.vault() {
            self.light_from_every_side(vault.void_bottom);
        }

        // A cell spreads light if a cell next to it would take more: the cells of a column
        // above the fully lit ones of its own and of its neighbours have nothing to give
        let mut buckets = vec![Vec::new(); MAX_LIGHT as usize + 1];
        let strides = self.strides();
        for x in 0..columns.x {
            for z in 0..columns.y {
                let column = |x: i32, z: i32| full_from[(x * columns.y + z) as usize];
                let mut highest = column(x, z);
                for (nx, nz) in [(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)] {
                    if (0..columns.x).contains(&nx) && (0..columns.y).contains(&nz) {
                        highest = highest.max(column(nx, nz));
                    }
                }
                let start = self.index(IVec3::new(x, 0, z));
                for index in start..=start + highest.min(height - 1) {
                    let level = self.cells[index].sky;
                    if level > 1
                        && neighbours(index, strides)
                            .iter()
                            .any(|&next| takes_more::<true>(&self.cells[next], level))
                    {
                        buckets[level as usize].push(index as u32);
                    }
                }
            }
        }
        spread::<true>(&mut self.cells, strides, buckets);
    }

    /// From the height `void` up, lights the cells from the sky on every side, as from above
    /// (`docs/rfcs/space-rising.md`, the light of the Void): along each axis, from out of the
    /// box, the open sky's light goes in straight, less what each cell stops, so that a rock
    /// floating over another casts no dark column onto it and the sides and the underside of a
    /// body are lit. A cave, closed along every axis, stays dark. The lines along x and z go a
    /// plane of cells after the other, in the order the cells lie.
    fn light_from_every_side(&mut self, void: i32) {
        let height = self.size.y.max(0) as usize;
        let first = (void - self.min.y).clamp(0, self.size.y.max(0)) as usize;
        if first >= height {
            return;
        }
        let (width, depth) = (self.size.x as usize, self.size.z as usize);
        let column = |x: usize, z: usize| IVec3::new(x as i32, 0, z as i32);
        let through = |level: u8, cell: &mut Cell| {
            let level = match cell.opacity {
                OPAQUE => 0,
                cell_opacity => level.saturating_sub(cell_opacity),
            };
            cell.sky = cell.sky.max(level);
            level
        };
        // Up each column, from under the box
        for x in 0..width {
            for z in 0..depth {
                let start = self.index(column(x, z));
                let mut level = MAX_LIGHT;
                for cell in &mut self.cells[start + first..start + height] {
                    level = through(level, cell);
                    if level == 0 {
                        break;
                    }
                }
            }
        }
        // Along z, both ways, a line of levels by height
        let mut line = vec![MAX_LIGHT; height];
        for x in 0..width {
            for forward in [true, false] {
                line.fill(MAX_LIGHT);
                for step in 0..depth {
                    let z = if forward { step } else { depth - 1 - step };
                    let start = self.index(column(x, z));
                    for y in first..height {
                        line[y] = through(line[y], &mut self.cells[start + y]);
                    }
                }
            }
        }
        // Along x, both ways, a plane of levels by column and height
        let mut plane = vec![MAX_LIGHT; depth * height];
        for forward in [true, false] {
            plane.fill(MAX_LIGHT);
            for step in 0..width {
                let x = if forward { step } else { width - 1 - step };
                for z in 0..depth {
                    let start = self.index(column(x, z));
                    for y in first..height {
                        let level = &mut plane[z * height + y];
                        *level = through(*level, &mut self.cells[start + y]);
                    }
                }
            }
        }
    }

    /// Lights the cells from the blocks that give light, `emitters`.
    fn light_blocks(&mut self, emitters: Vec<(usize, u8)>) {
        if emitters.is_empty() {
            return;
        }
        let mut buckets = vec![Vec::new(); MAX_LIGHT as usize + 1];
        for (index, level) in emitters {
            let cell = &mut self.cells[index];
            if level > cell.block {
                cell.block = level;
                buckets[level as usize].push(index as u32);
            }
        }
        let strides = self.strides();
        spread::<false>(&mut self.cells, strides, buckets);
    }
}

/// The light of `cell` that spreads: of the sky, or of the blocks.
#[inline]
fn level_of<const SKY: bool>(cell: &Cell) -> u8 {
    if SKY {
        cell.sky
    } else {
        cell.block
    }
}

#[inline]
fn level_mut<const SKY: bool>(cell: &mut Cell) -> &mut u8 {
    if SKY {
        &mut cell.sky
    } else {
        &mut cell.block
    }
}

/// Whether the cell `next` would take more light (`level_of`) from a cell next to it at
/// `level`: never one of the border.
#[inline]
fn takes_more<const SKY: bool>(next: &Cell, level: u8) -> bool {
    next.opacity != OPAQUE && level.saturating_sub(next.opacity.max(1)) > level_of::<SKY>(next)
}

/// Spreads the light (`level_of`) of `cells` from the cells of `buckets`, each in the bucket of
/// its level: the brightest first, so that each cell is lit once. `strides` are those of the
/// box (`LightVolume::strides`).
fn spread<const SKY: bool>(
    cells: &mut [Cell],
    strides: (usize, usize),
    mut buckets: Vec<Vec<u32>>,
) {
    for level in (2..=MAX_LIGHT).rev() {
        while let Some(index) = buckets[level as usize].pop() {
            let index = index as usize;
            // Lit brighter since it was put in
            if level_of::<SKY>(&cells[index]) != level {
                continue;
            }
            for next in neighbours(index, strides) {
                let cell = &mut cells[next];
                if takes_more::<SKY>(cell, level) {
                    let next_level = level - cell.opacity.max(1);
                    *level_mut::<SKY>(cell) = next_level;
                    buckets[next_level as usize].push(next as u32);
                }
            }
        }
    }
}

/// The indices of the cells next to the cell of the box at `index`, below and above it, then
/// along z and along x, by the `strides` of the box: in the box or in its border.
#[inline]
fn neighbours(index: usize, (along_z, along_x): (usize, usize)) -> [usize; 6] {
    [
        index - 1,
        index + 1,
        index - along_z,
        index + along_z,
        index - along_x,
        index + along_x,
    ]
}

/// The light of the sky that comes down into the chunk below `(column.x, above, column.y)`,
/// by column `x * CHUNK_SIZE + z`: through the loaded chunks from there up, and from above
/// them the open sky, unless `prior` says the cell above is ground.
fn sky_from_above(
    blocks: &ChunkMap,
    prior: &mut TerrainPrior,
    column: IVec2,
    above: i32,
) -> [u8; (CHUNK_SIZE * CHUNK_SIZE) as usize] {
    let chunk_at = |y: i32| blocks.chunk(IVec3::new(column.x, y, column.y));
    let loaded: Vec<_> = (above..).map_while(chunk_at).collect();
    let top = (above + loaded.len() as i32) * CHUNK_SIZE;
    let side = CHUNK_SIZE as usize;
    let first = column * CHUNK_SIZE;
    let shadows = BodyShadows::of(blocks, first, first + CHUNK_SIZE - 1);
    // the lowest cell of a body in each column, if one lies in the loaded chunks
    let lowest: [Option<i32>; (CHUNK_SIZE * CHUNK_SIZE) as usize] = std::array::from_fn(|at| {
        shadows.lowest(first + IVec2::new((at / side) as i32, (at % side) as i32))
    });
    let mut levels: [u8; (CHUNK_SIZE * CHUNK_SIZE) as usize] = std::array::from_fn(|at| {
        let cell = IVec3::new(
            column.x * CHUNK_SIZE + (at / side) as i32,
            top,
            column.y * CHUNK_SIZE + (at % side) as i32,
        );
        if prior.is_ground(cell) {
            0
        } else {
            MAX_LIGHT
        }
    });
    for (index, chunk) in loaded.iter().enumerate().rev() {
        let bottom = (above + index as i32) * CHUNK_SIZE;
        // a body's lowest cell under it lets the sky in again
        let shadowed = |range: std::ops::Range<i32>| {
            lowest.iter().any(|y| y.is_some_and(|y| range.contains(&y)))
        };
        if levels.iter().all(|level| *level == 0)
            && !shadowed(above * CHUNK_SIZE..bottom + side as i32)
        {
            break;
        }
        if let Some(cell) = chunk
            .uniform()
            .filter(|_| !shadowed(bottom..bottom + side as i32))
        {
            match opacity(cell) {
                OPAQUE => levels.fill(0),
                cell_opacity => {
                    for level in levels.iter_mut() {
                        *level =
                            level.saturating_sub(cell_opacity.saturating_mul(CHUNK_SIZE as u8));
                    }
                }
            }
            continue;
        }
        let opacities = chunk.map_cells(opacity);
        for (at, level) in levels.iter_mut().enumerate() {
            let (x, z) = (at / side, at % side);
            for y in (0..side).rev() {
                *level = match opacities[(x * side + y) * side + z] {
                    OPAQUE => 0,
                    cell_opacity => level.saturating_sub(cell_opacity),
                };
                if lowest[at] == Some(bottom + y as i32) {
                    *level = MAX_LIGHT;
                }
            }
        }
    }
    levels
}

/// The bodies over a box of columns, whose lowest cells the light of the sky passes: none for
/// almost every box, which then looks up nothing more.
struct BodyShadows(Vec<shared::world::Body>);

impl BodyShadows {
    /// Those over the columns from `min` to `max`, both included.
    fn of(blocks: &ChunkMap, min: IVec2, max: IVec2) -> Self {
        Self(blocks.bodies().near(min, max))
    }

    /// The lowest cell of a body in the column `column`, if one has a cell there.
    fn lowest(&self, column: IVec2) -> Option<i32> {
        self.0
            .iter()
            .filter_map(|body| body.lowest_cell(column.x, column.y))
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{BlockDirection, BlockId, Chunk};

    fn block(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    #[test]
    fn the_ground_of_the_prior_is_the_bottom_of_a_column_up_to_the_surface() {
        let noises = Arc::new(TerrainNoises::new(42));
        let surface = noises.column_shape(5, 9).height;
        let mut prior = TerrainPrior::new(Some(TerrainSurfaces::new(noises, Arc::from([]))));
        let column = IVec2::new(5, 9);
        for bottom in [surface - 20, surface - 3, surface, surface + 1] {
            let ground = prior.ground_cells(column, bottom, CHUNK_SIZE);
            let expected = (0..CHUNK_SIZE)
                .take_while(|dy| prior.is_ground(IVec3::new(5, bottom + dy, 9)))
                .count();
            assert_eq!(ground, expected, "from {bottom}");
            assert_eq!(ground, (surface - bottom + 1).clamp(0, CHUNK_SIZE) as usize);
        }
        assert_eq!(prior.ground_cells(column, LOWEST_SURFACE - 40, 16), 16);
        assert_eq!(prior.ground_cells(column, HIGHEST_SURFACE + 1, 16), 0);
        assert_eq!(TerrainPrior::new(None).ground_cells(column, -100, 16), 0);
    }

    /// A world of the chunks from (-1, -1, -1) to (1, 1, 1), all air but for `blocks`.
    fn world(blocks: &[(IVec3, BlockId)]) -> ChunkMap {
        let mut world = ChunkMap::default();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    world.insert_chunk(IVec3::new(x, y, z), Chunk::new());
                }
            }
        }
        for (pos, id) in blocks {
            world.set_block(*pos, block(*id));
        }
        world
    }

    /// The light of the chunk at the origin and of those around it, in `world`.
    fn light_of(world: &ChunkMap) -> LightVolume {
        LightVolume::of_chunks(world, &[IVec3::ZERO], &mut TerrainPrior::new(None))
    }

    /// A floor of stone at y = 0 across the chunks from -1 to 1.
    fn floor() -> Vec<(IVec3, BlockId)> {
        let mut blocks = Vec::new();
        for x in -16..32 {
            for z in -16..32 {
                blocks.push((IVec3::new(x, 0, z), BlockId::Stone));
            }
        }
        blocks
    }

    /// A box of stone from 2 to 10 on each axis, hollow from 3 to 9.
    fn hollow_box() -> Vec<(IVec3, BlockId)> {
        let mut blocks = Vec::new();
        for x in 2..=10 {
            for y in 2..=10 {
                for z in 2..=10 {
                    let inside = [x, y, z].iter().all(|c| (3..=9).contains(c));
                    if !inside {
                        blocks.push((IVec3::new(x, y, z), BlockId::Stone));
                    }
                }
            }
        }
        blocks
    }

    #[test]
    fn a_body_of_the_sky_casts_no_shadow_under_it() {
        // a rounded cube of stone over the floor, in the box lit and in a chunk above it
        for centre in [IVec3::new(8, 23, 8), IVec3::new(8, 39, 8)] {
            let body = shared::world::Body {
                centre,
                half: 6.0,
                strength: 0.5,
                round: false,
            };
            let mut blocks = floor();
            let (low, high) = body.cell_bounds();
            for x in low.x..=high.x {
                for y in low.y..=high.y {
                    for z in low.z..=high.z {
                        if body.holds_cell(IVec3::new(x, y, z)) {
                            blocks.push((IVec3::new(x, y, z), BlockId::Stone));
                        }
                    }
                }
            }
            let mut shadowed = world(&blocks);
            for x in -1..=1 {
                for z in -1..=1 {
                    shadowed.insert_chunk(IVec3::new(x, 2, z), Chunk::new());
                }
            }
            for (pos, id) in blocks.iter().filter(|(pos, _)| pos.y >= 32) {
                shadowed.set_block(*pos, block(*id));
            }
            let under = IVec3::new(centre.x, 1, centre.z);
            let underside = centre.with_y(body.lowest_cell(centre.x, centre.z).unwrap() - 1);
            // as any block, it shades what is under it
            let plain = light_of(&shadowed);
            assert!(plain.light(under).sky < MAX_LIGHT, "{centre}");
            // as a body, the sky comes in under it again
            let mut lit = shadowed.clone();
            lit.set_bodies(shared::world::Bodies::new(vec![body]));
            let light = light_of(&lit);
            assert_eq!(light.light(under).sky, MAX_LIGHT, "{centre}");
            if underside.y < 32 {
                assert_eq!(light.light(underside).sky, MAX_LIGHT, "{centre}");
                // and its inside stays dark
                assert_eq!(light.light(centre + IVec3::X).sky, 0, "{centre}");
            }
        }
    }

    #[test]
    fn in_the_void_a_cell_open_along_a_side_takes_the_whole_sky_and_a_cave_stays_dark() {
        let under_the_floor = IVec3::new(5, -1, 5);
        let in_the_cave = IVec3::new(6, 6, 6);
        let mut blocks = floor();
        blocks.extend(hollow_box());
        let mut world = world(&blocks);
        // under the Void, as before: the floor shades what is under it, the cave is dark
        for vault in [None, shared::world::Vault::new(100, 200)] {
            world.set_vault(vault);
            let light = light_of(&world);
            assert_eq!(light.light(under_the_floor).sky, 0, "{vault:?}");
            assert_eq!(light.light(in_the_cave).sky, 0, "{vault:?}");
        }
        // in the Void, open sideways under the floor: the whole sky; in the cave, none
        world.set_vault(shared::world::Vault::new(-300, -100));
        let light = light_of(&world);
        assert_eq!(light.light(under_the_floor).sky, MAX_LIGHT);
        assert_eq!(light.light(IVec3::new(20, -12, -9)).sky, MAX_LIGHT);
        assert_eq!(light.light(in_the_cave).sky, 0);
        assert_eq!(light.light(IVec3::new(5, 0, 5)).sky, 0, "the floor itself");
    }

    #[test]
    fn the_sky_lights_the_air_and_not_the_ground() {
        let light = light_of(&world(&floor()));
        assert_eq!(light.light(IVec3::new(5, 1, 5)).sky, MAX_LIGHT);
        assert_eq!(light.light(IVec3::new(5, 0, 5)).sky, 0);
        // Below the floor, the light comes round from the edges of the box, far away
        assert_eq!(light.light(IVec3::new(5, -1, 5)).sky, 0);
        assert!(light.is_opaque(IVec3::new(5, 0, 5)));
        assert!(!light.is_opaque(IVec3::new(5, 1, 5)));
    }

    #[test]
    fn a_closed_cave_is_dark_and_an_opened_one_darkens_away_from_its_mouth() {
        let light = light_of(&world(&hollow_box()));
        for y in 3..=9 {
            assert_eq!(light.light(IVec3::new(6, y, 6)).sky, 0, "{y}");
        }

        // A hole in the roof: straight below it the sky shines, and it fades to the sides
        let mut blocks = hollow_box();
        blocks.retain(|(pos, _)| *pos != IVec3::new(6, 10, 6));
        let light = light_of(&world(&blocks));
        assert_eq!(light.light(IVec3::new(6, 3, 6)).sky, MAX_LIGHT);
        assert_eq!(light.light(IVec3::new(7, 3, 6)).sky, MAX_LIGHT - 1);
        assert_eq!(light.light(IVec3::new(9, 3, 9)).sky, MAX_LIGHT - 6);
    }

    #[test]
    fn the_light_goes_round_walls_a_level_less_a_cell() {
        // A wall along x = 8 up to the top of the box, with a gap at z = 0 above the floor
        let mut blocks = floor();
        for y in -16..32 {
            for z in -16..32 {
                if z != 0 || y > 3 {
                    blocks.push((IVec3::new(8, y, z), BlockId::Stone));
                }
            }
        }
        // A roof over x >= 8, so that the sky reaches it through the gap only
        for x in 9..32 {
            for z in -16..32 {
                blocks.push((IVec3::new(x, 20, z), BlockId::Stone));
            }
        }
        let light = light_of(&world(&blocks));
        assert_eq!(light.light(IVec3::new(8, 1, 0)).sky, MAX_LIGHT - 1);
        assert_eq!(light.light(IVec3::new(9, 1, 0)).sky, MAX_LIGHT - 2);
        assert_eq!(light.light(IVec3::new(9, 1, 3)).sky, MAX_LIGHT - 5);
    }

    #[test]
    fn leaves_and_water_dim_the_sky_and_glass_does_not() {
        let mut blocks = floor();
        for y in 5..8 {
            blocks.push((IVec3::new(2, y, 2), BlockId::Glass));
            blocks.push((IVec3::new(6, y, 6), BlockId::Water));
        }
        let light = light_of(&world(&blocks));
        assert_eq!(light.light(IVec3::new(2, 4, 2)).sky, MAX_LIGHT);
        // Three cells of water take three levels away, but the air around lights them from the
        // sides
        assert_eq!(light.light(IVec3::new(6, 5, 6)).sky, MAX_LIGHT - 1);

        // Under a sea, the deeper the darker
        let mut blocks = floor();
        for x in -16..32 {
            for y in 1..10 {
                for z in -16..32 {
                    blocks.push((IVec3::new(x, y, z), BlockId::Water));
                }
            }
        }
        let light = light_of(&world(&blocks));
        assert_eq!(light.light(IVec3::new(5, 9, 5)).sky, MAX_LIGHT - 1);
        assert_eq!(light.light(IVec3::new(5, 1, 5)).sky, MAX_LIGHT - 9);
    }

    #[test]
    fn only_the_layers_the_faces_read_are_lit_and_under_them_is_dark() {
        // Solid ground up to y = 3, under three layers of air
        let mut world = ChunkMap::default();
        for x in -1..=1 {
            for z in -1..=1 {
                world.insert_chunk(IVec3::new(x, -2, z), Chunk::filled(block(BlockId::Stone)));
                world.insert_chunk(IVec3::new(x, -1, z), Chunk::filled(block(BlockId::Stone)));
                for y in 0..=2 {
                    world.insert_chunk(IVec3::new(x, y, z), Chunk::new());
                }
            }
        }
        for x in -16..32 {
            for z in -16..32 {
                for y in 0..=3 {
                    world.set_block(IVec3::new(x, y, z), block(BlockId::Stone));
                }
            }
        }
        let column = [-1, 0, 1].map(|y| IVec3::new(0, y, 0));
        assert_eq!(
            read_layers(&world, chunk_bounds(&column).unwrap()),
            Some((-1, 1))
        );
        let light = LightVolume::of_chunks(&world, &column, &mut TerrainPrior::new(None));
        // The air over the ground is lit, the ground under the box dark
        assert_eq!(light.light(IVec3::new(8, 4, 8)).sky, MAX_LIGHT);
        assert_eq!(light.light(IVec3::new(8, 30, 8)).sky, MAX_LIGHT);
        assert_eq!(light.light(IVec3::new(8, -20, 8)).sky, 0);
        assert!(light.is_opaque(IVec3::new(8, -10, 8)));
        // Chunks of air only have no faces: nothing to light
        assert_eq!(
            read_layers(&world, chunk_bounds(&[IVec3::new(0, 1, 0)]).unwrap()),
            None
        );
    }

    #[test]
    fn the_sky_comes_down_through_the_loaded_chunks_above_the_box() {
        // A block in a corner, so that the chunk has faces to light
        let mut world = world(&[(IVec3::ZERO, BlockId::Stone)]);
        // A roof two chunks up, above the box of the chunk at the origin
        let mut roof = Chunk::new();
        for x in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                roof.set(IVec3::new(x, 8, z), block(BlockId::Stone));
            }
        }
        world.insert_chunk(IVec3::new(0, 2, 0), roof);
        let light = light_of(&world);
        // Lit from the open chunks around, the nearest 8 cells away
        assert_eq!(light.light(IVec3::new(8, 8, 8)).sky, MAX_LIGHT - 8);
        assert_eq!(light.light(IVec3::new(-8, 8, 8)).sky, MAX_LIGHT);
    }

    #[test]
    fn a_cell_under_the_generated_ground_is_dark_until_its_chunks_come() {
        let noises = Arc::new(TerrainNoises::new(42));
        let surface = noises.column_shape(8, 8).height;
        // Air chunks with nothing loaded above, deep under the surface
        let deep = IVec3::new(0, (surface - 5 * CHUNK_SIZE).div_euclid(CHUNK_SIZE), 0);
        let mut world = ChunkMap::default();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    world.insert_chunk(deep + IVec3::new(x, y, z), Chunk::new());
                }
            }
        }
        // A block in a corner, so that the chunk has faces to light
        world.set_block(deep * CHUNK_SIZE, block(BlockId::Stone));
        let inside = deep * CHUNK_SIZE + IVec3::splat(8);
        let mut prior = TerrainPrior::new(Some(TerrainSurfaces::new(noises, Arc::from([]))));
        let light = LightVolume::of_chunks(&world, &[deep], &mut prior);
        assert_eq!(light.light(inside).sky, 0);
        // Without the noises, what is not loaded is air
        let light = LightVolume::of_chunks(&world, &[deep], &mut TerrainPrior::new(None));
        assert_eq!(light.light(inside).sky, MAX_LIGHT);
    }

    #[test]
    fn air_loaded_over_the_highest_surface_lights_the_chunks_under_it_the_same() {
        let noises = Arc::new(TerrainNoises::new(42));
        let surfaces = TerrainSurfaces::new(noises, Arc::from([]));
        // Air chunks just over the highest surface, with a block in a corner to have faces
        let high = IVec3::new(0, HIGHEST_SURFACE.div_euclid(CHUNK_SIZE) + 2, 0);
        let mut world = ChunkMap::default();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    world.insert_chunk(high + IVec3::new(x, y, z), Chunk::new());
                }
            }
        }
        world.set_block(high * CHUNK_SIZE, block(BlockId::Stone));
        let lit = |world: &ChunkMap| {
            let mut prior = TerrainPrior::new(Some(surfaces.clone()));
            let volume = LightVolume::of_chunks(world, &[high], &mut prior);
            volume
                .cells
                .iter()
                .map(|cell| cell.sky)
                .collect::<Vec<u8>>()
        };
        let without = lit(&world);
        // The layer over the box comes, all air
        for x in -1..=1 {
            for z in -1..=1 {
                world.insert_chunk(high + IVec3::new(x, 2, z), Chunk::new());
            }
        }
        assert_eq!(lit(&world), without);
    }

    #[test]
    fn a_sky_well_opens_the_prior_down_to_its_surface() {
        let noises = Arc::new(TerrainNoises::new(42));
        let well = SkyWell {
            zones: Vec::new(),
            min: IVec2::ZERO,
            size: IVec2::new(2, 2),
            surfaces: vec![-256; 4],
            veil: None,
        };
        let surfaces = TerrainSurfaces::new(noises, Arc::from(vec![well]));
        let mut prior = TerrainPrior::new(Some(surfaces.clone()));
        assert_eq!(prior.ground_cells(IVec2::new(3, 3), -112, 16), 0);
        // y -260..=-256
        assert_eq!(prior.ground_cells(IVec2::new(3, 3), -260, 16), 5);
        assert_eq!(prior.ground_cells(IVec2::new(16, 3), -112, 16), 16);

        // A chunk of air loaded alone, a block in its corner so that it has faces to light
        let lit = |chunk: IVec3, prior: &mut TerrainPrior| {
            let mut world = ChunkMap::default();
            world.insert_chunk(chunk, Chunk::new());
            world.set_block(chunk * CHUNK_SIZE, block(BlockId::Stone));
            LightVolume::of_chunks(&world, &[chunk], prior)
        };
        let in_well = IVec3::new(0, -7, 0);
        let light = lit(in_well, &mut TerrainPrior::new(Some(surfaces.clone())));
        for local in [
            IVec3::new(0, 15, 15),
            IVec3::splat(8),
            IVec3::new(15, 0, 15),
        ] {
            let at = in_well * CHUNK_SIZE + local;
            assert_eq!(light.light(at).sky, MAX_LIGHT, "{at}");
        }
        // beside the well, under the ground: dark but for what spreads from the well's side
        let beside = IVec3::new(1, -7, 0);
        let light = lit(beside, &mut TerrainPrior::new(Some(surfaces)));
        let far = beside * CHUNK_SIZE + IVec3::new(15, 8, 8);
        assert_eq!(light.light(far).sky, 0);
    }

    #[test]
    fn only_the_box_around_the_chunks_and_the_chunks_above_it_are_read() {
        let mut world = world(&[]);
        world.insert_chunk(IVec3::new(0, 2, 0), Chunk::new());
        world.insert_chunk(IVec3::new(0, 4, 0), Chunk::new());
        let read: Vec<_> = chunks_lighting(&world, &[IVec3::ZERO]).collect();
        assert_eq!(read.len(), 27 + 1);
        assert!(read.contains(&IVec3::new(0, 2, 0)));
        assert!(!read.contains(&IVec3::new(0, 4, 0)));
        assert_eq!(chunks_lighting(&world, &[]).count(), 0);
    }

    #[test]
    fn outside_the_box_is_the_open_sky() {
        let light = light_of(&world(&[]));
        assert_eq!(
            light.light(IVec3::new(100, 0, 0)),
            Light {
                sky: MAX_LIGHT,
                block: 0
            }
        );
        assert!(!light.is_opaque(IVec3::new(100, 0, 0)));
    }
}
