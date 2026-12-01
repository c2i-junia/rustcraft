//! What a pack adds to the generated chunks, and the glue that [`worldgen!`](crate::worldgen!)
//! exports.

use std::{cell::RefCell, thread::LocalKey};

use crate::{BlockId, BlockPos, Region, Veil};

/// The cells of a chunk: 16 by 16 by 16.
pub const CHUNK_CELLS: usize = 4096;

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
    /// cells left keep what they were.
    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool;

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
) -> Option<Vec<BlockId>> {
    let mut cells: Box<[BlockId; CHUNK_CELLS]> = cells
        .into_boxed_slice()
        .try_into()
        .unwrap_or_else(|cells: Box<[BlockId]>| panic!("{} cells, not 4096", cells.len()));
    let changed = slot.with_borrow_mut(|value| {
        value
            .as_mut()
            .expect("init ran first")
            .generate(chunk, &mut cells)
    });
    changed.then(|| Vec::from(cells as Box<[BlockId]>))
}

/// The export `surface`.
pub fn surface<M: Worldgen>(slot: &'static Slot<M>, x: i32, z: i32) -> Option<i32> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").surface(x, z))
}

/// The export `veil`.
pub fn veil<M: Worldgen>(slot: &'static Slot<M>) -> Option<Veil> {
    slot.with_borrow(|value| value.as_ref().expect("init ran first").veil())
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
                ) -> ::core::option::Option<::std::vec::Vec<$crate::BlockId>> {
                    $crate::__private::worldgen_generate(&MOD, chunk, cells)
                }

                fn surface(x: i32, z: i32) -> ::core::option::Option<i32> {
                    $crate::__private::worldgen_surface(&MOD, x, z)
                }

                fn veil() -> ::core::option::Option<$crate::Veil> {
                    $crate::__private::worldgen_veil(&MOD)
                }
            }

            $crate::worldgen_bindings::__export_worldgen!(Export with_types_in $crate::worldgen_bindings);
        };
    };
}
