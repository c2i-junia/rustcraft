//! A worldgen that writes the order a `std` `HashMap` iterates in, which a test puts in place of
//! `worldgen.wasm`: that order comes from the hasher's seed, which `std` reads from WASI.

use std::collections::HashMap;

use rustcraft_modapi::prelude::*;

struct Order(BlockId);

impl Worldgen for Order {
    fn init() -> (Self, Vec<Region>) {
        (
            Order(block("probe_block")),
            vec![probe_core::worldgen_region()],
        )
    }

    /// The `i`-th key met holds `probe_block` at `(i, bit, 0)` for each bit of it that is set.
    fn generate(&mut self, _chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let map: HashMap<usize, ()> = (0..16).map(|key| (key, ())).collect();
        for (i, key) in map.keys().enumerate() {
            for bit in 0..4 {
                if key >> bit & 1 == 1 {
                    cells[cell_index(i, bit, 0)] = self.0;
                }
            }
        }
        true
    }
}

rustcraft_modapi::worldgen!(Order);
