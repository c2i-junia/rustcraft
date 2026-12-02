//! Firebrand's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the widest
//! field of two sides, the pad at its centre, and the glass gallery) in the chunks of a void
//! world.

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The blocks of the map.
struct Firebrand {
    glass: BlockId,
    sides: [BlockId; 3],
    pad: BlockId,
}

impl Worldgen for Firebrand {
    fn init() -> (Self, Vec<Region>) {
        let ([x0, y0, z0], [x1, y1, z1]) = common::region();
        let region = Region {
            min: BlockPos {
                x: x0,
                y: y0,
                z: z0,
            },
            max: BlockPos {
                x: x1,
                y: y1,
                z: z1,
            },
        };
        let firebrand = Self {
            glass: block("glass"),
            sides: common::SIDE_BLOCKS.map(block),
            pad: block(common::PAD_EMPTY_BLOCK),
        };
        (firebrand, vec![region])
    }

    fn generate(&mut self, chunk: BlockPos, cells: &mut [BlockId; CHUNK_CELLS]) -> bool {
        let (x0, y0, z0) = (chunk.x * 16, chunk.y * 16, chunk.z * 16);
        let mut changed = false;
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let id = match common::cell(x0 + x as i32, y0 + y as i32, z0 + z as i32) {
                        Cell::Air => continue,
                        Cell::Glass => self.glass,
                        Cell::Side(side) => self.sides[side],
                        Cell::Pad => self.pad,
                    };
                    cells[cell_index(x, y, z)] = id;
                    changed = true;
                }
            }
        }
        changed
    }

    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        common::surface(x, z)
    }
}

rustcraft_modapi::worldgen!(Firebrand);
