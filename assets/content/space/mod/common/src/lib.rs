//! Space over the world (docs/rfcs/solar-system.md): the ground of the moon and of the planets at
//! their homes in the map, and the Éboulis, the ring of asteroids around the Earth. A pure
//! function of the world's seed, with no dependency, so that it is tested natively and the
//! worldgen only lays it into the chunks.

mod ball;
pub mod givre;
mod hash;
pub mod pale;
pub mod rouille;
mod scree;

pub use ball::{Ball, Spot, RELIEF};
pub use givre::Givre;
pub use pale::Pale;
pub use rouille::Rouille;
pub use scree::{asteroid_in, belt_box, Asteroid, CELL};

/// Where the world's weight starts to fade, and where it is gone: the vault the pack declares.
pub const FADE_BOTTOM: i32 = 400;
pub const VOID_BOTTOM: i32 = 1500;
/// The solar system: the radius of the Earth, the height one leaves the world at, the middle of
/// the Earth in the open space, how far that goes from there, and over which height of the map.
pub const EARTH_RADIUS: f32 = 1600.0;
pub const CEILING: i32 = 1600;
pub const EARTH: [i32; 3] = [0, 10_450, 0];
pub const EDGE: f32 = 12_800.0;
pub const SPACE_FLOOR: i32 = 4800;
/// The ring of the asteroids around the Earth, upright over the spawn.
pub const BELT_INNER: f32 = 3700.0;
pub const BELT_OUTER: f32 = 4500.0;
pub const BELT_HALF_WIDTH: f32 = 250.0;

/// A box of cells, its lowest and highest corners included.
pub type Box3 = ([i32; 3], [i32; 3]);

/// Whether the boxes `a` and `b` meet.
fn meet(a: Box3, b: Box3) -> bool {
    (0..3).all(|i| a.0[i] <= b.1[i] && b.0[i] <= a.1[i])
}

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
    /// Rouille's red dust, and its rock, in strata.
    RustDust,
    RustRock,
    OrangeClay,
    RedClay,
    BrownClay,
    Snow,
    Ice,
    /// Givre's hard blue ice, and its lit spires.
    FrostIce,
    FrostCrystal,
    /// A lit gravity crystal, facing the block that holds it.
    Crystal(Way),
    MeteoricIron,
    IronOre,
    CopperOre,
    GoldOre,
    DiamondOre,
    Stone,
    /// The asteroids' darker rock, and Givre's heart.
    DarkRock,
}

/// The planets and the Éboulis of a world.
pub struct Space {
    pub seed: u64,
    pub pale: Pale,
    pub rouille: Rouille,
    pub givre: Givre,
}

impl Space {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            pale: Pale::new(seed),
            rouille: Rouille::new(seed),
            givre: Givre::new(seed),
        }
    }

    /// The boxes of blocks whose chunks the pack changes: the homes and the ring. None reaches
    /// the world.
    pub fn regions(&self) -> Vec<Box3> {
        let balls = [self.pale.ball, self.rouille.ball, self.givre.ball];
        balls
            .iter()
            .map(Ball::cell_box)
            .chain([belt_box()])
            .collect()
    }

    /// Calls `put` with the index (`(x * 16 + y) * 16 + z`) and the material of each cell of
    /// the chunk at `chunk` (in chunks) that holds something of space, and returns whether any
    /// did.
    pub fn fill_chunk(&self, chunk: [i32; 3], put: &mut dyn FnMut(usize, Material)) -> bool {
        let low = chunk.map(|c| c * 16);
        // the homes and the ring are far apart: one of them at most
        self.pale.fill_chunk(low, put)
            || self.rouille.fill_chunk(low, put)
            || self.givre.fill_chunk(low, put)
            || scree::fill_chunk(self.seed, low, put)
    }
}

/// The index of the cell `(x, y, z)` of a chunk, each in `0..16`.
pub const fn cell_index(x: usize, y: usize, z: usize) -> usize {
    (x * 16 + y) * 16 + z
}

#[cfg(test)]
mod tests;
