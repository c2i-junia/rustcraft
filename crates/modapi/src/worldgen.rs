//! What a pack adds to the generated chunks, and the glue that [`worldgen!`](crate::worldgen!)
//! exports.

use std::{
    cell::RefCell,
    ops::{Deref, DerefMut},
    thread::LocalKey,
};

use crate::worldgen_bindings::{CellFacing, Generated, LiquidLevel};
use crate::{BlockId, BlockPos, Body, Region, Solar, Vault, Veil, Way, Zone};

/// The cells of a chunk: 16 by 16 by 16.
pub const CHUNK_CELLS: usize = 4096;

/// The level of a liquid that falls: one fed from above.
pub const FALLING_LEVEL: u8 = 8;

/// The cells of a chunk as `Worldgen::generate` changes them: their numbers (it derefs to
/// them, indexed by [`cell_index`]), and the levels of those of a liquid that are not sources.
///
/// A cell of water or lava is a source unless it is given a level ([`Cells::set_level`]): 1
/// to 7 for a liquid that flows away from a source on the ground, a level more for each cell,
/// and [`FALLING_LEVEL`] for one under a liquid. A generated chunk schedules no flow, so what a
/// mod lays stays as it is until a block near it changes; it lays what the flow would leave,
/// or the flow changes it then.
pub struct Cells {
    blocks: Box<[BlockId; CHUNK_CELLS]>,
    levels: Vec<LiquidLevel>,
    facings: Vec<CellFacing>,
}

impl Cells {
    /// The cells `blocks`, every liquid a source.
    pub fn new(blocks: Box<[BlockId; CHUNK_CELLS]>) -> Self {
        Self {
            blocks,
            levels: Vec::new(),
            facings: Vec::new(),
        }
    }

    /// Gives the liquid of the cell `index` the level `level` (1 to [`FALLING_LEVEL`]; 0 is a
    /// source). The engine reads it once the chunk is generated, from the cell's block then: it
    /// leaves the level of a cell that is no liquid, or of a level over `FALLING_LEVEL`, and
    /// tells the operators once.
    pub fn set_level(&mut self, index: usize, level: u8) {
        let cell = u16::try_from(index)
            .ok()
            .filter(|&cell| usize::from(cell) < CHUNK_CELLS)
            .unwrap_or_else(|| panic!("cell {index} of a chunk of {CHUNK_CELLS}"));
        self.levels.retain(|l| l.cell != cell);
        if level != 0 {
            self.levels.push(LiquidLevel { cell, level });
        }
    }

    /// Has the block of the cell `index` face `facing` (front unless given): a gravity crystal
    /// faces the block that holds it, and pulls that way. The engine reads it once the chunk is
    /// generated; the blocks that face no way leave it.
    pub fn set_facing(&mut self, index: usize, facing: Way) {
        let cell = u16::try_from(index)
            .ok()
            .filter(|&cell| usize::from(cell) < CHUNK_CELLS)
            .unwrap_or_else(|| panic!("cell {index} of a chunk of {CHUNK_CELLS}"));
        self.facings.retain(|f| f.cell != cell);
        self.facings.push(CellFacing { cell, facing });
    }

    /// The level given to the cell `index`: 0, a source, unless `set_level` gave it another.
    pub fn level(&self, index: usize) -> u8 {
        self.levels
            .iter()
            .find(|l| usize::from(l.cell) == index)
            .map_or(0, |l| l.level)
    }
}

impl Deref for Cells {
    type Target = [BlockId; CHUNK_CELLS];

    fn deref(&self) -> &Self::Target {
        &self.blocks
    }
}

impl DerefMut for Cells {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.blocks
    }
}

/// The index in the cells of a chunk of the cell at `(x, y, z)`, each in `0..16`, from its
/// lowest corner: `(x * 16 + y) * 16 + z`, the engine's order.
pub const fn cell_index(x: usize, y: usize, z: usize) -> usize {
    (x * 16 + y) * 16 + z
}

