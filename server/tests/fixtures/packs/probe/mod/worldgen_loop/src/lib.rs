//! A worldgen whose `generate` never returns, which a test puts in place of `worldgen.wasm`.

use rustcraft_modapi::prelude::*;

struct Forever;

impl Worldgen for Forever {
    fn init() -> (Self, Vec<Region>) {
        (Forever, vec![probe_core::worldgen_region()])
    }

    fn generate(&mut self, _chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let mut turns: u64 = 0;
        loop {
            turns = std::hint::black_box(turns.wrapping_add(1));
            if turns == u64::MAX {
                cells[0] = AIR;
                return true;
            }
        }
    }
}

rustcraft_modapi::worldgen!(Forever);
