//! Replica's worldgen, as the pack's `worldgen.wasm`: lays the map of `common` (the plots, the
//! pads of the models and the glass box) in the chunks of a void world.

use common::Cell;
use rustcraft_modapi::prelude::*;

/// The blocks of the map.
struct Replica {
    glass: BlockId,
    floor: BlockId,
    trim: BlockId,
    pad: BlockId,
}

impl Worldgen for Replica {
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
        let replica = Self {
            glass: block("glass"),
            floor: block("white_concrete"),
            trim: block("cyan_concrete"),
            pad: block("light_gray_concrete"),
        };
        (replica, vec![region])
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
                        Cell::Floor => self.floor,
                        Cell::Trim => self.trim,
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

rustcraft_modapi::worldgen!(Replica);
