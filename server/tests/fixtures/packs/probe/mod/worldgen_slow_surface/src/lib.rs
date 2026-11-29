//! A worldgen whose `surface` never returns, which a test puts in place of `worldgen.wasm`: it
//! is not loaded.

use rustcraft_modapi::prelude::*;

struct SlowSurface;

impl Worldgen for SlowSurface {
    fn init() -> (Self, Vec<Region>) {
        (SlowSurface, vec![probe_core::worldgen_region()])
    }

    fn generate(&mut self, _chunk: BlockPos, _cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        false
    }

    fn surface(&self, _x: i32, _z: i32) -> Option<i32> {
        let mut turns: u64 = 0;
        loop {
            turns = std::hint::black_box(turns.wrapping_add(1));
            if turns == u64::MAX {
                return Some(0);
            }
        }
    }
}

rustcraft_modapi::worldgen!(SlowSurface);
