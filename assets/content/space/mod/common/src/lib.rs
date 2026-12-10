//! Space over the world (docs/rfcs/space-rising.md): the Pâle, a rounded-cube moon hanging near
//! the spawn, and the Éboulis, the asteroids sown through the Void. A pure function of the
//! world's seed, with no dependency, so that it is tested natively and the worldgen only lays it
//! into the chunks.

mod hash;
mod pale;
mod scree;

pub use pale::{Pale, CENTRE_Y, DISTANCE, HALF, REACH_SCALE, STRENGTH};
pub use scree::{asteroid_in, Asteroid, CELL};

/// Where the world's weight starts to fade, and where it is gone: the vault the pack declares.
pub const FADE_BOTTOM: i32 = 400;
pub const VOID_BOTTOM: i32 = 1500;
/// The band of the Void the asteroids are sown in.
pub const BAND_BOTTOM: i32 = 2000;
pub const BAND_TOP: i32 = 7000;
/// How far the band reaches along x and z from the origin: as far as the engine places a body.
pub const EXTENT: i32 = 1 << 24;

/// A box of cells, its lowest and highest corners included.
pub type Box3 = ([i32; 3], [i32; 3]);

/// One of the six ways a gravity crystal can face, named as the mod API's: north is -z, east is
/// +x.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Down,
    Up,
    North,
    South,
    East,
    West,
}

impl Way {
    /// The way along `axis` (0 x, 1 y, 2 z), toward `sign`.
    pub fn along(axis: usize, sign: i32) -> Self {
        match (axis, sign > 0) {
            (0, true) => Way::East,
            (0, false) => Way::West,
            (1, true) => Way::Up,
            (1, false) => Way::Down,
            (_, true) => Way::South,
            (_, false) => Way::North,
        }
    }

    /// The step of a cell toward it.
    pub fn step(self) -> [i32; 3] {
        match self {
            Way::Down => [0, -1, 0],
            Way::Up => [0, 1, 0],
            Way::North => [0, 0, -1],
            Way::South => [0, 0, 1],
            Way::East => [1, 0, 0],
            Way::West => [-1, 0, 0],
        }
    }
}

/// What a cell of space is made of; the worldgen gives each its block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    /// The Pâle's loose grey skin.
    Regolith,
    /// The Pâle's pale stone under it.
    Anorthosite,
    Ice,
    /// A lit gravity crystal, facing the block that holds it.
    Crystal(Way),
    MeteoricIron,
    IronOre,
    CopperOre,
    Stone,
    /// The asteroids' darker rock.
    DarkRock,
}

/// The Pâle and the Éboulis of a world.
pub struct Space {
    pub seed: u64,
    pub pale: Pale,
}

impl Space {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            pale: Pale::new(seed),
        }
    }

    /// The boxes of blocks whose chunks the pack changes: the band of the asteroids over the
    /// whole world, and the Pâle's box. None reaches under `FADE_BOTTOM`.
    pub fn regions(&self) -> Vec<Box3> {
        vec![
            ([-EXTENT, BAND_BOTTOM, -EXTENT], [EXTENT, BAND_TOP, EXTENT]),
            self.pale.cell_box(),
        ]
    }

    /// The asteroid of the cell of the Éboulis `cell` (in cells of `CELL` blocks), if it has one.
    pub fn asteroid(&self, cell: [i32; 3]) -> Option<Asteroid> {
        asteroid_in(self.seed, &self.pale, cell)
    }

    /// Calls `put` with the index (`(x * 16 + y) * 16 + z`) and the material of each cell of
    /// the chunk at `chunk` (in chunks) that holds something of space, and returns whether any
    /// did. A chunk under `FADE_BOTTOM` is never touched.
    pub fn fill_chunk(&self, chunk: [i32; 3], put: &mut dyn FnMut(usize, Material)) -> bool {
        let low = chunk.map(|c| c * 16);
        if low[1] + 15 < FADE_BOTTOM {
            return false;
        }
        let pale = self.pale.fill_chunk(low, put);
        let scree = scree::fill_chunk(self, low, put);
        pale || scree
    }
}

/// The index of the cell `(x, y, z)` of a chunk, each in `0..16`.
pub const fn cell_index(x: usize, y: usize, z: usize) -> usize {
    (x * 16 + y) * 16 + z
}

#[cfg(test)]
mod tests;