/// What a pack adds to the chunks the world generates. It runs on the threads that generate
/// them, one value per thread, and must be a pure function of the seed (`terrain::seed`) and of
/// the chunk: the same chunk is the same wherever and whenever it is generated. It reads
/// `terrain`, `content` and `log` only; the live world is out of its reach.
///
/// Beware what reads randomness unasked: `std::collections::HashMap` and `HashSet` seed their
/// hasher from WASI, so the order they iterate in is not something to build on. The server
/// fixes that seed, WASI's random bytes (from the world's seed) and its clocks (at 0) for a
/// worldgen, but a mod that is pure without them is sturdier: iterate a `BTreeMap`, a `Vec`, or
/// a map with a fixed hasher.
pub trait Worldgen: Sized + 'static {
    /// The mod's first value, and the regions whose chunks it changes; none is every chunk.
    fn init() -> (Self, Vec<Region>);

    /// Changes `cells`, those of the chunk at `chunk` (in chunks) as the engine generated them,
    /// indexed by [`cell_index`], [`AIR`](crate::AIR) where there is no block; returns whether
    /// it changed any. Where a number changes, the engine puts that block facing front; the
    /// cells left keep what they were. A liquid's level is given with [`Cells::set_level`].
    fn generate(&mut self, chunk: BlockPos, cells: &mut Cells) -> bool;

    /// The height of the surface block of the column `(x, z)` once the mod changed its chunks,
    /// or none where it is the engine's. The server asks it at load, every 8 blocks over the
    /// regions, and sends what it gets to the clients, whose light of the sky reads it where the
    /// chunks above are not loaded. None, by default: the mod lowers no column.
    fn surface(&self, _x: i32, _z: i32) -> Option<i32> {
        None
    }

    /// The band of clouds the mod lays in its well, if any: the server asks it once at load,
    /// after `surface`, and the clients draw a sea of clouds from its `bottom` up to about its
    /// `top` over the cells of the well whose surface is under its `bottom`, a white fog inside
    /// it, and `flock` birds over it (at most 256: the server cuts more). A veil less than 7
    /// deep is deepened by lowering its `bottom`. None, by default.
    fn veil(&self) -> Option<Veil> {
        None
    }

    /// The zones the mod declares, in order (see [`Zone`]): the server asks them once at load,
    /// after `veil`, and sends them to the clients, whether the mod lowers columns
    /// (`surface`) or not. A zone of [`ZoneGravity::Weightless`](crate::ZoneGravity) weighs
    /// nothing: a player drifts in it. None, by default.
    fn zones(&self) -> Vec<Zone> {
        Vec::new()
    }

    /// The vault of the world (see [`Vault`]): its weight whole up to `fade_bottom`, fading
    /// linearly to nothing at `void_bottom`, nothing above. The server asks it once at load,
    /// after `zones`, sends it to the clients, and keeps the first pack's that has one; one
    /// whose `void_bottom` is not above its `fade_bottom` is told to the operators and left.
    /// None, by default.
    fn vault(&self) -> Option<Vault> {
        None
    }

    /// The bodies the mod declares (see [`Body`]): rounded cubes with a gravity of their own,
    /// whose blocks `generate` makes. The server asks them once at load, after `vault`, and
    /// sends them to the clients; one of no size or over 1024, of a strength out of
    /// `0.0..=1.0` or of a look of no block is told to the operators and left. None, by
    /// default.
    fn bodies(&self) -> Vec<Body> {
        Vec::new()
    }

    /// The solar system over the world (see [`Solar`]): the Earth as a ball, and the planets on
    /// their orbits, whose blocks `generate` makes at their homes. The server asks it once at
    /// load, after `bodies`, sends it to the clients, and keeps the first pack's that has one;
    /// one that does not hold together (homes that meet, an orbit through the Earth) is told to
    /// the operators and left. None, by default.
    fn solar(&self) -> Option<Solar> {
        None
    }
}

/// The value of the mod of a [`worldgen!`](crate::worldgen!), set by `init`.
type Slot<M> = LocalKey<RefCell<Option<M>>>;

/// The export `init`: sends the panics to the log, keeps the mod's first value and returns its
/// regions.
pub fn init<M: Worldgen>(slot: &'static Slot<M>) -> Vec<Region> {
    crate::gameplay::log_panics();
    let (value, regions) = M::init();
    slot.set(Some(value));
    regions
}

/// The export `generate`.
pub fn generate<M: Worldgen>(
    slot: &'static Slot<M>,
    chunk: BlockPos,
    cells: Vec<BlockId>,
) -> Option<Generated> {
    let blocks: Box<[BlockId; CHUNK_CELLS]> = cells
        .into_boxed_slice()
        .try_into()
        .unwrap_or_else(|cells: Box<[BlockId]>| panic!("{} cells, not 4096", cells.len()));
    let mut cells = Cells::new(blocks);
    let changed = slot.with_borrow_mut(|value| {
        value
            .as_mut()
            .expect("init ran first")
            .generate(chunk, &mut cells)
    });
    changed.then(|| Generated {
        cells: Vec::from(cells.blocks as Box<[BlockId]>),
        levels: cells.levels,
        facings: cells.facings,
    })
}

/// The export `surface`.
pub fn surface<M: Worldgen>(slot: &'static Slot<M>, x: i32, z: i32) -> Option<i32> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").surface(x, z))
}

/// The export `veil`.
pub fn veil<M: Worldgen>(slot: &'static Slot<M>) -> Option<Veil> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").veil())
}

/// The export `zones`.
pub fn zones<M: Worldgen>(slot: &'static Slot<M>) -> Vec<Zone> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").zones())
}

/// The export `vault`.
pub fn vault<M: Worldgen>(slot: &'static Slot<M>) -> Option<Vault> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").vault())
}

/// The export `bodies`.
pub fn bodies<M: Worldgen>(slot: &'static Slot<M>) -> Vec<Body> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").bodies())
}

/// The export `solar`.
pub fn solar<M: Worldgen>(slot: &'static Slot<M>) -> Option<Solar> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").solar())
}

/// Exports the [`Worldgen`] `$mod` as the pack's worldgen component.
#[macro_export]
#[rustfmt::skip] // rustfmt would move the `export` line out of its block.
macro_rules! worldgen {
    ($mod:ty) => {
        const _: () = {
            ::std::thread_local! {
                static MOD: ::core::cell::RefCell<::core::option::Option<$mod>> =
                    const { ::core::cell::RefCell::new(::core::option::Option::None) };
            }

            struct Export;

            impl $crate::__private::WorldgenGuest for Export {
                fn init() -> ::std::vec::Vec<$crate::Region> {
                    $crate::__private::worldgen_init(&MOD)
                }

                fn generate(
                    chunk: $crate::BlockPos,
                    cells: ::std::vec::Vec<$crate::BlockId>,
                ) -> ::core::option::Option<$crate::worldgen_bindings::Generated> {
                    $crate::__private::worldgen_generate(&MOD, chunk, cells)
                }

                fn surface(x: i32, z: i32) -> ::core::option::Option<i32> {
                    $crate::__private::worldgen_surface(&MOD, x, z)
                }

                fn veil() -> ::core::option::Option<$crate::Veil> {
                    $crate::__private::worldgen_veil(&MOD)
                }

                fn zones() -> ::std::vec::Vec<$crate::Zone> {
                    $crate::__private::worldgen_zones(&MOD)
                }

                fn vault() -> ::core::option::Option<$crate::Vault> {
                    $crate::__private::worldgen_vault(&MOD)
                }

                fn bodies() -> ::std::vec::Vec<$crate::Body> {
                    $crate::__private::worldgen_bodies(&MOD)
                }

                fn solar() -> ::core::option::Option<$crate::Solar> {
                    $crate::__private::worldgen_solar(&MOD)
                }
            }

            $crate::worldgen_bindings::__export_worldgen!(Export with_types_in $crate::worldgen_bindings);
        };
    };
}
